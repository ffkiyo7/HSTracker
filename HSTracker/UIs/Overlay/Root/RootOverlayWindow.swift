//
//  RootOverlayWindow.swift
//  HSTracker
//
//  Created by Francisco Moraes on 8/7/26.
//  Copyright © 2026 Benjamin Michotte. All rights reserved.
//

import SwiftUI
import Combine
import Foundation
import QuartzCore

/// Top-layer hosting view for unmasked hover-only overlays (currently
/// `BattlegroundsDiscoveryGuideTriggerView`). Always returns `nil` from
/// `hitTest(_:)` so clicks and drags fall through to `maskedContainer` /
/// `hostingView` underneath.
final class PassthroughHostingView<Content: View>: NSHostingView<Content> {
    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }
}

/// Transparent content root for `RootOverlayWindow`; forwards layout and
/// backing-scale changes so the `CAShapeLayer` opacity mask stays aligned with
/// `maskedContainer.bounds` and `backingScaleFactor`.
final class RootOverlayContainerView: NSView {
    var onLayoutOrBackingChange: (() -> Void)?

    override func layout() {
        super.layout()
        onLayoutOrBackingChange?()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        onLayoutOrBackingChange?()
    }
}

class RootOverlayWindow: OverWindowController {
    var rootContainer: RootOverlayContainerView!
    var maskedContainer: NSView!
    var hostingView: NSHostingView<RootOverlayView>!
    var unmaskedHostingView: PassthroughHostingView<RootOverlayUnmaskedView>!
    let viewModel = RootOverlayViewModel()
    private(set) var alwaysMask: Bool = Settings.overlayAlwaysMask

    private var regionSubscription: AnyCancellable?
    private var maskSubscription: AnyCancellable?
    private var discoveryTriggerSubscription: AnyCancellable?
    private let maskShapeLayer = CAShapeLayer()
    private var latestMaskedRects: [CGRect] = []
    private var matchStartUptime: TimeInterval?
    private var maskMountedSinceUptime: TimeInterval?
    private var maskMountedAccumulated: TimeInterval = 0
    private var maskMountCount = 0
    private var globalMouseMonitor: Any?
    private var localMouseMonitor: Any?
    private var globalScrollMonitor: Any?
    private var localScrollMonitor: Any?
    private var fallbackTimer: Timer?
    private var hoveredTooltip: OverlayTooltip?
    private weak var hoveredView: CardHoverNSView?

    override init(window: NSWindow?) {
        self.alwaysMask = Settings.overlayAlwaysMask
        super.init(window: window)
    }

    init(window: NSWindow?, alwaysMask: Bool) {
        self.alwaysMask = alwaysMask
        super.init(window: window)
    }

    convenience init(windowNibName: NSNib.Name, alwaysMask: Bool) {
        self.init(windowNibName: windowNibName)
        self.alwaysMask = alwaysMask
    }

    required init?(coder: NSCoder) {
        self.alwaysMask = Settings.overlayAlwaysMask
        super.init(coder: coder)
    }

    // Fork: unlocking moves the canvas's children, never the window. The
    // unlocked styleMask `WindowManager.show` would give it adds a title bar,
    // and a titled window gets pushed below the menu bar, so every refresh saw
    // a frame mismatch and set the frame again.
    override var alwaysLocked: Bool { true }

    override func windowDidLoad() {
        super.windowDidLoad()
        let initialBounds = window?.contentView?.bounds ?? NSRect(x: 0, y: 0, width: 480, height: 270)

        let container = RootOverlayContainerView(frame: initialBounds)
        container.autoresizingMask = [.width, .height]
        container.wantsLayer = true
        container.layer?.backgroundColor = NSColor.clear.cgColor
        rootContainer = container

        // Non-flipped NSView (y-up) that owns the on-demand CAShapeLayer mask.
        let masked = NSView(frame: container.bounds)
        masked.autoresizingMask = [.width, .height]
        masked.wantsLayer = true
        maskedContainer = masked

        hostingView = NSHostingView(rootView: RootOverlayView(viewModel: viewModel, alwaysMask: alwaysMask))
        hostingView.sizingOptions = []
        hostingView.frame = masked.bounds
        hostingView.autoresizingMask = [.width, .height]
        masked.addSubview(hostingView)

        let unmasked = PassthroughHostingView(rootView: RootOverlayUnmaskedView(viewModel: viewModel))
        unmasked.sizingOptions = []
        unmasked.frame = container.bounds
        unmasked.autoresizingMask = [.width, .height]
        unmaskedHostingView = unmasked

        container.addSubview(masked)
        container.addSubview(unmasked)
        container.onLayoutOrBackingChange = { [weak self] in
            guard let self else { return }
            self.updateOpacityMaskLayer(rects: self.latestMaskedRects)
        }

        window?.contentView = container
        window?.isOpaque = false
        window?.backgroundColor = .clear
        // RootOverlay spans the whole Hearthstone client area and stays
        // click-through by default - ignoresMouseEvents is a window-level
        // switch, not per-view, so it can't be flipped wholesale without
        // blocking clicks over the rest of the game window too. Instead we
        // track the live cursor position (installMouseMonitors below) and
        // flip it on/off only while the cursor is actually over a child that
        // reported itself as interactive (see InteractiveRegionPreferenceKey
        // in RootOverlayView) - everywhere else stays click-through down to
        // the pixel, including right up to that child's own edge.
        window?.ignoresMouseEvents = true

        // @Published fires on willSet, so use the closure parameter `rects` directly
        // (never read `viewModel.opacityMask.maskedRects` inside the sink). Runs
        // synchronously on the caller's main block with no extra `.receive(on:)`.
        maskSubscription = viewModel.opacityMask.$maskedRects.sink { [weak self] rects in
            guard let self else { return }
            self.latestMaskedRects = rects
            self.updateOpacityMaskLayer(rects: rects)
        }

        // The unmasked top layer only has something to show while a BG discovery
        // guide trigger exists; keep the full-window hosting view hidden otherwise.
        // Same willSet rule as above: use the delivered value.
        discoveryTriggerSubscription = viewModel.battlegroundsDiscoveryGuides.$trigger.sink { [weak self] trigger in
            guard let self else { return }
            let hidden = trigger == nil
            if self.unmaskedHostingView.isHidden != hidden {
                self.unmaskedHostingView.isHidden = hidden
            }
            if hidden && !self.viewModel.discoveryGuideHoverRegions.isEmpty {
                self.viewModel.discoveryGuideHoverRegions = []
            }
        }

        installMouseMonitors()
    }

    func refreshOpacityMaskLayer() {
        updateOpacityMaskLayer(rects: latestMaskedRects)
    }

    func beginMaskDutyCycleSession() {
        let now = ProcessInfo.processInfo.systemUptime
        matchStartUptime = now
        maskMountedAccumulated = 0
        maskMountCount = 0
        if maskedContainer?.layer?.mask != nil {
            maskMountedSinceUptime = now
            maskMountCount = 1
        } else {
            maskMountedSinceUptime = nil
        }
    }

    func logAndResetMaskDutyCycle(reason: String = "game_end") {
        let now = ProcessInfo.processInfo.systemUptime
        if let since = maskMountedSinceUptime {
            maskMountedAccumulated += max(0, now - since)
            maskMountedSinceUptime = (maskedContainer?.layer?.mask != nil) ? now : nil
        }
        guard let start = matchStartUptime else { return }
        let total = max(0, now - start)
        if alwaysMask {
            // The legacy path keeps the SwiftUI `.mask` mounted for the whole match and
            // never touches `layer.mask`, so the layer-based counters above stay at zero.
            logger.debug(String(
                format: "[overlay-mask] duty_cycle reason=%@ always_mask=1 mounted=%.3fs total=%.3fs ratio=100.0%% (legacy SwiftUI mask)",
                reason,
                total,
                total
            ))
        } else {
            let dutyPct = total > 0 ? (maskMountedAccumulated / total) * 100.0 : 0.0
            logger.debug(String(
                format: "[overlay-mask] duty_cycle reason=%@ always_mask=0 mounted=%.3fs total=%.3fs ratio=%.2f%% mounts=%d",
                reason,
                maskMountedAccumulated,
                total,
                dutyPct,
                maskMountCount
            ))
        }
        matchStartUptime = nil
        maskMountedAccumulated = 0
        maskMountCount = 0
    }

    private func updateOpacityMaskLayer(rects: [CGRect]) {
        guard let maskedContainer, let layer = maskedContainer.layer else { return }
        let shouldMask = !alwaysMask && !rects.isEmpty && !OverlayOpacityMask.debugShowRegions
        let wasMasked = (layer.mask != nil)

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if shouldMask {
            let bounds = maskedContainer.bounds
            let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2.0
            maskShapeLayer.frame = bounds
            maskShapeLayer.contentsScale = scale
            maskShapeLayer.fillColor = NSColor.black.cgColor
            maskShapeLayer.fillRule = .nonZero
            maskShapeLayer.path = OverlayOpacityMask.maskPath(
                normalizedCuts: rects,
                bounds: bounds,
                scale: scale
            )
            if layer.mask !== maskShapeLayer {
                layer.mask = maskShapeLayer
            }
        } else if layer.mask != nil {
            layer.mask = nil
        }
        CATransaction.commit()

        recordMaskDutyCycleTransition(wasMasked: wasMasked, isMasked: shouldMask)
    }

    private func recordMaskDutyCycleTransition(wasMasked: Bool, isMasked: Bool) {
        guard wasMasked != isMasked else { return }
        let now = ProcessInfo.processInfo.systemUptime
        if isMasked {
            maskMountedSinceUptime = now
            maskMountCount += 1
        } else if let since = maskMountedSinceUptime {
            maskMountedAccumulated += max(0, now - since)
            maskMountedSinceUptime = nil
        }
    }

    deinit {
        if let monitor = globalMouseMonitor {
            NSEvent.removeMonitor(monitor)
        }
        if let monitor = localMouseMonitor {
            NSEvent.removeMonitor(monitor)
        }
        if let monitor = globalScrollMonitor {
            NSEvent.removeMonitor(monitor)
        }
        if let monitor = localScrollMonitor {
            NSEvent.removeMonitor(monitor)
        }
        fallbackTimer?.invalidate()
    }

    private func installMouseMonitors() {
        // Global monitor: fires for mouse moves anywhere on screen while this
        // app isn't the event's destination (e.g. cursor is over Hearthstone,
        // or over empty click-through overlay space). This is what detects
        // the cursor entering the interactive region from outside.
        globalMouseMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.mouseMoved]) { [weak self] _ in
            self?.updateMouseThrough()
        }
        // Local monitor: fires once ignoresMouseEvents is already false and
        // this window is the destination, so the global monitor above no
        // longer sees these moves - needed to detect the cursor leaving the
        // region again.
        localMouseMonitor = NSEvent.addLocalMonitorForEvents(matching: [.mouseMoved]) { [weak self] event in
            self?.updateMouseThrough()
            return event
        }
        // Fork: the deck trackers scroll under the cursor, the same pair for
        // the same reason - the canvas over them is click-through, so the
        // wheel goes to Hearthstone and is only seen by the global monitor;
        // over an arrow cell the window takes it and the local one sees it.
        // Neither consumes it, so Hearthstone still gets every wheel event.
        globalScrollMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.scrollWheel]) { [weak self] event in
            self?.scrollTracker(event)
        }
        localScrollMonitor = NSEvent.addLocalMonitorForEvents(matching: [.scrollWheel]) { [weak self] event in
            self?.scrollTracker(event)
            return event
        }
        regionSubscription = viewModel.$interactiveRegions.sink { [weak self] _ in
            self?.updateMouseThrough()
        }
        // Backstop: mouse-moved monitors should keep ignoresMouseEvents in
        // sync on their own, but if either failed to register (or events get
        // dropped for some reason) this guarantees convergence within
        // ~150ms instead of the window getting stuck non-click-through.
        fallbackTimer = Timer.scheduledTimer(withTimeInterval: 0.15, repeats: true) { [weak self] _ in
            self?.updateMouseThrough()
        }
    }

    /// Only the side whose scroll viewport is under the cursor moves; locked or
    /// not, as the panel reports its viewport either way.
    private func scrollTracker(_ event: NSEvent) {
        let deltaY = event.scrollingDeltaY
        let precise = event.hasPreciseScrollingDeltas
        guard deltaY != 0 else { return }
        let scroll = { [weak self] in
            guard let self, let window = self.window, let hostingView = self.hostingView else { return }
            let windowPoint = window.convertPoint(fromScreen: NSEvent.mouseLocation)
            let viewPoint = hostingView.convert(windowPoint, from: nil)
            for tracker in [self.viewModel.playerTracker, self.viewModel.opponentTracker]
            where self.viewModel.hoverRegions.contains(where: {
                $0.id == tracker.zoneViewportHoverRegionID && $0.rect.contains(viewPoint)
            }) {
                tracker.scrollZonePanel(deltaY: deltaY, precise: precise)
                return
            }
        }
        if Thread.isMainThread {
            scroll()
        } else {
            DispatchQueue.main.async(execute: scroll)
        }
    }

    private func updateMouseThrough() {
        guard let window = window, let hostingView = hostingView else { return }
        let screenLocation = NSEvent.mouseLocation
        let windowPoint = window.convertPoint(fromScreen: screenLocation)
        let viewPoint = hostingView.convert(windowPoint, from: nil)

        updateFilterRegionHover(at: viewPoint)
        boardMouseOver.update(cursor: viewPoint)
        updateArenaPanelHover(at: viewPoint)
        updateArenaDirectionTrigger(at: viewPoint)
        updateArenaCardListTrigger(at: viewPoint)
        updateArenaTooltipHover(at: viewPoint)
        // Before the interactiveRegion guard below, so hover tooltips keep
        // working while the canvas has no interactive children at all - the
        // normal case during a constructed match, which is exactly when the
        // counters and the active effects are on screen. HDT's
        // IsOverlayHoverVisible is independent of IsOverlayHitTestVisible in the
        // same way, and this touches nothing the guard sets.
        // Both are skipped while the overlay is unlocked: every element on the
        // canvas is a drag target then, and a tooltip raised by resting on one -
        // a counter's related cards, a deck row's card render - lands over the
        // element being aimed at and follows the cursor across the drag.
        //
        // HDT does keep its own hover sweep running while _uiMovable is set
        // (UpdateHoverable is not gated on it), so this is a deliberate
        // divergence rather than a port: HDT drags from a global mouse hook that
        // nothing on screen can get between, and what it shows while unlocked is
        // example counters and example effects, whose tooltips say nothing about
        // the game in progress.
        if viewModel.windowsLocked {
            updateHoverTooltip()
            // Also before the guard, and for the same reason: a deck tracker's
            // rows raise their card preview while the canvas over them is
            // click-through.
            updateTrackerRowHover()
        } else {
            dismissHoverTooltips()
        }

        updateClickThrough(at: viewPoint)
    }

    // Fork: `WindowManager.show` calls this on every overlay refresh, up to once
    // a frame. The base class's `ignoresMouseEvents = Settings.windowsLocked`
    // would undo the per-cursor switch each time, leaving the whole canvas
    // click-through (locked) or click-eating (unlocked) until the next mouse
    // move or the fallback timer.
    override func updateFrames() {
        guard let window, let hostingView else { return }
        let windowPoint = window.convertPoint(fromScreen: NSEvent.mouseLocation)
        updateClickThrough(at: hostingView.convert(windowPoint, from: nil))
    }

    private func updateClickThrough(at viewPoint: NSPoint) {
        guard !viewModel.interactiveRegions.isEmpty else {
            setIgnoresMouseEvents(true)
            return
        }
        let inside = viewModel.interactiveRegions.contains { $0.contains(viewPoint) }
        setIgnoresMouseEvents(!inside)
    }

    // HDT's BgsTopBarMask MouseEnter/MouseLeave handlers, which flip
    // BattlegroundsMinionsVM.IsFilterRegionHovered to slide the minion browser's
    // filter button in and out.
    //
    // Driven from the cursor position tracked here rather than from a SwiftUI
    // .onHover, because the mask deliberately stays click-through
    // (IsHitTestVisible="False" on HDT's side): .onHover only fires once
    // ignoresMouseEvents is already false, so it would never see the cursor over
    // the part of the mask outside the panel - which is exactly where the button
    // slides out to. Called before the interactiveRegion guard below so it keeps
    // running while the overlay is fully click-through.
    private func updateFilterRegionHover(at viewPoint: NSPoint) {
        var hovered = Set<String>()
        for region in viewModel.hoverRegions where region.rect.contains(viewPoint) {
            hovered.insert(region.id)
        }
        for region in viewModel.discoveryGuideHoverRegions where region.rect.contains(viewPoint) {
            hovered.insert(region.id)
        }
        if viewModel.hoveredRegionIds != hovered {
            viewModel.hoveredRegionIds = hovered
        }

        updateMercenariesTasksHover(hovered)

        let hovering = hovered.contains(HoverRegionID.bgsTopBarMask)
        let minions = viewModel.battlegroundsMinionsGuide
        guard minions.isFilterRegionHovered != hovering else { return }
        // Durations match the tab's own slide storyboard: 0.2s out, 0.4s back.
        withAnimation(.easeOut(duration: hovering ? 0.2 : 0.4)) {
            minions.isFilterRegionHovered = hovering
        }
    }

    // OverlayWindow.MouseOverDetection's DetectMouseOver, which is driven from
    // the same tracked cursor for the same reason everything else here is: the
    // board slots are never hit-test visible, so the canvas stays click-through
    // over them.
    private lazy var boardMouseOver = BoardMouseOverDetection(viewModel: viewModel)

    // OverlayWindow's MercenariesTaskListButton_MouseEnter /
    // MercenariesTaskListButton_MouseLeave, and the ShowMercenariesTasks they
    // call. Driven from the tracked cursor for the same reason the filter
    // region above is: the button is IsOverlayHoverVisible but never
    // hit-test visible, so the canvas stays click-through under it and a
    // SwiftUI .onHover would never fire.
    private var showMercenariesTasks = false
    //
    // The list also stays open while the cursor is on it, so one too tall to
    // fit can be scrolled - HDT's never scrolls, so the button is all it
    // watches.
    private func updateMercenariesTasksHover(_ hovered: Set<String>) {
        let tasks = viewModel.mercenariesTasks
        let hovering = hovered.contains(HoverRegionID.mercenariesTasksButton)
            || (tasks.isListShown && hovered.contains(HoverRegionID.mercenariesTasksList))
        guard showMercenariesTasks != hovering else { return }
        showMercenariesTasks = hovering

        guard hovering else {
            // HideMercenariesTasks()
            tasks.isListShown = false
            return
        }
        // await Task.Delay(150), then bail if the cursor already left.
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(150)) { [weak self] in
            guard let self, self.showMercenariesTasks else { return }
            // MercenariesTaskListVM.Update() answers false when it has nothing
            // to show, and HDT then leaves the list hidden.
            tasks.update { updated in
                guard updated, self.showMercenariesTasks else { return }
                tasks.isListShown = true
            }
        }
    }

    // The Arena bottom panel opens on the *in-game* hover (the mirror reports
    // which choice the player's cursor is over), then stays up while the pointer
    // is on the panel itself so it can be read and scrolled. Tracked here rather
    // than with .onHover for the same reason as the filter region above: the
    // panel stays click-through, so .onHover would never fire.
    private var _arenaDirectionWatcher: Any?
    private var arenaDirectionInside = false
    private var arenaDirectionArmPending = false

    private func updateArenaPanelHover(at viewPoint: NSPoint) {
        let hovering = viewModel.arenaBottomPanelFrame?.contains(viewPoint) ?? false
        let pickHelper = viewModel.arenaPickHelper
        guard pickHelper.hoveringPanel != hovering else { return }
        pickHelper.hoveringPanel = hovering
    }

    // HDT's BottomDirectionTrigger: a trapezoid funnel from the hovered choice
    // down to the bottom panel, which keeps the panel open while the cursor is on
    // its way there. Without it the panel closes the instant the in-game hover
    // ends and can never be reached.
    //
    // WPF gets enter/leave events; here the cursor is sampled, so the previous
    // inside/outside state is tracked to derive the same edges - otherwise the
    // watcher's timeout would immediately re-arm while the cursor sat still
    // inside the shape.
    private var arenaDirectionWatcher: ArenaMouseDirectionWatcher {
        if let existing = _arenaDirectionWatcher as? ArenaMouseDirectionWatcher { return existing }
        let watcher = ArenaMouseDirectionWatcher()
        watcher.onTimeout = { [weak self] in self?.endArenaDirectionTrigger() }
        watcher.onDirectionChange = { [weak self] direction in
            // Heading back up is heading away from the panel.
            if direction.contains(.up) { self?.endArenaDirectionTrigger() }
        }
        _arenaDirectionWatcher = watcher
        return watcher
    }

    private func endArenaDirectionTrigger() {
        arenaDirectionWatcher.stop()
        arenaDirectionArmPending = false
        viewModel.arenaPickHelper.hoveringBottomDirectionTrigger = false
    }

    private func updateArenaDirectionTrigger(at viewPoint: NSPoint) {
        let pickHelper = viewModel.arenaPickHelper
        let shape = viewModel.arenaDirectionTriggerShape
        let inside = !shape.isEmpty && Self.polygon(shape, contains: viewPoint)

        if inside && !arenaDirectionInside {
            pickHelper.hoveringBottomDirectionTrigger = true
            arenaDirectionWatcher.stop()
            // The funnel overlaps the choice itself, so the watcher only starts
            // once the in-game hover has ended - otherwise it would time out
            // while the cursor was still sitting on the card.
            arenaDirectionArmPending = true
        } else if !inside && arenaDirectionInside {
            endArenaDirectionTrigger()
        }
        arenaDirectionInside = inside

        if inside, arenaDirectionArmPending, pickHelper.hoveredChoice == nil {
            arenaDirectionArmPending = false
            arenaDirectionWatcher.start()
        }
    }

    // HDT's CardListDirectionTriggers: three wedges, one per choice, widening from
    // the choice across to the deck rail. They keep the rail's synergy highlights
    // up while the cursor travels there, the same way the bottom funnel keeps the
    // panel open. Alongside them the rail itself is a plain hover region.
    //
    // Three watchers rather than one: HDT gives each trigger its own, and their
    // shapes overlap, so the cursor can be inside two at once.
    private var _arenaCardListWatchers: [Any] = []
    private var arenaCardListInside = [false, false, false]
    private var arenaCardListArmPending = [false, false, false]

    private func arenaCardListWatcher(_ index: Int) -> ArenaMouseDirectionWatcher {
        if let existing = _arenaCardListWatchers[safeIndex: index] as? ArenaMouseDirectionWatcher {
            return existing
        }
        let watchers = (0..<3).map { idx -> ArenaMouseDirectionWatcher in
            let watcher = ArenaMouseDirectionWatcher()
            watcher.onTimeout = { [weak self] in self?.endArenaCardListDirection(idx) }
            watcher.onDirectionChange = { [weak self] direction in
                // The rail is on the right, so heading left is heading away.
                if direction.contains(.left) { self?.endArenaCardListDirection(idx) }
            }
            return watcher
        }
        _arenaCardListWatchers = watchers
        return watchers[index]
    }

    private func endArenaCardListDirection(_ index: Int) {
        arenaCardListWatcher(index).stop()
        arenaCardListArmPending[index] = false
        viewModel.arenaPickHelper.setHoveringCardListDirection(index, false)
    }

    private func updateArenaCardListTrigger(at viewPoint: NSPoint) {
        let pickHelper = viewModel.arenaPickHelper

        let onRail = viewModel.arenaCardListTriggerFrame?.contains(viewPoint) ?? false
        if pickHelper.hoveringCardList != onRail {
            pickHelper.hoveringCardList = onRail
        }

        for index in 0..<3 {
            let shape = viewModel.arenaCardListDirectionShapes[safeIndex: index] ?? []
            let inside = !shape.isEmpty && Self.polygon(shape, contains: viewPoint)

            if inside && !arenaCardListInside[index] {
                pickHelper.setHoveringCardListDirection(index, true)
                arenaCardListWatcher(index).stop()
                // As with the bottom funnel: the wedge covers the choice itself,
                // so the watcher waits for the in-game hover to end rather than
                // timing out while the cursor is still on the card.
                arenaCardListArmPending[index] = true
            } else if !inside && arenaCardListInside[index] {
                endArenaCardListDirection(index)
            }
            arenaCardListInside[index] = inside

            if inside, arenaCardListArmPending[index], pickHelper.hoveredChoice == nil {
                arenaCardListArmPending[index] = false
                arenaCardListWatcher(index).start()
            }
        }
    }

    // HDT's OverlayExtensions.IsOverlayHoverVisible regions - the three badges
    // under each offered card and each deck-rail synergy marker. Hover-visible is
    // not the same as hit-test visible: the region reacts to the cursor without
    // taking the click, so this samples rather than flipping ignoresMouseEvents.
    private func updateArenaTooltipHover(at viewPoint: NSPoint) {
        // `last`, not `first`: regions are reported in view-tree order, so a later
        // sibling is the one drawn on top and the one WPF's hit-testing would pick.
        let match = viewModel.arenaTooltipRegions.last { $0.frame.contains(viewPoint) }
        let pickHelper = viewModel.arenaPickHelper
        if pickHelper.hoveredTooltip != match?.target {
            pickHelper.hoveredTooltip = match?.target
        }
    }

    /// Ray casting - the shape is a trapezoid, so a bounding box would not do.
    private static func polygon(_ points: [CGPoint], contains point: NSPoint) -> Bool {
        guard points.count > 2 else { return false }
        var inside = false
        var j = points.count - 1
        for i in 0..<points.count {
            let a = points[i], b = points[j]
            if (a.y > point.y) != (b.y > point.y),
               point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x {
                inside.toggle()
            }
            j = i
        }
        return inside
    }

    private func setIgnoresMouseEvents(_ ignores: Bool) {
        if window?.ignoresMouseEvents != ignores {
            window?.ignoresMouseEvents = ignores
        }
    }

    // The deck trackers' and the secret helper's rows, matched from the live
    // cursor position against the lists registered in TrackerCardHoverRegistry.
    //
    // This is HDT's OverlayWindow.MouseOverDetection sweep for the deck lists:
    // StackPanelOpponent is IsOverlayHoverVisible and CardTile carries an
    // OverlayExtensions.ToolTip, and HDT raises synthetic MouseEnter/MouseLeave
    // on whichever one the cursor is over while the overlay itself stays
    // click-through. Separate from updateHoverTooltip above because a tracker row
    // raises more than the card render CardHoverRegistry's entries do - the
    // related-cards grid and the deck's synergy highlight too - all of which
    // TrackerCardHoverHandler already owns.
    //
    // Which row the cursor is on is TrackerCardHoverRegistry's own business -
    // see its row(under:in:).
    private func updateTrackerRowHover() {
        guard let overlayWindow = window,
              let hostingView = hostingView else {
            return
        }
        let screenLocation = NSEvent.mouseLocation
        let windowPoint = overlayWindow.convertPoint(fromScreen: screenLocation)
        let viewPoint = hostingView.convert(windowPoint, from: nil)

        // `last`, as everywhere else here: a later sibling is the one on top.
        let match = viewModel.trackerRows.last { $0.rect.contains(viewPoint) }

        guard hoveredTrackerRow?.card !== match?.card else { return }
        if let previous = hoveredTrackerRow {
            previous.handler.out(card: previous.card)
        }
        if let match, let handler = hoverTarget(for: match.kind) {
            // The row's frame is in canvas pixels; the preview is placed in screen
            // ones, so it is converted here rather than in the handler.
            let inWindow = hostingView.convert(match.rect, to: nil)
            hoveredTrackerRow = HoveredTrackerRow(card: match.card, handler: handler)
            handler.hover(card: match.card, rowFrame: overlayWindow.convertToScreen(inWindow))
        } else {
            hoveredTrackerRow = nil
        }
    }

    // The card is held strongly: the row can be torn down while it is still the
    // hovered one (a card leaves the deck, the tracker hides), and out(card:) has
    // to be delivered for it all the same.
    /// Which handler a row's kind reports to - see `TrackerRowHoverKind`.
    private func hoverTarget(for kind: TrackerRowHoverKind) -> TrackerRowHoverTarget? {
        switch kind {
        case .playerDeck: return viewModel.playerTrackerHover
        case .opponentDeck: return viewModel.opponentTrackerHover
        case .secrets, .cardList: return OverlayCardListHoverHandler.shared
        case .none: return nil
        }
    }

    private struct HoveredTrackerRow {
        let card: Card
        let handler: TrackerRowHoverTarget
    }
    private var _hoveredTrackerRow: Any?
    private var hoveredTrackerRow: HoveredTrackerRow? {
        get { _hoveredTrackerRow as? HoveredTrackerRow }
        set { _hoveredTrackerRow = newValue }
    }

    // Every element HDT marks IsOverlayHoverVisible, matched from the live
    // cursor position against the registered CardHoverNSView instances and
    // dispatched to whichever tooltip that element declared - CardTooltipPanel
    // for a card image, CounterTooltipController for a counter's related-cards
    // grid. HDT hangs both off the same OverlayExtensions.ToolTip attached
    // property, so one sweep serves both here; the counters used to have a
    // second registry and a second sweep of their own.
    //
    // Matched here rather than by a per-view .onHover or NSTrackingArea because
    // hover-visible is not hit-test visible: the canvas stays click-through over
    // these elements, and a click-through window is delivered no mouse-entered
    // events at all.
    //
    // NSView.convert goes through the full transform chain - including SwiftUI's
    // scaleEffect and NSScrollView's scroll offset - giving the correct visual
    // position. The final comparison is in screen coordinates (Y-up, Cocoa
    // convention) using NSEvent.mouseLocation, avoiding any NSView/SwiftUI
    // coordinate space issues entirely.
    private func updateHoverTooltip() {
        guard let overlayWindow = window else { return }
        let screenLocation = NSEvent.mouseLocation

        // `last`, not `first`: the Inspiration board overlaps its tiles by 8pt
        // (HDT's Margin="-4,0"), so two entries can contain the cursor at once.
        // Registration follows view-tree order, and a later sibling draws on
        // top - which is the one WPF's hit-testing would pick. Everywhere else
        // the tiles do not overlap, so at most one entry ever matches and this
        // is the same as before.
        let match = CardHoverRegistry.shared.entries.last { entry in
            guard let nsView = entry.view,
                  nsView.window === overlayWindow else { return false }
            // NSView.convert(to: nil) → window base coordinates (Y-up from
            // window bottom, flips handled by AppKit automatically).
            // convertToScreen → screen coordinates (same Y-up convention).
            // NSEvent.mouseLocation is also Y-up screen coordinates.
            let rectInWindow = nsView.convert(nsView.bounds, to: nil)
            let screenRect = overlayWindow.convertToScreen(rectInWindow)
            return screenRect.contains(screenLocation)
        }

        if let match = match {
            // Keyed on the matched view as well as the tooltip: an Inspiration
            // board routinely holds two copies of the same minion, and now that
            // the tooltip anchors to the element rather than following the
            // cursor, moving between them has to re-anchor it. HDT gets this for
            // free - each element raises its own MouseLeave/MouseEnter.
            if !(hoveredTooltip?.matches(match.tooltip) ?? false) || hoveredView !== match.view {
                let previous = hoveredTooltip
                hoveredTooltip = match.tooltip
                hoveredView = match.view
                // HDT anchors the tooltip to the hovered element and clamps it to
                // the overlay window (its ActualWidth/ActualHeight), not to the
                // screen - so both rects are handed over here, in the screen
                // coordinates the panel positions itself in.
                let anchor = match.view.map {
                    overlayWindow.convertToScreen($0.convert($0.bounds, to: nil))
                }
                // The two kinds drive different panels, so moving from one kind
                // straight onto the other has to dismiss the one being left -
                // neither panel knows about the other.
                dismissIfDifferentKind(previous, than: match.tooltip)
                switch match.tooltip {
                case .card(let request):
                    CardTooltipPanel.shared.show(request, anchor: anchor,
                                                 bounds: overlayWindow.frame)
                case .relatedCards(let counter):
                    CounterTooltipController.shared.hover(counter: counter, anchor: anchor)
                }
            }
        } else {
            if let previous = hoveredTooltip {
                hoveredTooltip = nil
                hoveredView = nil
                switch previous {
                case .card:
                    // Unconditional hide: we know no card is under cursor, so we must
                    // dismiss regardless of which card (base or golden) is currently shown.
                    // Scoped to this source, though - the cursor leaving the canvas is routinely the
                    // cursor arriving somewhere that drives the same panel itself.
                    CardTooltipPanel.shared.hide(from: .registry)
                case .relatedCards:
                    CounterTooltipController.shared.hover(counter: nil, anchor: nil)
                }
            }
            // Force-hide if the tooltip's current card is no longer registered.
            // Fires at most every 150ms via the fallback timer and catches the
            // case where the removed view's own hide(ifShowing:) returned early
            // because a newer hover already owned the panel, and that hover's
            // show then never reached the screen (e.g. the guide navigated away
            // while its 300ms show delay was still in flight).
            // Scoped the same way: "not in the registry" only means "gone" for a tooltip the
            // registry started.
            let registry = CardHoverRegistry.shared
            if let shown = CardTooltipPanel.shared.currentCardId,
               !registry.entries.contains(where: { entry in
                   guard case .card(let request) = entry.tooltip else { return false }
                   return request.cardId == shown && entry.view != nil
               }) {
                CardTooltipPanel.shared.hide(from: .registry)
            }
        }
    }

    /// Takes down whatever the two sweeps above have up, and forgets what they
    /// were tracking - so unlocking the overlay clears a tooltip that is already
    /// on screen, and locking it again starts from nothing hovered rather than
    /// from wherever the cursor was when the sweeps stopped.
    private func dismissHoverTooltips() {
        if let previous = hoveredTooltip {
            hoveredTooltip = nil
            hoveredView = nil
            switch previous {
            case .card:
                CardTooltipPanel.shared.hide(from: .registry)
            case .relatedCards:
                CounterTooltipController.shared.hover(counter: nil, anchor: nil)
            }
        }
        if let row = hoveredTrackerRow {
            hoveredTrackerRow = nil
            row.handler.out(card: row.card)
        }
    }

    // Leaving one tooltip kind for the other: the panel being left has to be
    // told, because the panel being entered will not hide it.
    private func dismissIfDifferentKind(_ previous: OverlayTooltip?, than next: OverlayTooltip) {
        guard let previous else { return }
        switch (previous, next) {
        case (.card, .relatedCards):
            CardTooltipPanel.shared.hide(from: .registry)
        case (.relatedCards, .card):
            CounterTooltipController.shared.hover(counter: nil, anchor: nil)
        default:
            break
        }
    }
}
