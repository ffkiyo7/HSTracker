//
//  Settings+Fork.swift
//  HSTracker
//
//  Fork only: keys that are not the tracker panel's (see Settings+Tracker.swift).
//  Defaults are dev's (docs/PLAN.md「与上游的默认值差异」).
//

import Foundation

extension Settings {
    static let keep_power_log = "keep_power_log"

    /// Upstream truncates `Power.log` to 0 bytes once Hearthstone quits and
    /// deletes it on the next start. Keep it so past games can be replayed
    /// offline (red dragon fixtures). Other logs are still cleaned up.
    @UserDefault(key: Settings.keep_power_log, defaultValue: true)
    static var keepPowerLog: Bool

    static let show_constructed_session_recap = "show_constructed_session_recap"

    /// Our constructed session recap. Not to be confused with upstream's
    /// `showSessionRecap`, which is the battlegrounds one.
    @UserDefault(key: Settings.show_constructed_session_recap, defaultValue: true)
    static var showConstructedSessionRecap: Bool

    // 红龙辅助的设置 10-15 起是 mod 的设置（`mod.red-dragon.*`，见 RDSettings）；
    // 老的 red_dragon_* 键由 ModManager.legacySettings 抄过去，键本身留在 UserDefaults 里给旧版用
}

/// Silently records hover enter/leave boundary samples for constructed matches
/// to `/Volumes/GM7/hstracker-corpus/hover-calibration/YYYY-MM.jsonl` (UTC).
///
/// Main-thread callers capture only O(1) values into `Sample` and hand it off
/// to `record(_:)`, which performs volume-mount gating and JSONL appends on a
/// serial `.utility` queue. Never creates `/Volumes/GM7` or `baseURL` when the
/// external corpus volume is absent.
final class HoverCalibrationLogger {
    struct RectPayload: Codable, Equatable {
        let x: Double
        let y: Double
        let w: Double
        let h: Double

        init(_ rect: NSRect) {
            self.x = Double(rect.origin.x)
            self.y = Double(rect.origin.y)
            self.w = Double(rect.size.width)
            self.h = Double(rect.size.height)
        }
    }

    struct PointPayload: Codable, Equatable {
        let x: Double
        let y: Double

        init(_ point: NSPoint) {
            self.x = Double(point.x)
            self.y = Double(point.y)
        }
    }

    struct Sample {
        let timestamp: Date
        let gameId: String
        let build: Int
        let isFullscreen: Bool
        let isGameInForeground: Bool
        let isMulliganDone: Bool
        let windowFrame: NSRect
        let windowFrameSource: String
        /// Milliseconds since the AX window poll last refreshed `windowFrame`
        /// (polled every 2.5s); nil before the first poll. Lets offline cleaning
        /// drop samples taken right after the window moved.
        let windowFrameAgeMs: Int?
        let screenFrame: NSRect
        let backingScaleFactor: CGFloat
        let cursorScreen: NSPoint
        let cardId: String
        let side: Int
        let isHand: Bool
        let zonePosition: Int
        let zoneSize: Int
        let playerBoardCount: Int
        let opponentBoardCount: Int

        init(timestamp: Date = Date(),
             gameId: String,
             build: Int,
             isFullscreen: Bool,
             isGameInForeground: Bool,
             isMulliganDone: Bool,
             windowFrame: NSRect,
             windowFrameSource: String = "ax_cached",
             windowFrameAgeMs: Int? = nil,
             screenFrame: NSRect,
             backingScaleFactor: CGFloat,
             cursorScreen: NSPoint,
             cardId: String,
             side: Int,
             isHand: Bool,
             zonePosition: Int,
             zoneSize: Int,
             playerBoardCount: Int,
             opponentBoardCount: Int) {
            self.timestamp = timestamp
            self.gameId = gameId
            self.build = build
            self.isFullscreen = isFullscreen
            self.isGameInForeground = isGameInForeground
            self.isMulliganDone = isMulliganDone
            self.windowFrame = windowFrame
            self.windowFrameSource = windowFrameSource
            self.windowFrameAgeMs = windowFrameAgeMs
            self.screenFrame = screenFrame
            self.backingScaleFactor = backingScaleFactor
            self.cursorScreen = cursorScreen
            self.cardId = cardId
            self.side = side
            self.isHand = isHand
            self.zonePosition = zonePosition
            self.zoneSize = zoneSize
            self.playerBoardCount = playerBoardCount
            self.opponentBoardCount = opponentBoardCount
        }
    }

    private struct PreviousHover {
        let gameId: String
        let cardId: String
        let side: Int
        let isHand: Bool
        let zonePosition: Int
        let zoneSize: Int
    }

    private struct Record: Encodable {
        let schemaVersion: Int
        let ts: String
        let event: String
        let gameId: String
        let build: Int
        let isFullscreen: Bool
        let isGameInForeground: Bool
        let isMulliganDone: Bool
        let windowFrame: RectPayload
        let windowFrameSource: String
        let windowFrameAgeMs: Int?
        let screenFrame: RectPayload
        let backingScaleFactor: Double
        let cursorScreen: PointPayload
        let normX: Double?
        let normY: Double?
        let cardId: String
        let side: Int
        let isHand: Bool
        let zonePosition: Int
        let zoneSize: Int
        let playerBoardCount: Int
        let opponentBoardCount: Int
        let prevCardId: String?
        let prevSide: Int?
        let prevIsHand: Bool?
        let prevZonePosition: Int?
        let prevZoneSize: Int?
    }

    static let defaultVolumeURL = URL(fileURLWithPath: "/Volumes/GM7", isDirectory: true)
    static let defaultBaseURL = URL(fileURLWithPath: "/Volumes/GM7/hstracker-corpus", isDirectory: true)

    static let shared = HoverCalibrationLogger(
        baseURL: defaultBaseURL,
        volumeURL: defaultVolumeURL,
        requireExternalVolume: true,
        enabled: !AppDelegate.isRunningTests
    )

    private let baseURL: URL
    private let volumeURL: URL
    private let requireExternalVolume: Bool
    private let enabled: Bool
    private let queue = DispatchQueue(label: "net.hearthsim.hstracker.hoverCalibration", qos: .utility)

    private var previousHover: PreviousHover?

    private let isoFormatter: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter
    }()

    private let monthFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        formatter.dateFormat = "yyyy-MM"
        return formatter
    }()

    private let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return encoder
    }()

    init(baseURL: URL,
         volumeURL: URL = HoverCalibrationLogger.defaultVolumeURL,
         requireExternalVolume: Bool = true,
         enabled: Bool = true) {
        self.baseURL = baseURL
        self.volumeURL = volumeURL
        self.requireExternalVolume = requireExternalVolume
        self.enabled = enabled
    }

    static func isMountedIndependentVolume(_ volumeURL: URL, fileManager: FileManager = .default) -> Bool {
        var isDir: ObjCBool = false
        guard fileManager.fileExists(atPath: volumeURL.path, isDirectory: &isDir), isDir.boolValue else {
            return false
        }
        guard let values = try? volumeURL.resourceValues(forKeys: [.volumeURLKey]),
              let actualVolume = values.volume else {
            return false
        }
        let actualPath = actualVolume.resolvingSymlinksInPath().standardizedFileURL.path
        let expectedPath = volumeURL.resolvingSymlinksInPath().standardizedFileURL.path
        return actualPath == expectedPath
    }

    func record(_ sample: Sample) {
        guard enabled else {
            return
        }
        queue.async { [self] in
            self.recordLocked(sample)
        }
    }

    func flush() {
        queue.sync {}
    }

    private func recordLocked(_ sample: Sample) {
        let event: String
        let prevForRecord: PreviousHover?

        if !sample.cardId.isEmpty {
            event = "enter"
            prevForRecord = nil
            previousHover = PreviousHover(
                gameId: sample.gameId,
                cardId: sample.cardId,
                side: sample.side,
                isHand: sample.isHand,
                zonePosition: sample.zonePosition,
                zoneSize: sample.zoneSize
            )
        } else {
            guard let prev = previousHover else {
                return
            }
            previousHover = nil
            if !sample.gameId.isEmpty && !prev.gameId.isEmpty && prev.gameId != sample.gameId {
                return
            }
            event = "leave"
            prevForRecord = prev
        }

        let fileManager = FileManager.default
        if requireExternalVolume && !Self.isMountedIndependentVolume(volumeURL, fileManager: fileManager) {
            return
        }
        var isBaseDir: ObjCBool = false
        guard fileManager.fileExists(atPath: baseURL.path, isDirectory: &isBaseDir), isBaseDir.boolValue else {
            return
        }

        let normX: Double? = sample.windowFrame.width > 0
            ? Double((sample.cursorScreen.x - sample.windowFrame.minX) / sample.windowFrame.width)
            : nil
        let normY: Double? = sample.windowFrame.height > 0
            ? Double((sample.windowFrame.maxY - sample.cursorScreen.y) / sample.windowFrame.height)
            : nil

        let record = Record(
            schemaVersion: 1,
            ts: isoFormatter.string(from: sample.timestamp),
            event: event,
            gameId: sample.gameId,
            build: sample.build,
            isFullscreen: sample.isFullscreen,
            isGameInForeground: sample.isGameInForeground,
            isMulliganDone: sample.isMulliganDone,
            windowFrame: RectPayload(sample.windowFrame),
            windowFrameSource: sample.windowFrameSource,
            windowFrameAgeMs: sample.windowFrameAgeMs,
            screenFrame: RectPayload(sample.screenFrame),
            backingScaleFactor: Double(sample.backingScaleFactor),
            cursorScreen: PointPayload(sample.cursorScreen),
            normX: normX,
            normY: normY,
            cardId: sample.cardId,
            side: sample.side,
            isHand: sample.isHand,
            zonePosition: sample.zonePosition,
            zoneSize: sample.zoneSize,
            playerBoardCount: sample.playerBoardCount,
            opponentBoardCount: sample.opponentBoardCount,
            prevCardId: prevForRecord?.cardId,
            prevSide: prevForRecord?.side,
            prevIsHand: prevForRecord?.isHand,
            prevZonePosition: prevForRecord?.zonePosition,
            prevZoneSize: prevForRecord?.zoneSize
        )

        let calibrationDir = baseURL.appendingPathComponent("hover-calibration", isDirectory: true)
        var isCalDir: ObjCBool = false
        if !fileManager.fileExists(atPath: calibrationDir.path, isDirectory: &isCalDir) {
            do {
                try fileManager.createDirectory(at: calibrationDir, withIntermediateDirectories: false, attributes: nil)
            } catch {
                return
            }
        } else if !isCalDir.boolValue {
            return
        }

        let monthName = monthFormatter.string(from: sample.timestamp)
        let fileURL = calibrationDir.appendingPathComponent("\(monthName).jsonl")

        guard var payload = try? encoder.encode(record) else {
            return
        }
        payload.append(0x0A)

        if fileManager.fileExists(atPath: fileURL.path) {
            guard let handle = try? FileHandle(forWritingTo: fileURL) else {
                return
            }
            defer {
                try? handle.close()
            }
            do {
                try handle.seekToEnd()
                try handle.write(contentsOf: payload)
            } catch {
                return
            }
        } else {
            try? payload.write(to: fileURL, options: .atomic)
        }
    }
}
