import AppKit
import CoreGraphics
import QuartzCore
import SwiftUI

enum ProbeMode: String, CaseIterable {
    case p1 = "P1"
    case p2 = "P2"
    case p2b = "P2b"
    case p3 = "P3"
    case p4 = "P4"
    case p4b = "P4b"
    case p5 = "P5"
    case p6 = "P6"
    case v1 = "V1"
    case v2 = "V2"
    case v3 = "V3"
}

@MainActor
final class TickModel: ObservableObject {
    @Published var tick: Int = 0
}

struct StripContentView: View {
    let title: String
    @ObservedObject var ticker: TickModel
    let showTick: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.system(size: 12, weight: .bold, design: .monospaced))
                .foregroundStyle(.white)
            if showTick {
                Text(String(format: "tick: %06d", ticker.tick))
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .foregroundStyle(.yellow)
            }
            ForEach(0..<14, id: \.self) { idx in
                RoundedRectangle(cornerRadius: 3)
                    .fill(Color.white.opacity(idx.isMultiple(of: 2) ? 0.14 : 0.08))
                    .frame(height: 22)
                    .overlay(alignment: .leading) {
                        Text("Card Row \(idx + 1)")
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.white.opacity(0.85))
                            .padding(.leading, 6)
                    }
            }
            Spacer(minLength: 0)
        }
        .padding(8)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.black.opacity(0.42))
        .overlay(Rectangle().stroke(Color.cyan.opacity(0.85), lineWidth: 2))
    }
}

struct BadgeBoxView: View {
    let title: String
    let accent: Color
    @ObservedObject var ticker: TickModel
    let showStep: Bool

    var body: some View {
        VStack(spacing: 4) {
            Text(title)
                .font(.system(size: 13, weight: .bold, design: .monospaced))
                .foregroundStyle(.white)
            if showStep {
                Text("step #\(ticker.tick)")
                    .font(.system(size: 12, weight: .semibold, design: .monospaced))
                    .foregroundStyle(accent)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.black.opacity(0.50))
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(accent, lineWidth: 2))
    }
}

struct FullscreenOverlayView: View {
    let leftTitle: String
    let rightTitle: String
    let stripWidth: CGFloat
    @ObservedObject var ticker: TickModel
    let showTick: Bool
    let applyFullScreenMask: Bool
    let banner: String?

    var body: some View {
        let base = ZStack(alignment: .top) {
            HStack(spacing: 0) {
                StripContentView(title: leftTitle, ticker: ticker, showTick: false)
                    .frame(width: stripWidth)
                    .frame(maxHeight: .infinity)
                Spacer(minLength: 0)
                StripContentView(title: rightTitle, ticker: ticker, showTick: showTick)
                    .frame(width: stripWidth)
                    .frame(maxHeight: .infinity)
            }
            if let banner {
                BadgeBoxView(title: banner, accent: .green, ticker: ticker, showStep: true)
                    .frame(width: 420, height: 84)
                    .padding(.top, 72)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)

        if applyFullScreenMask {
            base.mask(
                ZStack {
                    Rectangle().fill(Color.black)
                }
                .compositingGroup()
            )
        } else {
            base
        }
    }
}

@MainActor
final class ProbeAppDelegate: NSObject, NSApplicationDelegate {
    let mode: ProbeMode
    let duration: Double?

    private var panels: [NSPanel] = []
    private let ticker = TickModel()
    private var timer: Timer?
    private var stopTimer: Timer?
    private var sigSources: [DispatchSourceSignal] = []

    init(mode: ProbeMode, duration: Double?) {
        self.mode = mode
        self.duration = duration
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
        installSignalHandlers()

        let screen = detectTargetScreen()
        let canvas = screen.frame
        let scale = screen.backingScaleFactor
        print(String(format: "[OverlayProbe] mode=%@ screen=(%.0f,%.0f %.0fx%.0f pt @ %.1fx)",
                     mode.rawValue, canvas.minX, canvas.minY, canvas.width, canvas.height, scale))

        setupMode(canvas: canvas)

        if let duration, duration > 0 {
            stopTimer = Timer.scheduledTimer(withTimeInterval: duration, repeats: false) { _ in
                Task { @MainActor in
                    print("[OverlayProbe] duration \(duration)s reached, exiting.")
                    NSApp.terminate(nil)
                }
            }
        }
    }

    private func installSignalHandlers() {
        for sig in [SIGINT, SIGTERM] {
            signal(sig, SIG_IGN)
            let src = DispatchSource.makeSignalSource(signal: sig, queue: .main)
            src.setEventHandler {
                print("[OverlayProbe] received signal \(sig), exiting.")
                NSApp.terminate(nil)
            }
            src.resume()
            sigSources.append(src)
        }
    }

    private func detectTargetScreen() -> NSScreen {
        let screens = NSScreen.screens
        guard let primary = screens.first else {
            fatalError("No NSScreen available")
        }
        let primaryHeight = primary.frame.height
        if let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] {
            var bestRect: NSRect?
            var bestArea: CGFloat = 0
            for info in list {
                guard let owner = info[kCGWindowOwnerName as String] as? String,
                      owner == "Hearthstone",
                      let boundsDict = info[kCGWindowBounds as String] as? NSDictionary,
                      let cgRect = CGRect(dictionaryRepresentation: boundsDict),
                      cgRect.width >= 300, cgRect.height >= 200 else { continue }
                let area = cgRect.width * cgRect.height
                if area > bestArea {
                    bestArea = area
                    bestRect = NSRect(x: cgRect.origin.x,
                                      y: primaryHeight - cgRect.origin.y - cgRect.height,
                                      width: cgRect.width,
                                      height: cgRect.height)
                }
            }
            if let hsRect = bestRect {
                if let matched = screens.max(by: {
                    let a = $0.frame.intersection(hsRect)
                    let b = $1.frame.intersection(hsRect)
                    return (a.width * a.height) < (b.width * b.height)
                }) {
                    return matched
                }
            }
        }
        return NSScreen.main ?? primary
    }

    private func topDownRect(in canvas: NSRect, x: CGFloat, topY: CGFloat, w: CGFloat, h: CGFloat) -> NSRect {
        NSRect(x: canvas.minX + x, y: canvas.maxY - topY - h, width: w, height: h)
    }

    private func makePanel<Content: View>(frame: NSRect,
                                          evenOddHole: CGRect? = nil,
                                          orderFrontNow: Bool = true,
                                          @ViewBuilder content: () -> Content) -> NSPanel {
        let panel = NSPanel(contentRect: frame,
                            styleMask: [.borderless, .nonactivatingPanel],
                            backing: .buffered,
                            defer: false)
        panel.isFloatingPanel = true
        panel.hidesOnDeactivate = false
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.ignoresMouseEvents = true
        panel.isReleasedWhenClosed = false
        panel.level = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.normalWindow)) + 1)
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]

        let hosting = NSHostingView(rootView: content())
        hosting.frame = NSRect(origin: .zero, size: frame.size)
        hosting.autoresizingMask = [.width, .height]

        if let hole = evenOddHole {
            let container = NSView(frame: NSRect(origin: .zero, size: frame.size))
            container.wantsLayer = true
            container.addSubview(hosting)
            panel.contentView = container
            container.layoutSubtreeIfNeeded()

            let maskLayer = CAShapeLayer()
            maskLayer.frame = container.bounds
            let path = CGMutablePath()
            path.addRect(container.bounds)
            path.addRect(hole)
            maskLayer.path = path
            maskLayer.fillRule = .evenOdd
            if let rootLayer = container.layer {
                rootLayer.mask = maskLayer
                print("[OverlayProbe] CAShapeLayer even-odd mask attached (bounds=\(Int(container.bounds.width))x\(Int(container.bounds.height)), hole=\(Int(hole.width))x\(Int(hole.height)))")
            } else {
                fputs("[OverlayProbe] WARNING: container.layer was nil, mask NOT attached!\n", stderr)
            }
        } else {
            panel.contentView = hosting
        }

        panel.setFrame(frame, display: true, animate: false)
        if orderFrontNow {
            panel.orderFrontRegardless()
        } else {
            panel.orderOut(nil)
        }
        panels.append(panel)
        return panel
    }

    private func start10HzTicker() {
        timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.ticker.tick += 1
            }
        }
    }

    private func setupMode(canvas: NSRect) {
        let sx = canvas.width / 1920.0
        let sy = canvas.height / 1080.0
        let stripW: CGFloat = 171

        switch mode {
        case .p1:
            let r = topDownRect(in: canvas, x: 0, topY: 0, w: 1, h: 1)
            _ = makePanel(frame: r) {
                Color.white.opacity(0.02).frame(width: 1, height: 1)
            }
            print("[OverlayProbe] P1 ready: 1x1 pt transparent panel")

        case .p2:
            let left = topDownRect(in: canvas, x: 0, topY: 0, w: stripW, h: canvas.height)
            let right = topDownRect(in: canvas, x: canvas.width - stripW, topY: 0, w: stripW, h: canvas.height)
            _ = makePanel(frame: left) { StripContentView(title: "P2 LEFT", ticker: ticker, showTick: false) }
            _ = makePanel(frame: right) { StripContentView(title: "P2 RIGHT", ticker: ticker, showTick: false) }
            print("[OverlayProbe] P2 ready: 2 narrow static panels (\(Int(stripW))x\(Int(canvas.height)) pt)")

        case .p2b:
            let specs: [(String, CGRect)] = [
                ("P2b W1-L", CGRect(x: 0, y: 0, width: 171 * sx, height: 945 * sy)),
                ("P2b W2-R", CGRect(x: canvas.width - 171 * sx, y: 0, width: 171 * sx, height: 1080 * sy)),
                ("P2b W3-Sec", CGRect(x: 288 * sx, y: 54 * sy, width: 180 * sx, height: 432 * sy)),
                ("P2b W4-ColR", CGRect(x: 1205 * sx, y: 280 * sy, width: 180 * sx, height: 560 * sy)),
                ("P2b W5-ColL", CGRect(x: 607 * sx, y: 242 * sy, width: 72 * sx, height: 540 * sy)),
                ("P2b W6-Top", CGRect(x: 610 * sx, y: 12 * sy, width: 700 * sx, height: 56 * sy)),
            ]
            for (name, r) in specs {
                let frame = topDownRect(in: canvas, x: r.minX, topY: r.minY, w: r.width, h: r.height)
                _ = makePanel(frame: frame) {
                    BadgeBoxView(title: name, accent: .blue.opacity(0.8), ticker: ticker, showStep: false)
                }
            }
            print("[OverlayProbe] P2b ready: 6 tight static panels")

        case .p3:
            _ = makePanel(frame: canvas) {
                FullscreenOverlayView(leftTitle: "P3 LEFT", rightTitle: "P3 RIGHT", stripWidth: stripW,
                                      ticker: ticker, showTick: false, applyFullScreenMask: false, banner: nil)
            }
            print("[OverlayProbe] P3 ready: 1 fullscreen static panel (no mask)")

        case .p4:
            _ = makePanel(frame: canvas) {
                FullscreenOverlayView(leftTitle: "P4 LEFT", rightTitle: "P4 RIGHT", stripWidth: stripW,
                                      ticker: ticker, showTick: false, applyFullScreenMask: true, banner: nil)
            }
            print("[OverlayProbe] P4 ready: 1 fullscreen static panel + fullscreen .mask(.compositingGroup())")

        case .p4b:
            let left = topDownRect(in: canvas, x: 0, topY: 0, w: stripW, h: canvas.height)
            let right = topDownRect(in: canvas, x: canvas.width - stripW, topY: 0, w: stripW, h: canvas.height)
            let hole = CGRect(x: 0, y: canvas.height * 0.35, width: stripW, height: 240)
            _ = makePanel(frame: left, evenOddHole: hole) {
                StripContentView(title: "P4b LEFT", ticker: ticker, showTick: false)
            }
            _ = makePanel(frame: right, evenOddHole: hole) {
                StripContentView(title: "P4b RIGHT", ticker: ticker, showTick: false)
            }
            print("[OverlayProbe] P4b ready: 2 narrow panels + local CAShapeLayer even-odd mask")

        case .p5:
            _ = makePanel(frame: canvas) {
                FullscreenOverlayView(leftTitle: "P5 LEFT", rightTitle: "P5 RIGHT", stripWidth: stripW,
                                      ticker: ticker, showTick: true, applyFullScreenMask: true, banner: nil)
            }
            start10HzTicker()
            print("[OverlayProbe] P5 ready: P4 + 10 Hz text tick")

        case .p6:
            let left = topDownRect(in: canvas, x: 0, topY: 0, w: stripW, h: canvas.height)
            let right = topDownRect(in: canvas, x: canvas.width - stripW, topY: 0, w: stripW, h: canvas.height)
            _ = makePanel(frame: left) { StripContentView(title: "P6 LEFT", ticker: ticker, showTick: false) }
            _ = makePanel(frame: right) { StripContentView(title: "P6 RIGHT", ticker: ticker, showTick: true) }
            start10HzTicker()
            print("[OverlayProbe] P6 ready: P2 + 10 Hz text tick")

        case .v1:
            let fA = topDownRect(in: canvas, x: 780 * sx, topY: 90 * sy, w: 260, h: 90)
            let fB = topDownRect(in: canvas, x: 860 * sx, topY: 140 * sy, w: 360, h: 140)
            let panel = makePanel(frame: fA) {
                BadgeBoxView(title: "V1 RESIZE/MOVE", accent: .orange, ticker: ticker, showStep: true)
            }
            print("[OverlayProbe] V1 ready: persistent small panel resizing/moving every 2s (never orderOut)")
            timer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self, weak panel] _ in
                Task { @MainActor in
                    guard let self, let panel else { return }
                    self.ticker.tick += 1
                    let target = self.ticker.tick.isMultiple(of: 2) ? fA : fB
                    panel.setFrame(target, display: true, animate: false)
                    print("[V1] step #\(self.ticker.tick) setFrame -> \(Int(target.width))x\(Int(target.height)) at (\(Int(target.minX)),\(Int(target.minY))) visible=\(panel.isVisible)")
                }
            }

        case .v2:
            let frame = topDownRect(in: canvas, x: 780 * sx, topY: 90 * sy, w: 320, h: 100)
            let panel = makePanel(frame: frame, orderFrontNow: true) {
                BadgeBoxView(title: "V2 ORDEROUT/FRONT", accent: .cyan, ticker: ticker, showStep: true)
            }
            var shown = true
            print("[OverlayProbe] V2 ready: toggling orderOut <-> orderFront every 2s")
            timer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self, weak panel] _ in
                Task { @MainActor in
                    guard let self, let panel else { return }
                    shown.toggle()
                    if shown {
                        self.ticker.tick += 1
                        panel.orderFrontRegardless()
                        print("[V2] cycle #\(self.ticker.tick) -> orderFrontRegardless (SHOULD BE VISIBLE)")
                    } else {
                        panel.orderOut(nil)
                        print("[V2] cycle #\(self.ticker.tick) -> orderOut (HIDDEN)")
                    }
                }
            }

        case .v3:
            let panel = makePanel(frame: canvas, orderFrontNow: false) {
                FullscreenOverlayView(leftTitle: "V3 LEFT", rightTitle: "V3 RIGHT", stripWidth: stripW,
                                      ticker: ticker, showTick: false, applyFullScreenMask: false,
                                      banner: "V3 SHOWN AFTER ORDEROUT")
            }
            var shown = false
            print("[OverlayProbe] V3 ready: starts HIDDEN (orderOut, simulating menu) for 5s, then orderFront for 5s")
            timer = Timer.scheduledTimer(withTimeInterval: 5.0, repeats: true) { [weak self, weak panel] _ in
                Task { @MainActor in
                    guard let self, let panel else { return }
                    shown.toggle()
                    if shown {
                        self.ticker.tick += 1
                        panel.orderFrontRegardless()
                        print("[V3] cycle #\(self.ticker.tick) -> orderFrontRegardless (MATCH ENTERED: SHOULD BE VISIBLE)")
                    } else {
                        panel.orderOut(nil)
                        print("[V3] cycle #\(self.ticker.tick) -> orderOut (BACK TO MENU: HIDDEN)")
                    }
                }
            }
        }
    }
}

@main
@MainActor
struct OverlayProbeEntry {
    static func usage() -> Never {
        let modes = ProbeMode.allCases.map(\.rawValue).joined(separator: " | ")
        fputs("Usage: OverlayProbe --mode <\(modes)> [--duration <seconds>]\n", stderr)
        exit(2)
    }

    static func main() {
        setbuf(stdout, nil)

        var modeArg: String?
        var durationArg: Double?
        var idx = 1
        let args = CommandLine.arguments
        while idx < args.count {
            switch args[idx] {
            case "--mode", "-m":
                idx += 1
                guard idx < args.count else { usage() }
                modeArg = args[idx]
            case "--duration", "-d":
                idx += 1
                guard idx < args.count, let val = Double(args[idx]) else { usage() }
                durationArg = val
            case "--help", "-h":
                usage()
            default:
                if modeArg == nil {
                    modeArg = args[idx]
                } else {
                    usage()
                }
            }
            idx += 1
        }

        guard let raw = modeArg,
              let mode = ProbeMode.allCases.first(where: { $0.rawValue.caseInsensitiveCompare(raw) == .orderedSame }) else {
            usage()
        }

        let app = NSApplication.shared
        let delegate = ProbeAppDelegate(mode: mode, duration: durationArg)
        app.delegate = delegate
        app.run()
    }
}
