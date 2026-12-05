//
//  LogReaderTests.swift
//  HSTracker
//
//  Created by Istvan Fehervari on 21/03/2017.
//  Copyright © 2017 Benjamin Michotte. All rights reserved.
//

import XCTest
import Foundation

@testable import HSTracker

class LogReaderTests: HSTrackerTests {
	
	override func setUp() {
		super.setUp()
	}
	
	override func tearDown() {
		super.tearDown()
	}
	
	func testTimeStamp() {
		
		let lines = ["D 00:06:10.0000000 GameState",
		             "D 00:06:10.0010000 GameState",
		             "D 00:06:10 GameState.DebugPrintPower() -     tag=ZONE value=PLAY",
		             "D 00:06:10.0010001 GameState"
                    ]
		let loglines = lines.map { LogLine(namespace: .power, line: $0) }
	
		XCTAssertEqual(loglines[0].time, loglines[2].time)
		XCTAssert(loglines[1].time > loglines[2].time, "\(loglines[1].time) is not bigger than \(loglines[2].time)")
        XCTAssert(loglines[3].time > loglines[1].time, "\(loglines[3].time) is not bigger than \(loglines[1].time)")
	}
	
	func testLineContent() {
		let line = "D 00:06:10.0012345 GameState.DebugPrintPower() -     tag=ZONE value=PLAY"
		let lineItem = LogLine(namespace: .power, line: line)
		
		let dateStringFormatter = LogDateFormatter()
		dateStringFormatter.dateFormat = "HH:mm:ss.SSSSSSS"
		
		let str = String(format: "D %@ %@",dateStringFormatter.string(from: lineItem.time), lineItem.content)
		XCTAssertEqual(line, str)
	}
	
	func testDayRollover() {
		
		let future = LogDate(date: Calendar.current.date(byAdding: .second, value: 5, to: Date())!)
		if trimTime(date: future) > trimTime(date: LogDate()) {
			Thread.sleep(forTimeInterval: 5)
		}
		
		let line = "D 23:59:59.9999999 GameState.DebugPrintPower() -     tag=ZONE value=PLAY"
		let lineItem = LogLine(namespace: .power, line: line)

		XCTAssertEqual(trimTime(date: lineItem.time), trimTime(date: LogDate(date: Calendar.current.date(byAdding: .day, value: -1, to: Date())!) ))
	}
	
	func trimTime(date: LogDate) -> LogDate {
		let dateFormatter = LogDateFormatter()
		dateFormatter.timeStyle = DateFormatter.Style.none
		dateFormatter.dateStyle = DateFormatter.Style.short
		
		let str = dateFormatter.string(from: date) // 12/15/16
		
		return dateFormatter.date(from: str)!
	}

    // MARK: - Helpers

    private func makeTempDirectory(name: String) throws -> URL {
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("hstracker-\(name)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true, attributes: nil)
        addTeardownBlock {
            try? FileManager.default.removeItem(at: url)
        }
        return url
    }

    // MARK: - HoverCalibrationLogger Tests

    func testHoverCalibrationEnterLeaveAndNormalizedCoords() throws {
        let baseURL = try makeTempDirectory(name: "hover-cal")
        let calLogger = HoverCalibrationLogger(baseURL: baseURL, requireExternalVolume: false, enabled: true)

        let windowFrame = NSRect(x: 100, y: 200, width: 1600, height: 1000)
        let screenFrame = NSRect(x: 0, y: 0, width: 2560, height: 1440)
        // Fixed UTC timestamp: 2026-12-01T00:30:00Z -> must land in 2026-12.jsonl
        let utcDate = Date(timeIntervalSince1970: 1_796_085_000)

        // Initial empty hover before any enter must be ignored.
        calLogger.record(HoverCalibrationLogger.Sample(
            timestamp: utcDate,
            gameId: "game-1",
            build: 258741,
            isFullscreen: false,
            isGameInForeground: true,
            isMulliganDone: true,
            windowFrame: windowFrame,
            screenFrame: screenFrame,
            backingScaleFactor: 2.0,
            cursorScreen: NSPoint(x: 100, y: 1200),
            cardId: "",
            side: 0,
            isHand: false,
            zonePosition: 0,
            zoneSize: 0,
            playerBoardCount: 2,
            opponentBoardCount: 3
        ))

        // Enter at top-left of window -> normX == 0, normY == 0.
        calLogger.record(HoverCalibrationLogger.Sample(
            timestamp: utcDate,
            gameId: "game-1",
            build: 258741,
            isFullscreen: false,
            isGameInForeground: true,
            isMulliganDone: true,
            windowFrame: windowFrame,
            windowFrameAgeMs: 1234,
            screenFrame: screenFrame,
            backingScaleFactor: 2.0,
            cursorScreen: NSPoint(x: windowFrame.minX, y: windowFrame.maxY),
            cardId: "BE_EVENT_104",
            side: PlayerSide.friendly.rawValue,
            isHand: true,
            zonePosition: 2,
            zoneSize: 5,
            playerBoardCount: 2,
            opponentBoardCount: 3
        ))

        // Leave at bottom-right of window -> normX == 1, normY == 1, carries prev* fields.
        calLogger.record(HoverCalibrationLogger.Sample(
            timestamp: utcDate.addingTimeInterval(1),
            gameId: "game-1",
            build: 258741,
            isFullscreen: false,
            isGameInForeground: true,
            isMulliganDone: true,
            windowFrame: windowFrame,
            screenFrame: screenFrame,
            backingScaleFactor: 2.0,
            cursorScreen: NSPoint(x: windowFrame.maxX, y: windowFrame.minY),
            cardId: "",
            side: 0,
            isHand: false,
            zonePosition: 0,
            zoneSize: 0,
            playerBoardCount: 2,
            opponentBoardCount: 3
        ))

        // Second consecutive empty hover must NOT emit a duplicate leave.
        calLogger.record(HoverCalibrationLogger.Sample(
            timestamp: utcDate.addingTimeInterval(2),
            gameId: "game-1",
            build: 258741,
            isFullscreen: false,
            isGameInForeground: true,
            isMulliganDone: true,
            windowFrame: windowFrame,
            screenFrame: screenFrame,
            backingScaleFactor: 2.0,
            cursorScreen: NSPoint(x: windowFrame.midX, y: windowFrame.midY),
            cardId: "",
            side: 0,
            isHand: false,
            zonePosition: 0,
            zoneSize: 0,
            playerBoardCount: 2,
            opponentBoardCount: 3
        ))
        calLogger.flush()

        let jsonlURL = baseURL
            .appendingPathComponent("hover-calibration", isDirectory: true)
            .appendingPathComponent("2026-12.jsonl")
        XCTAssertTrue(FileManager.default.fileExists(atPath: jsonlURL.path))

        let content = try String(contentsOf: jsonlURL, encoding: .utf8)
        let lines = content.split(separator: "\n", omittingEmptySubsequences: true)
        XCTAssertEqual(lines.count, 2, "Expected exactly 1 enter + 1 leave line")

        let enterObj = try XCTUnwrap(
            JSONSerialization.jsonObject(with: Data(lines[0].utf8)) as? [String: Any]
        )
        XCTAssertEqual(enterObj["schemaVersion"] as? Int, 1)
        XCTAssertEqual(enterObj["event"] as? String, "enter")
        XCTAssertEqual(enterObj["gameId"] as? String, "game-1")
        XCTAssertEqual(enterObj["build"] as? Int, 258741)
        XCTAssertEqual(enterObj["isFullscreen"] as? Bool, false)
        XCTAssertEqual(enterObj["isGameInForeground"] as? Bool, true)
        XCTAssertEqual(enterObj["isMulliganDone"] as? Bool, true)
        XCTAssertEqual(enterObj["windowFrameSource"] as? String, "ax_cached")
        XCTAssertEqual(enterObj["windowFrameAgeMs"] as? Int, 1234)
        XCTAssertEqual(enterObj["backingScaleFactor"] as? Double, 2.0)
        XCTAssertEqual(enterObj["normX"] as? Double ?? -1, 0.0, accuracy: 1e-6)
        XCTAssertEqual(enterObj["normY"] as? Double ?? -1, 0.0, accuracy: 1e-6)
        XCTAssertEqual(enterObj["cardId"] as? String, "BE_EVENT_104")
        XCTAssertEqual(enterObj["side"] as? Int, PlayerSide.friendly.rawValue)
        XCTAssertEqual(enterObj["isHand"] as? Bool, true)
        XCTAssertEqual(enterObj["zonePosition"] as? Int, 2)
        XCTAssertEqual(enterObj["zoneSize"] as? Int, 5)
        XCTAssertEqual(enterObj["playerBoardCount"] as? Int, 2)
        XCTAssertEqual(enterObj["opponentBoardCount"] as? Int, 3)
        XCTAssertNil(enterObj["prevCardId"])

        let leaveObj = try XCTUnwrap(
            JSONSerialization.jsonObject(with: Data(lines[1].utf8)) as? [String: Any]
        )
        XCTAssertEqual(leaveObj["event"] as? String, "leave")
        XCTAssertNil(leaveObj["windowFrameAgeMs"], "nil frame age is omitted from the JSONL line")
        XCTAssertEqual(leaveObj["normX"] as? Double ?? -1, 1.0, accuracy: 1e-6)
        XCTAssertEqual(leaveObj["normY"] as? Double ?? -1, 1.0, accuracy: 1e-6)
        XCTAssertEqual(leaveObj["cardId"] as? String, "")
        XCTAssertEqual(leaveObj["prevCardId"] as? String, "BE_EVENT_104")
        XCTAssertEqual(leaveObj["prevSide"] as? Int, PlayerSide.friendly.rawValue)
        XCTAssertEqual(leaveObj["prevIsHand"] as? Bool, true)
        XCTAssertEqual(leaveObj["prevZonePosition"] as? Int, 2)
        XCTAssertEqual(leaveObj["prevZoneSize"] as? Int, 5)
    }

    func testHoverCalibrationSkipsSilentlyWhenBaseDirMissingOrNotExternalVolume() throws {
        let parentDir = try makeTempDirectory(name: "hover-missing")
        let missingBase = parentDir.appendingPathComponent("does-not-exist", isDirectory: true)
        let sample = HoverCalibrationLogger.Sample(
            gameId: "game-2",
            build: 258741,
            isFullscreen: false,
            isGameInForeground: true,
            isMulliganDone: false,
            windowFrame: NSRect(x: 0, y: 0, width: 1280, height: 720),
            screenFrame: NSRect(x: 0, y: 0, width: 1280, height: 720),
            backingScaleFactor: 2.0,
            cursorScreen: NSPoint(x: 640, y: 360),
            cardId: "BE_557",
            side: PlayerSide.friendly.rawValue,
            isHand: false,
            zonePosition: 1,
            zoneSize: 1,
            playerBoardCount: 1,
            opponentBoardCount: 0
        )

        let missingLogger = HoverCalibrationLogger(baseURL: missingBase, requireExternalVolume: false, enabled: true)
        missingLogger.record(sample)
        missingLogger.flush()
        XCTAssertFalse(FileManager.default.fileExists(atPath: missingBase.path),
                       "Missing base directory must never be created")

        // Existing directory on root volume must fail requireExternalVolume check.
        let fakeVolume = try makeTempDirectory(name: "fake-volume")
        let fakeCorpus = fakeVolume.appendingPathComponent("hstracker-corpus", isDirectory: true)
        try FileManager.default.createDirectory(at: fakeCorpus, withIntermediateDirectories: true, attributes: nil)
        let gatedLogger = HoverCalibrationLogger(
            baseURL: fakeCorpus,
            volumeURL: fakeVolume,
            requireExternalVolume: true,
            enabled: true
        )
        gatedLogger.record(sample)
        gatedLogger.flush()
        let calDir = fakeCorpus.appendingPathComponent("hover-calibration", isDirectory: true)
        XCTAssertFalse(FileManager.default.fileExists(atPath: calDir.path),
                       "Non-mounted directory must not pass independent volume check")
    }

    // MARK: - HearthstoneLogArchiver Tests

    func testLogArchiverCopiesCoreLogsCleansTmpSkipsIdenticalAndUpdatesGrowth() throws {
        let fm = FileManager.default
        let srcRoot = try makeTempDirectory(name: "archiver-src")
        let dstRoot = try makeTempDirectory(name: "archiver-dst")
        let sessionName = "Hearthstone_2026_12_05_18_00_00"
        let sessionSrc = srcRoot.appendingPathComponent(sessionName, isDirectory: true)
        try fm.createDirectory(at: sessionSrc, withIntermediateDirectories: true, attributes: nil)

        // Seed all 4 core logs plus 1 unrelated log that must be ignored.
        try "power-v1\n".write(to: sessionSrc.appendingPathComponent("Power.log"), atomically: true, encoding: .utf8)
        try "decks-v1\n".write(to: sessionSrc.appendingPathComponent("Decks.log"), atomically: true, encoding: .utf8)
        try "loading-v1\n".write(to: sessionSrc.appendingPathComponent("LoadingScreen.log"), atomically: true, encoding: .utf8)
        try "gamenet-v1\n".write(to: sessionSrc.appendingPathComponent("GameNetLogger.log"), atomically: true, encoding: .utf8)
        try "arena-ignored\n".write(to: sessionSrc.appendingPathComponent("Arena.log"), atomically: true, encoding: .utf8)

        // Pre-seed leftover *.tmp files in destination session dir.
        let sessionDst = dstRoot.appendingPathComponent(sessionName, isDirectory: true)
        try fm.createDirectory(at: sessionDst, withIntermediateDirectories: true, attributes: nil)
        let staleTmp = sessionDst.appendingPathComponent(".Power.log.stale.tmp")
        try "stale".write(to: staleTmp, atomically: true, encoding: .utf8)

        let archiver = HearthstoneLogArchiver(destinationRoot: dstRoot, requireExternalVolume: false, enabled: true)
        archiver.archiveSessionSync(logPath: sessionSrc.path)

        XCTAssertFalse(fm.fileExists(atPath: staleTmp.path), "Leftover *.tmp files should be cleaned up")
        for name in HearthstoneLogArchiver.coreLogFileNames {
            XCTAssertTrue(fm.fileExists(atPath: sessionDst.appendingPathComponent(name).path), "Missing \(name)")
        }
        XCTAssertFalse(fm.fileExists(atPath: sessionDst.appendingPathComponent("Arena.log").path),
                       "Non-core logs must not be archived")
        XCTAssertEqual(try String(contentsOf: sessionDst.appendingPathComponent("Power.log"), encoding: .utf8), "power-v1\n")

        // Second pass with identical size + mtime must skip (inode unchanged).
        let dstPower = sessionDst.appendingPathComponent("Power.log")
        let inodeBefore = (try fm.attributesOfItem(atPath: dstPower.path)[.systemFileNumber] as? NSNumber)?.uint64Value
        archiver.archiveSessionSync(logPath: sessionSrc.path)
        let inodeAfter = (try fm.attributesOfItem(atPath: dstPower.path)[.systemFileNumber] as? NSNumber)?.uint64Value
        XCTAssertEqual(inodeBefore, inodeAfter, "Identical size + mtime should skip without rewriting")

        // Append to source Power.log -> main archived file updates.
        try "power-v1\npower-v2-appended\n".write(
            to: sessionSrc.appendingPathComponent("Power.log"),
            atomically: true,
            encoding: .utf8
        )
        archiver.archiveSessionSync(logPath: sessionSrc.path)
        XCTAssertEqual(
            try String(contentsOf: dstPower, encoding: .utf8),
            "power-v1\npower-v2-appended\n"
        )

        // After the replaceItemAt update, the source mtime must have been carried over:
        // archiving again without a source change skips (same inode, no rewrite).
        let srcPowerMtime = try fm.attributesOfItem(atPath: sessionSrc.appendingPathComponent("Power.log").path)[.modificationDate] as? Date
        let dstPowerMtime = try fm.attributesOfItem(atPath: dstPower.path)[.modificationDate] as? Date
        XCTAssertEqual(srcPowerMtime, dstPowerMtime, "replaceItemAt must keep the source mtime on the archive")
        let inodeAfterReplace = (try fm.attributesOfItem(atPath: dstPower.path)[.systemFileNumber] as? NSNumber)?.uint64Value
        archiver.archiveSessionSync(logPath: sessionSrc.path)
        let inodeAfterSecondPass = (try fm.attributesOfItem(atPath: dstPower.path)[.systemFileNumber] as? NSNumber)?.uint64Value
        XCTAssertEqual(inodeAfterReplace, inodeAfterSecondPass,
                       "A second pass after replaceItemAt must skip without rewriting")
    }

    func testLogArchiverProtectsMainArchiveOnTruncateAndReusesPostTruncateFile() throws {
        let fm = FileManager.default
        let srcRoot = try makeTempDirectory(name: "archiver-trunc-src")
        let dstRoot = try makeTempDirectory(name: "archiver-trunc-dst")
        let sessionName = "Hearthstone_2026_12_05_18_10_00"
        let sessionSrc = srcRoot.appendingPathComponent(sessionName, isDirectory: true)
        try fm.createDirectory(at: sessionSrc, withIntermediateDirectories: true, attributes: nil)

        let srcPower = sessionSrc.appendingPathComponent("Power.log")
        let largeContent = String(repeating: "D 18:10:00.0000000 GameState.DebugPrintPower() - line\n", count: 40)
        try largeContent.write(to: srcPower, atomically: true, encoding: .utf8)

        let archiver = HearthstoneLogArchiver(destinationRoot: dstRoot, requireExternalVolume: false, enabled: true)
        archiver.archiveSessionSync(logPath: sessionSrc.path)

        let sessionDst = dstRoot.appendingPathComponent(sessionName, isDirectory: true)
        let dstPower = sessionDst.appendingPathComponent("Power.log")
        let postTruncate = sessionDst.appendingPathComponent("Power.post-truncate.log")
        XCTAssertEqual(try String(contentsOf: dstPower, encoding: .utf8), largeContent)
        XCTAssertFalse(fm.fileExists(atPath: postTruncate.path))

        // Truncate source to smaller non-empty content -> main preserved, fixed .post-truncate.log written.
        let postV1 = "post-truncate-v1\n"
        try postV1.write(to: srcPower, atomically: true, encoding: .utf8)
        archiver.archiveSessionSync(logPath: sessionSrc.path)

        XCTAssertEqual(try String(contentsOf: dstPower, encoding: .utf8), largeContent,
                       "Main archived log must never be overwritten by a smaller file")
        XCTAssertEqual(try String(contentsOf: postTruncate, encoding: .utf8), postV1)

        // Append more after truncate (still smaller than main) -> updates the same .post-truncate.log.
        let postV2 = "post-truncate-v1\npost-truncate-v2-more\n"
        try postV2.write(to: srcPower, atomically: true, encoding: .utf8)
        archiver.archiveSessionSync(logPath: sessionSrc.path)

        XCTAssertEqual(try String(contentsOf: dstPower, encoding: .utf8), largeContent)
        XCTAssertEqual(try String(contentsOf: postTruncate, encoding: .utf8), postV2)
        let archivedFiles = try fm.contentsOfDirectory(atPath: sessionDst.path).sorted()
        XCTAssertEqual(archivedFiles, ["Power.log", "Power.post-truncate.log"],
                       "Must reuse single fixed Power.post-truncate.log rather than spawning timestamped files")

        // Keep appending after the truncate until the source outgrows the main archive:
        // the main archive keeps the pre-truncate log, the post-truncate file follows.
        let postV3 = postV2 + String(repeating: "D 18:12:00.0000000 GameState.DebugPrintPower() - regrown line\n", count: 60)
        XCTAssertGreaterThan(postV3.utf8.count, largeContent.utf8.count)
        try postV3.write(to: srcPower, atomically: true, encoding: .utf8)
        archiver.archiveSessionSync(logPath: sessionSrc.path)
        XCTAssertEqual(try String(contentsOf: dstPower, encoding: .utf8), largeContent,
                       "A source regrown past the main archive must not overwrite the pre-truncate log")
        XCTAssertEqual(try String(contentsOf: postTruncate, encoding: .utf8), postV3)
        XCTAssertEqual(try fm.contentsOfDirectory(atPath: sessionDst.path).sorted(),
                       ["Power.log", "Power.post-truncate.log"])

        // Truncate to 0 bytes -> neither main nor existing .post-truncate.log is wiped.
        try "".write(to: srcPower, atomically: true, encoding: .utf8)
        archiver.archiveSessionSync(logPath: sessionSrc.path)
        XCTAssertEqual(try String(contentsOf: dstPower, encoding: .utf8), largeContent)
        XCTAssertEqual(try String(contentsOf: postTruncate, encoding: .utf8), postV3)
    }

    func testLogReaderPreDeleteAndPreTruncateSyncArchiveHooks() throws {
        let fm = FileManager.default
        let srcRoot = try makeTempDirectory(name: "reader-hook-src")
        let dstRoot = try makeTempDirectory(name: "reader-hook-dst")
        let archiver = HearthstoneLogArchiver(destinationRoot: dstRoot, requireExternalVolume: false, enabled: true)

        // 1) Pre-delete hook in LogReader.init(removeLogfile: true)
        let deleteSessionName = "Hearthstone_2026_12_05_18_20_00"
        let deleteSessionSrc = srcRoot.appendingPathComponent(deleteSessionName, isDirectory: true)
        try fm.createDirectory(at: deleteSessionSrc, withIntermediateDirectories: true, attributes: nil)
        let loadingContent = "D 18:20:00.0000000 LoadingScreen.OnSceneLoaded() - GAMEPLAY\n"
        let loadingSrc = deleteSessionSrc.appendingPathComponent("LoadingScreen.log")
        try loadingContent.write(to: loadingSrc, atomically: true, encoding: .utf8)

        _ = LogReader(
            info: LogReaderInfo(name: .loadingScreen),
            logPath: deleteSessionSrc.path,
            removeLogfile: true,
            archiver: archiver
        )

        XCTAssertFalse(fm.fileExists(atPath: loadingSrc.path),
                       "LogReader.init should remove the source log file when removeLogfile is true")
        let archivedLoading = dstRoot
            .appendingPathComponent(deleteSessionName, isDirectory: true)
            .appendingPathComponent("LoadingScreen.log")
        XCTAssertEqual(try String(contentsOf: archivedLoading, encoding: .utf8), loadingContent,
                       "Archive must capture full content synchronously before LogReader.init deletes it")

        // 2) Pre-truncate hook at end of LogReader.readFile() when eraseFile == true
        let truncateSessionName = "Hearthstone_2026_12_05_18_21_00"
        let truncateSessionSrc = srcRoot.appendingPathComponent(truncateSessionName, isDirectory: true)
        try fm.createDirectory(at: truncateSessionSrc, withIntermediateDirectories: true, attributes: nil)
        let powerContent = "D 18:21:00.0000000 GameState.DebugPrintPower() - CREATE_GAME\n"
        let powerSrc = truncateSessionSrc.appendingPathComponent("Power.log")
        try powerContent.write(to: powerSrc, atomically: true, encoding: .utf8)

        let reader = LogReader(
            info: LogReaderInfo(name: .power),
            logPath: truncateSessionSrc.path,
            removeLogfile: false,
            archiver: archiver
        )
        reader.stop(eraseLogFile: true)
        reader.readFile()

        let remainingPower = try String(contentsOf: powerSrc, encoding: .utf8)
        XCTAssertEqual(remainingPower, "", "LogReader.readFile should truncate source file to 0 bytes")
        let archivedPower = dstRoot
            .appendingPathComponent(truncateSessionName, isDirectory: true)
            .appendingPathComponent("Power.log")
        XCTAssertEqual(try String(contentsOf: archivedPower, encoding: .utf8), powerContent,
                       "Archive must capture full content synchronously before LogReader.readFile truncates it")
    }

    func testLogArchiverBackfillAndMissingDestinationSafety() throws {
        let fm = FileManager.default
        let logsRoot = try makeTempDirectory(name: "backfill-logs")
        let dstRoot = try makeTempDirectory(name: "backfill-dst")

        let sessionA = logsRoot.appendingPathComponent("Hearthstone_2026_12_05_10_00_00", isDirectory: true)
        let sessionB = logsRoot.appendingPathComponent("Hearthstone_2026_12_05_11_00_00", isDirectory: true)
        let ignoredDir = logsRoot.appendingPathComponent("OtherFolder", isDirectory: true)
        try fm.createDirectory(at: sessionA, withIntermediateDirectories: true, attributes: nil)
        try fm.createDirectory(at: sessionB, withIntermediateDirectories: true, attributes: nil)
        try fm.createDirectory(at: ignoredDir, withIntermediateDirectories: true, attributes: nil)

        try "decks-a\n".write(to: sessionA.appendingPathComponent("Decks.log"), atomically: true, encoding: .utf8)
        try "gamenet-b\n".write(to: sessionB.appendingPathComponent("GameNetLogger.log"), atomically: true, encoding: .utf8)
        try "other\n".write(to: ignoredDir.appendingPathComponent("Power.log"), atomically: true, encoding: .utf8)

        let archiver = HearthstoneLogArchiver(destinationRoot: dstRoot, requireExternalVolume: false, enabled: true)
        archiver.archiveExistingSessionsAsync(logsDir: logsRoot.path)
        archiver.flush()

        XCTAssertEqual(
            try String(contentsOf: dstRoot.appendingPathComponent("Hearthstone_2026_12_05_10_00_00/Decks.log"), encoding: .utf8),
            "decks-a\n"
        )
        XCTAssertEqual(
            try String(contentsOf: dstRoot.appendingPathComponent("Hearthstone_2026_12_05_11_00_00/GameNetLogger.log"), encoding: .utf8),
            "gamenet-b\n"
        )
        XCTAssertFalse(fm.fileExists(atPath: dstRoot.appendingPathComponent("OtherFolder").path))

        // Missing destination root must never be created.
        let missingDst = dstRoot.appendingPathComponent("missing-raw", isDirectory: true)
        let missingArchiver = HearthstoneLogArchiver(destinationRoot: missingDst, requireExternalVolume: false, enabled: true)
        missingArchiver.archiveSessionSync(logPath: sessionA.path)
        XCTAssertFalse(fm.fileExists(atPath: missingDst.path))
    }
}
