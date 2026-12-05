//
//  OverlayCanvasGeometryTests.swift
//  HSTrackerTests
//
//  Created by Francisco Moraes on 9/18/26.
//  Copyright © 2026 Benjamin Michotte. All rights reserved.
//

import AppKit
import Combine
import ModKit
import QuartzCore
import SwiftUI
import XCTest
@testable import HSTracker

/// The overlay canvas can be measured before Hearthstone's own frame is known,
/// and the zero width that comes back used to travel all the way into SwiftUI's
/// layout engine as a NaN position, which traps the process.
class OverlayCanvasGeometryTests: HSTrackerTests {

    // MARK: - getScaledXPos

    /// The ordinary case: a 16:9 client, where the 4:3 play area is inset by
    /// half the leftover width.
    func testScaledXPosOnARealWindow() {
        let width: CGFloat = 1920
        let ratio = (4.0 / 3.0) / (width / 1080)
        XCTAssertEqual(SizeHelper.getScaledXPos(0.5, width: width, ratio: ratio), 960, accuracy: 0.001)
        XCTAssertEqual(SizeHelper.getScaledXPos(0, width: width, ratio: ratio), 240, accuracy: 0.001)
    }

    /// A zero width makes every caller's ratio infinite, and both terms of the
    /// formula 0 * inf. The result has to stay finite.
    func testScaledXPosOnAZeroWidthWindow() {
        let x = SizeHelper.getScaledXPos(0.5, width: 0, ratio: 1440 / 0)
        XCTAssertTrue(x.isFinite)
        XCTAssertEqual(x, 0)
    }

    /// A zero width *and* a zero height gives 0 / 0, so the ratio arrives as a
    /// NaN rather than an infinity.
    func testScaledXPosOnANaNRatio() {
        let ratio = (4.0 / 3.0) / (CGFloat(0) / CGFloat(0))
        XCTAssertTrue(ratio.isNaN)
        XCTAssertTrue(SizeHelper.getScaledXPos(0.5, width: 0, ratio: ratio).isFinite)
    }

    /// A non-finite width has no sensible position inside it at all.
    func testScaledXPosOnANonFiniteWidth() {
        XCTAssertTrue(SizeHelper.getScaledXPos(0.5, width: CGFloat.infinity, ratio: 1).isFinite)
        XCTAssertTrue(SizeHelper.getScaledXPos(0.5, width: CGFloat.nan, ratio: 1).isFinite)
    }

    // MARK: - isUsableCanvas

    func testUsableCanvasAcceptsARealMeasurement() {
        XCTAssertTrue(RootOverlayView.isUsableCanvas(CGSize(width: 1920, height: 1080)))
        XCTAssertTrue(RootOverlayView.isUsableCanvas(CGSize(width: 1, height: 1)))
    }

    func testUsableCanvasRejectsDegenerateMeasurements() {
        XCTAssertFalse(RootOverlayView.isUsableCanvas(.zero))
        XCTAssertFalse(RootOverlayView.isUsableCanvas(CGSize(width: 0, height: 1080)))
        XCTAssertFalse(RootOverlayView.isUsableCanvas(CGSize(width: 1920, height: 0)))
        XCTAssertFalse(RootOverlayView.isUsableCanvas(CGSize(width: -1920, height: 1080)))
        XCTAssertFalse(RootOverlayView.isUsableCanvas(CGSize(width: CGFloat.infinity, height: 1080)))
        XCTAssertFalse(RootOverlayView.isUsableCanvas(CGSize(width: 1920, height: CGFloat.nan)))
    }

    // MARK: - Helpers

    private func spin(until condition: () -> Bool = { false }, timeout: TimeInterval = 1.0) {
        let deadline = Date(timeIntervalSinceNow: timeout)
        while Date() < deadline {
            if condition() {
                return
            }
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.01))
        }
    }

    private func waitForCoreManager() throws {
        spin(until: { AppDelegate.instance().coreManager != nil }, timeout: 60)
        guard AppDelegate.instance().coreManager != nil else {
            throw XCTSkip("Host app coreManager did not initialize within 60s")
        }
    }

    private func assertPairwiseDisjoint(_ rects: [CGRect], file: StaticString = #filePath, line: UInt = #line) {
        for i in 0..<rects.count {
            for j in (i + 1)..<rects.count {
                let inter = rects[i].intersection(rects[j])
                let overlaps = !inter.isNull && inter.width > 1e-6 && inter.height > 1e-6
                XCTAssertFalse(overlaps,
                               "Kept rects \(rects[i]) and \(rects[j]) overlap by \(inter)",
                               file: file, line: line)
            }
        }
    }

    private struct SeededGenerator {
        var state: UInt64
        mutating func next() -> UInt64 {
            state = state &* 6364136223846793005 &+ 1442695040888963407
            return state
        }
        mutating func nextCGFloat(in range: ClosedRange<CGFloat>) -> CGFloat {
            let unit = CGFloat(next() >> 11) / CGFloat(1 << 53)
            return range.lowerBound + unit * (range.upperBound - range.lowerBound)
        }
    }

    // MARK: - OverlayOpacityMask geometric subtraction & coordinate orientation

    func testSubtractRectsEmptyCutsReturnsCanvas() {
        let canvas = CGRect(x: 0, y: 0, width: 1920, height: 1080)
        let kept = OverlayOpacityMask.subtractRects(canvas: canvas, cuts: [])
        XCTAssertEqual(kept, [canvas])

        let path = OverlayOpacityMask.maskPath(normalizedCuts: [], bounds: canvas, scale: 2.0)
        XCTAssertTrue(path.contains(CGPoint(x: 960, y: 540), using: .winding))
    }

    func testSubtractRectsSingleOverlappingAdjacentNestedAndFullCover() {
        let canvas = CGRect(x: 0, y: 0, width: 1000, height: 1000)

        // Single cut
        let singleCut = CGRect(x: 200, y: 300, width: 200, height: 150)
        let singleKept = OverlayOpacityMask.subtractRects(canvas: canvas, cuts: [singleCut])
        assertPairwiseDisjoint(singleKept)
        let singlePath = CGMutablePath()
        singleKept.forEach { singlePath.addRect($0) }
        XCTAssertFalse(singlePath.contains(CGPoint(x: 300, y: 375), using: .winding))
        XCTAssertTrue(singlePath.contains(CGPoint(x: 100, y: 100), using: .winding))
        XCTAssertTrue(singlePath.contains(CGPoint(x: 500, y: 500), using: .winding))

        // Two overlapping cuts: true subtraction keeps overlap excluded (unlike even-odd fill)
        let cutA = CGRect(x: 200, y: 200, width: 300, height: 300)
        let cutB = CGRect(x: 350, y: 350, width: 300, height: 300)
        let overlapKept = OverlayOpacityMask.subtractRects(canvas: canvas, cuts: [cutA, cutB])
        assertPairwiseDisjoint(overlapKept)
        let overlapPath = CGMutablePath()
        overlapKept.forEach { overlapPath.addRect($0) }
        XCTAssertFalse(overlapPath.contains(CGPoint(x: 250, y: 250), using: .winding), "inside cutA")
        XCTAssertFalse(overlapPath.contains(CGPoint(x: 425, y: 425), using: .winding), "inside overlap A∩B")
        XCTAssertFalse(overlapPath.contains(CGPoint(x: 550, y: 550), using: .winding), "inside cutB")
        XCTAssertTrue(overlapPath.contains(CGPoint(x: 100, y: 100), using: .winding), "outside both")
        XCTAssertTrue(overlapPath.contains(CGPoint(x: 800, y: 800), using: .winding), "outside both")

        // Edge-touching cuts
        let adjA = CGRect(x: 100, y: 100, width: 200, height: 200)
        let adjB = CGRect(x: 300, y: 100, width: 200, height: 200)
        let adjKept = OverlayOpacityMask.subtractRects(canvas: canvas, cuts: [adjA, adjB])
        assertPairwiseDisjoint(adjKept)
        let adjPath = CGMutablePath()
        adjKept.forEach { adjPath.addRect($0) }
        XCTAssertFalse(adjPath.contains(CGPoint(x: 200, y: 200), using: .winding))
        XCTAssertFalse(adjPath.contains(CGPoint(x: 400, y: 200), using: .winding))
        XCTAssertTrue(adjPath.contains(CGPoint(x: 600, y: 200), using: .winding))

        // Contained cut (nested)
        let outer = CGRect(x: 100, y: 100, width: 500, height: 500)
        let inner = CGRect(x: 200, y: 200, width: 100, height: 100)
        let nestedKept = OverlayOpacityMask.subtractRects(canvas: canvas, cuts: [outer, inner])
        assertPairwiseDisjoint(nestedKept)
        let nestedPath = CGMutablePath()
        nestedKept.forEach { nestedPath.addRect($0) }
        XCTAssertFalse(nestedPath.contains(CGPoint(x: 250, y: 250), using: .winding))
        XCTAssertFalse(nestedPath.contains(CGPoint(x: 550, y: 550), using: .winding))
        XCTAssertTrue(nestedPath.contains(CGPoint(x: 50, y: 50), using: .winding))

        // Full canvas covered -> empty array
        let fullKept = OverlayOpacityMask.subtractRects(
            canvas: canvas,
            cuts: [CGRect(x: -50, y: -50, width: 1200, height: 1200)]
        )
        XCTAssertTrue(fullKept.isEmpty)
        let fullPath = OverlayOpacityMask.maskPath(
            normalizedCuts: [CGRect(x: 0, y: 0, width: 1, height: 1)],
            bounds: canvas
        )
        XCTAssertTrue(fullPath.isEmpty)
        XCTAssertFalse(fullPath.contains(CGPoint(x: 500, y: 500), using: .winding))

        // Non-finite and negative-dimension cuts are ignored/sanitized safely
        let badKept = OverlayOpacityMask.subtractRects(
            canvas: canvas,
            cuts: [
                CGRect(x: CGFloat.nan, y: 0, width: 100, height: 100),
                CGRect(x: 10, y: 10, width: -50, height: 100),
                CGRect(x: CGFloat.infinity, y: 0, width: 10, height: 10)
            ]
        )
        XCTAssertEqual(badKept, [canvas])
    }

    func testSubtractRectsOutwardPixelAlignment() {
        let canvas = CGRect(x: 0, y: 0, width: 100, height: 100)
        // At scale 2.0 (0.5pt pixel grid), [10.2, 20.3] -> outward [10.0, 20.5]
        let cut = CGRect(x: 10.2, y: 10.2, width: 10.1, height: 10.1)
        let kept = OverlayOpacityMask.subtractRects(canvas: canvas, cuts: [cut], minStrip: 0.5, scale: 2.0)
        assertPairwiseDisjoint(kept)
        let path = CGMutablePath()
        kept.forEach { path.addRect($0) }
        // Points inside outward-expanded pixel band [10.0, 10.2) and (20.3, 20.5) must be excluded.
        XCTAssertFalse(path.contains(CGPoint(x: 10.1, y: 15.0), using: .winding))
        XCTAssertFalse(path.contains(CGPoint(x: 20.4, y: 15.0), using: .winding))
        // Points just outside the aligned pixel boundary remain kept.
        XCTAssertTrue(path.contains(CGPoint(x: 9.75, y: 15.0), using: .winding))
        XCTAssertTrue(path.contains(CGPoint(x: 20.75, y: 15.0), using: .winding))
    }

    func testSubtractRectsManyRandomOverlappingCuts() {
        let canvas = CGRect(x: 0, y: 0, width: 1920, height: 1080)
        let scale: CGFloat = 2.0
        var rng = SeededGenerator(state: 0xC0FFEE_20261205)
        var cuts = [CGRect]()
        // Place 14 overlapping cuts clustered around the center so multiple regions overlap.
        for _ in 0..<14 {
            let x = rng.nextCGFloat(in: 300...1100)
            let y = rng.nextCGFloat(in: 150...650)
            let w = rng.nextCGFloat(in: 120...380)
            let h = rng.nextCGFloat(in: 100...300)
            cuts.append(CGRect(x: x, y: y, width: w, height: h))
        }

        let kept = OverlayOpacityMask.subtractRects(canvas: canvas, cuts: cuts, minStrip: 0.5, scale: scale)
        assertPairwiseDisjoint(kept)
        XCTAssertFalse(kept.isEmpty)

        let path = CGMutablePath()
        kept.forEach { path.addRect($0) }

        // Every cut center (and any pairwise overlap center) must be outside the mask path.
        for cut in cuts {
            XCTAssertFalse(path.contains(CGPoint(x: cut.midX, y: cut.midY), using: .winding))
        }
        var overlapChecks = 0
        for i in 0..<cuts.count {
            for j in (i + 1)..<cuts.count {
                let inter = cuts[i].intersection(cuts[j])
                if !inter.isNull && inter.width > 2 && inter.height > 2 {
                    overlapChecks += 1
                    XCTAssertFalse(path.contains(CGPoint(x: inter.midX, y: inter.midY), using: .winding),
                                   "Overlap between cut \(i) and \(j) must remain excluded")
                }
            }
        }
        XCTAssertGreaterThan(overlapChecks, 0, "Random cuts should produce overlapping pairs")

        // Corners well away from all cuts must remain included.
        for pt in [CGPoint(x: 50, y: 50), CGPoint(x: 1870, y: 50),
                   CGPoint(x: 50, y: 1030), CGPoint(x: 1870, y: 1030)] {
            XCTAssertTrue(path.contains(pt, using: .winding))
        }
    }

    func testMaskPathTopCutRemovesTopNotBottomOfNonFlippedCanvas() {
        let bounds = CGRect(x: 0, y: 0, width: 1920, height: 1080)
        // Normalized y-down top strip: minY = 0.0, height = 0.25 -> top 270pt of screen.
        let topCut = CGRect(x: 0.2, y: 0.0, width: 0.4, height: 0.25)
        let path = OverlayOpacityMask.maskPath(normalizedCuts: [topCut], bounds: bounds, scale: 2.0)

        // In non-flipped NSView/CALayer coordinates (y-up):
        // y = 950 is near the top (inside the top 25% cut) -> must be excluded (false).
        XCTAssertFalse(path.contains(CGPoint(x: 700, y: 950), using: .winding))
        // y = 130 is near the bottom (outside the top cut) -> must be kept (true).
        XCTAssertTrue(path.contains(CGPoint(x: 700, y: 130), using: .winding))
    }

    // MARK: - RootOverlayWindow mask lifecycle & A/B toggle

    @MainActor
    func testOverlayMaskLifecycleAndAlwaysMaskInjection() throws {
        try waitForCoreManager()
        let prevDebug = OverlayOpacityMask.debugShowRegions
        defer { OverlayOpacityMask.debugShowRegions = prevDebug }
        OverlayOpacityMask.debugShowRegions = false

        let controller = RootOverlayWindow(windowNibName: "RootOverlayWindow", alwaysMask: false)
        let window = try XCTUnwrap(controller.window)
        window.setFrame(NSRect(x: 0, y: 0, width: 1920, height: 1080), display: false)
        controller.rootContainer.layoutSubtreeIfNeeded()

        // Empty maskedRects -> no layer.mask mounted
        XCTAssertNil(controller.maskedContainer.layer?.mask)

        // Non-empty cut -> synchronously mounts CAShapeLayer with matching scale & bounds
        controller.viewModel.opacityMask.addMaskedRegion("BigCard", CGRect(x: 0.2, y: 0.1, width: 0.2, height: 0.3))
        let mountedMask = try XCTUnwrap(controller.maskedContainer.layer?.mask as? CAShapeLayer)
        let expectedScale = window.backingScaleFactor
        XCTAssertEqual(mountedMask.contentsScale, expectedScale, accuracy: 0.001)
        XCTAssertEqual(mountedMask.frame, controller.maskedContainer.bounds)
        XCTAssertNotNil(mountedMask.path)

        // Clearing cut -> removes layer.mask immediately
        controller.viewModel.opacityMask.removeMaskedRegion("BigCard")
        XCTAssertNil(controller.maskedContainer.layer?.mask)

        // debugShowRegions = true -> layer.mask stays nil so debug outlines are not cut out
        OverlayOpacityMask.debugShowRegions = true
        controller.viewModel.opacityMask.addMaskedRegion("BigCard", CGRect(x: 0.2, y: 0.1, width: 0.2, height: 0.3))
        XCTAssertNil(controller.maskedContainer.layer?.mask)
        OverlayOpacityMask.debugShowRegions = false
        controller.viewModel.opacityMask.removeMaskedRegion("BigCard")

        // alwaysMask: true -> uses legacy SwiftUI .mask path, never mounts layer.mask
        let legacyController = RootOverlayWindow(windowNibName: "RootOverlayWindow", alwaysMask: true)
        let legacyWindow = try XCTUnwrap(legacyController.window)
        legacyWindow.setFrame(NSRect(x: 0, y: 0, width: 1920, height: 1080), display: false)
        legacyController.rootContainer.layoutSubtreeIfNeeded()
        legacyController.viewModel.opacityMask.addMaskedRegion("BigCard", CGRect(x: 0.2, y: 0.1, width: 0.2, height: 0.3))
        XCTAssertNil(legacyController.maskedContainer.layer?.mask)
    }

    // MARK: - View identity preservation across mask transitions

    private final class IdentityProbeState {
        var appearCount = 0
        var seenTokens: [UUID] = []
    }

    private struct IdentityProbeView: View {
        let probe: IdentityProbeState
        @SwiftUI.State private var token = UUID()

        var body: some View {
            Color.clear
                .frame(width: 20, height: 20)
                .onAppear {
                    probe.appearCount += 1
                    probe.seenTokens.append(token)
                }
        }
    }

    private final class ProbeOverlayProvider: ModOverlayProvider {
        private let makeView: @MainActor (ModOverlayCanvas) -> AnyView

        init(makeView: @escaping @MainActor (ModOverlayCanvas) -> AnyView) {
            self.makeView = makeView
        }

        @MainActor
        func overlayView(canvas: ModOverlayCanvas) -> AnyView {
            makeView(canvas)
        }
    }

    @MainActor
    func testOverlayMaskToggleDoesNotFlipViewIdentity() throws {
        try waitForCoreManager()
        let prevDebug = OverlayOpacityMask.debugShowRegions
        defer { OverlayOpacityMask.debugShowRegions = prevDebug }
        OverlayOpacityMask.debugShowRegions = false

        let probe = IdentityProbeState()
        let provider = ProbeOverlayProvider { _ in
            AnyView(IdentityProbeView(probe: probe))
        }

        let controller = RootOverlayWindow(windowNibName: "RootOverlayWindow", alwaysMask: false)
        controller.viewModel.mods = ModOverlayLayerModel(
            providers: [(id: "identity-probe", provider: provider)],
            trackers: [controller.viewModel.playerTracker, controller.viewModel.opponentTracker]
        )

        let window = try XCTUnwrap(controller.window)
        window.setFrame(NSRect(x: 0, y: 0, width: 1920, height: 1080), display: false)
        func settle() {
            for _ in 0..<3 {
                controller.rootContainer.layoutSubtreeIfNeeded()
                controller.hostingView.layoutSubtreeIfNeeded()
                controller.hostingView.displayIfNeeded()
                spin(until: { false }, timeout: 0.03)
            }
        }

        settle()
        XCTAssertEqual(probe.appearCount, 1)
        let initialToken = try XCTUnwrap(probe.seenTokens.first)

        // Empty -> non-empty -> empty -> non-empty -> empty
        controller.viewModel.opacityMask.addMaskedRegion("BigCard", CGRect(x: 0.3, y: 0.2, width: 0.2, height: 0.3))
        XCTAssertNotNil(controller.maskedContainer.layer?.mask)
        settle()
        XCTAssertEqual(probe.appearCount, 1)

        controller.viewModel.opacityMask.removeMaskedRegion("BigCard")
        XCTAssertNil(controller.maskedContainer.layer?.mask)
        settle()
        XCTAssertEqual(probe.appearCount, 1)

        controller.viewModel.opacityMask.addMaskedRegion("FriendsList", CGRect(x: 0.7, y: 0.0, width: 0.3, height: 1.0))
        XCTAssertNotNil(controller.maskedContainer.layer?.mask)
        settle()
        controller.viewModel.opacityMask.removeMaskedRegion("FriendsList")
        XCTAssertNil(controller.maskedContainer.layer?.mask)
        settle()

        XCTAssertEqual(probe.appearCount, 1, "Toggling opacity mask must never recreate the main canvas subtree")
        XCTAssertEqual(probe.seenTokens, [initialToken])
    }

    // MARK: - Click-through & unmasked top-layer hover

    @MainActor
    func testRootContainerHitTestPassesThroughUnmaskedHostingView() throws {
        try waitForCoreManager()
        let controller = RootOverlayWindow(windowNibName: "RootOverlayWindow", alwaysMask: false)
        let provider = ProbeOverlayProvider { _ in
            AnyView(
                Button("Probe") {}
                    .frame(width: 200, height: 80)
                    .position(x: 300, y: 200)
            )
        }
        controller.viewModel.mods = ModOverlayLayerModel(
            providers: [(id: "hit-test-probe", provider: provider)],
            trackers: [controller.viewModel.playerTracker, controller.viewModel.opponentTracker]
        )

        let window = try XCTUnwrap(controller.window)
        window.setFrame(NSRect(x: 0, y: 0, width: 1920, height: 1080), display: false)
        for _ in 0..<3 {
            controller.rootContainer.layoutSubtreeIfNeeded()
            controller.hostingView.layoutSubtreeIfNeeded()
            controller.unmaskedHostingView.layoutSubtreeIfNeeded()
            spin(until: { false }, timeout: 0.03)
        }

        // Convert SwiftUI canvas point (300, 200) in hostingView (flipped) into rootContainer coords (y-up)
        let pointInRoot = controller.rootContainer.convert(NSPoint(x: 300, y: 200), from: controller.hostingView)
        XCTAssertNil(controller.unmaskedHostingView.hitTest(pointInRoot),
                     "PassthroughHostingView must never intercept hit testing")

        let hit = try XCTUnwrap(controller.rootContainer.hitTest(pointInRoot))
        XCTAssertTrue(hit === controller.hostingView || hit.isDescendant(of: controller.hostingView),
                      "Hit must land on hostingView or a descendant, got \(type(of: hit))")
        XCTAssertFalse(hit === controller.unmaskedHostingView || hit.isDescendant(of: controller.unmaskedHostingView))
    }

    @MainActor
    func testDiscoveryGuideTriggerReportsHoverRegionInCanvasSpace() throws {
        try waitForCoreManager()
        let prevBrowser = Settings.showBattlegroundsBrowser
        let prevGuides = Settings.showBattlegroundsGuides
        Settings.showBattlegroundsBrowser = true
        Settings.showBattlegroundsGuides = true
        defer {
            Settings.showBattlegroundsBrowser = prevBrowser
            Settings.showBattlegroundsGuides = prevGuides
        }

        let controller = RootOverlayWindow(windowNibName: "RootOverlayWindow", alwaysMask: false)
        let window = try XCTUnwrap(controller.window)
        let canvasBounds = CGRect(x: 0, y: 0, width: 1920, height: 1080)
        window.setFrame(canvasBounds, display: false)

        controller.viewModel.battlegroundsDiscoveryGuides.trigger = BattlegroundsDiscoveryGuideTrigger(
            content: .trinket(dbfId: 12345),
            x: 0.35,
            top: 0.25,
            width: 0.15,
            height: 0.25,
            placement: .right,
            verticalOffset: 0,
            alignsToStart: true
        )

        spin(until: {
            controller.rootContainer.layoutSubtreeIfNeeded()
            controller.unmaskedHostingView.layoutSubtreeIfNeeded()
            controller.unmaskedHostingView.displayIfNeeded()
            return controller.viewModel.discoveryGuideHoverRegions.contains {
                $0.id == HoverRegionID.discoveryGuideTrigger
            }
        }, timeout: 1.5)

        let region = try XCTUnwrap(
            controller.viewModel.discoveryGuideHoverRegions.first { $0.id == HoverRegionID.discoveryGuideTrigger }
        )
        XCTAssertGreaterThan(region.rect.width, 0)
        XCTAssertGreaterThan(region.rect.height, 0)
        XCTAssertTrue(canvasBounds.contains(region.rect),
                      "Reported hover rect \(region.rect) must fall within canvas \(canvasBounds)")
    }

    // MARK: - Watcher gating & inMenu() state cleanup

    func testSceneHandlerGatesBattlegroundsWatchersAndStopsPlayZoneWatcher() throws {
        try waitForCoreManager()
        Watchers.stop()
        SceneHandler.reset()
        defer {
            Watchers.stop()
            SceneHandler.reset()
        }

        // Constructed (.tournament) -> .gameplay: BG-only watchers stay stopped, playZoneWatcher runs
        SceneHandler.onSceneUpdate(prevMode: .tournament, mode: .gameplay,
                                   sceneLoaded: true, transitioning: false, loadingScreenPhase: .invalid)
        XCTAssertFalse(Watchers.choicesWatcher.isWatching)
        XCTAssertFalse(Watchers.specialShopChoicesStateWatcher.isWatching)
        XCTAssertFalse(Watchers.mulliganTooltipWatcher.isWatching)
        XCTAssertTrue(Watchers.playZoneWatcher.isWatching)

        // Leaving .gameplay -> .tournament: playZoneWatcher stops
        SceneHandler.onSceneUpdate(prevMode: .gameplay, mode: .tournament,
                                   sceneLoaded: true, transitioning: false, loadingScreenPhase: .invalid)
        XCTAssertFalse(Watchers.playZoneWatcher.isWatching)

        // Battlegrounds (.bacon) -> .gameplay: BG-only watchers start
        SceneHandler.onSceneUpdate(prevMode: .bacon, mode: .gameplay,
                                   sceneLoaded: true, transitioning: false, loadingScreenPhase: .invalid)
        XCTAssertTrue(Watchers.choicesWatcher.isWatching)
        XCTAssertTrue(Watchers.specialShopChoicesStateWatcher.isWatching)
        XCTAssertTrue(Watchers.mulliganTooltipWatcher.isWatching)
        XCTAssertTrue(Watchers.playZoneWatcher.isWatching)

        // Leaving .gameplay -> .bacon: all gameplay watchers stop
        SceneHandler.onSceneUpdate(prevMode: .gameplay, mode: .bacon,
                                   sceneLoaded: true, transitioning: false, loadingScreenPhase: .invalid)
        XCTAssertFalse(Watchers.choicesWatcher.isWatching)
        XCTAssertFalse(Watchers.specialShopChoicesStateWatcher.isWatching)
        XCTAssertFalse(Watchers.mulliganTooltipWatcher.isWatching)
        XCTAssertFalse(Watchers.playZoneWatcher.isWatching)
    }

    func testInMenuClearsCachedGameTypeAndMode() throws {
        try waitForCoreManager()
        let game = AppDelegate.instance().coreManager.game
        let prevInMenu = game.isInMenu
        let prevGameType = game._currentGameType
        let prevGameMode = game._currentGameMode
        defer {
            game.isInMenu = prevInMenu
            game._currentGameType = prevGameType
            game._currentGameMode = prevGameMode
        }

        game.isInMenu = false
        game._currentGameType = .gt_battlegrounds
        game._currentGameMode = .battlegrounds

        game.inMenu()

        XCTAssertTrue(game.isInMenu)
        XCTAssertEqual(game._currentGameType, .gt_unknown)
        XCTAssertEqual(game._currentGameMode, .none)
    }

    // MARK: - BoardOverlayViewModel same-value guards

    func testBoardOverlayClearAbilitiesSameValueGuard() {
        let board = BoardOverlayViewModel()
        var minionEmissions = 0
        var cancellables = [AnyCancellable]()
        for minion in board.opponentMinions + board.playerMinions {
            minion.objectWillChange.sink { _ in
                minionEmissions += 1
            }.store(in: &cancellables)
        }
        XCTAssertEqual(cancellables.count, BoardOverlayViewModel.maxBoardSize * 2)

        // Repeated clearAbilities() on already-empty minions must not publish
        board.clearAbilities()
        board.clearAbilities()
        XCTAssertEqual(minionEmissions, 0)

        // Populate one minion, then clear twice: only the first clear emits once
        let dummy = MercenariesAbilityModel(
            id: 0,
            data: MercAbilityData(entity: nil, card: nil, active: false, gameTurn: 1, hasTiers: false)
        )
        board.playerMinions[0].abilities = [dummy]
        minionEmissions = 0

        board.clearAbilities()
        XCTAssertEqual(minionEmissions, 1)
        board.clearAbilities()
        XCTAssertEqual(minionEmissions, 1)
    }

    func testBoardOverlayUpdateSameValueGuardPastThrottle() throws {
        try waitForCoreManager()
        let game = AppDelegate.instance().coreManager.game
        let player = Player(local: true, game: game)
        player.id = 1
        let opponent = Player(local: false, game: game)
        opponent.id = 2
        let board = BoardOverlayViewModel()

        // Seed baseline state
        board.update(player: player, opponent: opponent, isGameOver: false)

        var boardEmissions = 0
        var minionEmissions = 0
        var cancellables = [AnyCancellable]()
        board.objectWillChange.sink { _ in
            boardEmissions += 1
        }.store(in: &cancellables)
        for minion in board.opponentMinions + board.playerMinions {
            minion.objectWillChange.sink { _ in
                minionEmissions += 1
            }.store(in: &cancellables)
        }

        // Cross the 50ms throttle twice with identical state -> 0 emissions
        Thread.sleep(forTimeInterval: 0.06)
        board.update(player: player, opponent: opponent, isGameOver: false)
        Thread.sleep(forTimeInterval: 0.06)
        board.update(player: player, opponent: opponent, isGameOver: false)
        XCTAssertEqual(boardEmissions, 0)
        XCTAssertEqual(minionEmissions, 0)

        // Sanity check that the 50ms sleep actually crossed the throttle: a real change does emit
        let handCard = Entity(id: 9001)
        handCard[.zone] = Zone.hand.rawValue
        handCard[.controller] = player.id
        let previousEntity = game.entities[handCard.id]
        game.entities[handCard.id] = handCard
        defer {
            if let previousEntity {
                game.entities[handCard.id] = previousEntity
            } else {
                game.entities.removeValue(forKey: handCard.id)
            }
        }
        Thread.sleep(forTimeInterval: 0.06)
        board.update(player: player, opponent: opponent, isGameOver: false)
        XCTAssertGreaterThan(boardEmissions, 0, "A real handCount change past the 50ms throttle must still publish")
    }
}
