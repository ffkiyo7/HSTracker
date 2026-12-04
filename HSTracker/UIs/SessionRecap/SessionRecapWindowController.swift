//
//  SessionRecapWindowController.swift
//  HSTracker
//
//  Plain window at the normal level: the recap has to survive Hearthstone
//  quitting, so it is not an overlay and `hideAllWhenGameInBackground` does not
//  reach it. It never disappears on its own.
//

import AppKit
import SwiftUI

final class SessionRecapWindowController: NSWindowController, NSWindowDelegate {
    private static var retained: SessionRecapWindowController?

    private var onClose: (() -> Void)?
    private var statistics: Statistics?

    /// Ends the running session and puts its recap on screen. Returns false when
    /// nothing was shown (setting off, no session, no constructed game), which
    /// is what tells `CoreManager` it may quit right away.
    @discardableResult
    static func showIfNeeded(onClose: @escaping () -> Void) -> Bool {
        assertMainThread()
        guard Settings.showConstructedSessionRecap else {
            logger.info("Session recap: setting is off")
            return false
        }
        let start = SessionRecap.sessionStart
        guard let summary = SessionRecap.endSession() else {
            logger.info("Session recap: nothing to show (session start \(String(describing: start)))")
            return false
        }
        logger.info("Session recap: showing \(summary.record.total) games since \(summary.start)")
        if let previous = retained {
            // A recap left open from the last session is replaced, and its own
            // close callback must not run — that one may quit the app.
            previous.onClose = nil
            retained = nil
            previous.window?.close()
        }
        let controller = SessionRecapWindowController(summary: summary, onClose: onClose)
        retained = controller
        // Hearthstone quitting from fullscreen tears its Space down right after
        // this call: a window put up now lands where it cannot be seen and the
        // activation is lost again (11-30: active +0.2 s, Space switched
        // +0.22 s, inactive +0.3 s). Put it up once that has settled.
        DispatchQueue.main.asyncAfter(deadline: .now() + presentDelay) {
            guard retained === controller, let window = controller.window else {
                return
            }
            placeOnHearthstoneScreen(window)
            controller.showWindow(nil)
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
                logger.info("Session recap: on screen (visible: \(window.isVisible), "
                    + "active space: \(window.isOnActiveSpace), app active: \(NSApp.isActive), "
                    + "occlusion visible: \(window.occlusionState.contains(.visible)), "
                    + "screen: \(window.screen?.localizedName ?? "none"), frame: \(window.frame))")
            }
        }
        return true
    }

    private static let presentDelay = 1.0

    /// `center()` puts the window on whichever display it happens to fall on,
    /// and with several displays that need not be the one Hearthstone was on
    /// (12-03: two monitors plus a virtual one; the recap was logged on screen
    /// and listed in the Dock menu, yet never seen). Centre it where
    /// Hearthstone's window last was.
    private static func placeOnHearthstoneScreen(_ window: NSWindow) {
        let hearthstone = SizeHelper.hearthstoneWindow.frame
        let center = NSPoint(x: hearthstone.midX, y: hearthstone.midY)
        guard let screen = NSScreen.screens.first(where: { NSPointInRect(center, $0.frame) })
                ?? NSScreen.screens.first else {
            return
        }
        let visible = screen.visibleFrame
        var frame = window.frame
        frame.size.height = min(frame.height, visible.height * 0.8)
        frame.origin = NSPoint(x: visible.midX - frame.width / 2, y: visible.midY - frame.height / 2)
        window.setFrame(frame, display: false)
    }

    /// Hearthstone is back: a recap left open from the last session stays on
    /// screen, but the quit it carried belonged to that session, so closing it
    /// now only closes the window.
    static func sessionDidBegin() {
        assertMainThread()
        retained?.onClose = nil
    }

    private convenience init(summary: SessionRecapSummary, onClose: @escaping () -> Void) {
        let height = min(SessionRecapView.preferredHeight(for: summary),
                         (NSScreen.main?.visibleFrame.height ?? 900) * 0.8)
        let size = NSSize(width: SessionRecapStyle.width, height: height)
        let window = SessionRecapWindow(contentRect: NSRect(origin: .zero, size: size),
                                        styleMask: [.titled, .closable, .resizable],
                                        backing: .buffered,
                                        defer: false)
        self.init(window: window)
        self.onClose = onClose

        window.title = SessionRecapWindowController.title(for: summary)
        window.delegate = self
        window.isReleasedWhenClosed = false
        // Follows HSTracker to whichever Space is active when it is activated,
        // instead of staying on the one it was first ordered in on.
        window.collectionBehavior = [.moveToActiveSpace]
        window.backgroundColor = NSColor(red: 0x23 / 255, green: 0x27 / 255, blue: 0x2A / 255, alpha: 1)
        let hosting = NSHostingController(rootView: SessionRecapView(
            summary: summary,
            onOpenStatistics: { [weak self] deckId in self?.openStatistics(deckId: deckId) },
            onClose: { [weak self] in self?.window?.performClose(nil) }))
        // Without this the hosting controller propagates the whole table's
        // height as the window's preferred size and the 80% cap never holds.
        hosting.sizingOptions = []
        window.contentViewController = hosting
        window.setContentSize(size)
        window.center()
    }

    private static func title(for summary: SessionRecapSummary) -> String {
        let formatter = SessionRecapView.time
        return String.localizedString("session_recap_title", comment: "")
            + " · \(formatter.string(from: summary.start)) – \(formatter.string(from: summary.end))"
    }

    /// Reuses the deck manager's statistics window as a sheet on the recap: its
    /// Close button ends a sheet on its parent, so a standalone window would
    /// leave that button dead.
    private func openStatistics(deckId: String) {
        guard let window, statistics == nil, let deck = RealmHelper.getDeck(with: deckId) else {
            return
        }
        let controller = Statistics(windowNibName: "Statistics")
        controller.deck = deck
        guard let statisticsWindow = controller.window else {
            return
        }
        statistics = controller
        window.beginSheet(statisticsWindow) { [weak self] _ in
            self?.statistics = nil
        }
    }

    func windowWillClose(_ notification: Notification) {
        let onClose = self.onClose
        self.onClose = nil
        let event = NSApp.currentEvent
        logger.info("Session recap: window closing (runs quit callback: \(onClose != nil), "
            + "event type: \(String(describing: event?.type.rawValue)), "
            + "key: \(String(describing: event?.type == .keyDown ? event?.keyCode : nil)))")
        // Dropping the last reference from inside the notification would
        // deallocate the window that is sending it.
        DispatchQueue.main.async { [weak self] in
            if SessionRecapWindowController.retained === self {
                SessionRecapWindowController.retained = nil
            }
        }
        onClose?()
    }
}

private final class SessionRecapWindow: NSWindow {
    override func cancelOperation(_ sender: Any?) {
        performClose(sender)
    }
}
