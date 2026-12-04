//
//  LogFallbackTests.swift
//  HSTracker
//
//  Package 4: what Power.log alone tells about a game when HearthMirror has nothing (W2b, W2c).
//  Package 5: where the log session directory comes from when HearthMirror gives none (W2a).
//

import XCTest

@testable import HSTracker

class LogFallbackTests: HSTrackerTests {

    override func setUp() {
        super.setUp()
        // The parser and the counters reach through `AppDelegate.instance().coreManager`, which
        // the host app only wires up once it has finished launching.
        let launched = Date().addingTimeInterval(30)
        while AppDelegate.instance().coreManager == nil && Date() < launched {
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.05))
        }
        XCTAssertNotNil(AppDelegate.instance().coreManager, "the test host app never finished launching")
    }

    private func makeGame() -> Game {
        let game = Game(hearthstoneRunState: HearthstoneRunState(isRunning: false, isActive: false))
        game.isInMenu = false
        return game
    }

    private func line(_ content: String) -> LogLine {
        return LogLine(namespace: .power, line: "D 12:13:00.7795930 \(content)")
    }

    private func feedDebugPrintGame(_ handler: GameInfoHandler, gameType: String = "GT_RANKED",
                                    formatType: String = "FT_WILD") {
        handler.handle(logLine: line("GameState.DebugPrintPower() - CREATE_GAME"))
        handler.handle(logLine: line("GameState.DebugPrintGame() - BuildNumber=251952"))
        handler.handle(logLine: line("GameState.DebugPrintGame() - GameType=\(gameType)"))
        handler.handle(logLine: line("GameState.DebugPrintGame() - FormatType=\(formatType)"))
        handler.handle(logLine: line("GameState.DebugPrintGame() - ScenarioID=2"))
        handler.handle(logLine: line("GameState.DebugPrintGame() - PlayerID=1, PlayerName=UNKNOWN HUMAN PLAYER"))
        handler.handle(logLine: line("GameState.DebugPrintGame() - PlayerID=2, PlayerName=F1zz#51167"))
    }

    // MARK: - W2b

    func testRawStringMapsToEnums() {
        XCTAssertEqual(GameType(rawString: "GT_RANKED"), .gt_ranked)
        XCTAssertEqual(GameType(rawString: "GT_BATTLEGROUNDS_DUO"), .gt_battlegrounds_duo)
        XCTAssertNil(GameType(rawString: "GT_NOT_A_TYPE"))
        XCTAssertEqual(FormatType(rawString: "FT_WILD"), .ft_wild)
        XCTAssertEqual(FormatType(rawString: "FT_STANDARD"), .ft_standard)
        XCTAssertNil(FormatType(rawString: "FT_NOT_A_FORMAT"))
    }

    func testDebugPrintGameGivesGameTypeAndFormat() {
        let game = makeGame()
        let handler = GameInfoHandler(with: game)
        feedDebugPrintGame(handler)

        XCTAssertEqual(game.currentGameType, .gt_ranked)
        XCTAssertEqual(game.currentFormatType, .ft_wild)
        XCTAssertEqual(game.currentFormat, .wild)
        XCTAssertTrue(game.isTraditionalHearthstoneMatch)
        // The other DebugPrintGame lines still do what they did.
        XCTAssertTrue(game.parsedBuildNumber)
        XCTAssertEqual(game.playerIdsByPlayerName["F1zz#51167"], 2)
    }

    func testHearthMirrorValueWins() {
        let game = makeGame()
        let handler = GameInfoHandler(with: game)
        feedDebugPrintGame(handler)
        game._currentGameType = .gt_casual
        game._currentFormatType = .ft_standard

        XCTAssertEqual(game.currentGameType, .gt_casual)
        XCTAssertEqual(game.currentFormatType, .ft_standard)
        XCTAssertEqual(game.currentFormat, .standard)
    }

    func testGameStateCreateGameClearsLogValues() {
        let game = makeGame()
        let handler = GameInfoHandler(with: game)
        feedDebugPrintGame(handler)
        handler.handle(logLine: line("GameState.DebugPrintPower() - CREATE_GAME"))

        XCTAssertEqual(game.currentGameType, .gt_unknown)
        XCTAssertEqual(game.currentFormatType, .ft_unknown)
        XCTAssertFalse(game.isTraditionalHearthstoneMatch)
    }

    func testResetLeavesLogValues() {
        let game = makeGame()
        feedDebugPrintGame(GameInfoHandler(with: game))
        // The loading screen's Gameplay.Start can land after this game's DebugPrintGame.
        game.reset(updateUI: false)
        game.isInMenu = false

        XCTAssertEqual(game.currentGameType, .gt_ranked)
        XCTAssertEqual(game.currentFormatType, .ft_wild)
    }

    func testNoFallbackInMenu() {
        let game = makeGame()
        feedDebugPrintGame(GameInfoHandler(with: game))
        game.isInMenu = true

        XCTAssertEqual(game.currentGameType, .gt_unknown)
        XCTAssertEqual(game.currentFormatType, .ft_unknown)
    }

    func testNoFallbackForBattlegroundsOrMercenaries() {
        for gameType in ["GT_BATTLEGROUNDS", "GT_BATTLEGROUNDS_DUO", "GT_MERCENARIES_PVP"] {
            let game = makeGame()
            feedDebugPrintGame(GameInfoHandler(with: game), gameType: gameType, formatType: "FT_WILD")
            XCTAssertEqual(game.currentGameType, .gt_unknown, gameType)
            XCTAssertFalse(game.isBattlegroundsMatch(), gameType)
            XCTAssertFalse(game.isMercenariesMatch(), gameType)
        }
    }

    // MARK: - W2c

    /// Every fixture with DebugPrintGame, and the real local player id of each game in it.
    private static let fixtures: [(name: String, playerIds: [Int])] = [
        ("2026-10-01-g2-bounce-overflow", [1]), ("2026-10-01-g3-lost", [1]),
        ("2026-10-01-g4-second", [2]), ("2026-10-01-g5-first", [1]),
        ("2026-10-05-g1-first", [1]), ("2026-10-05-g2-dance-lost", [2]),
        ("2026-10-05-g4-dance-won", [2]), ("2026-10-05-g6-first", [1]),
        ("2026-10-05-g7-rewind", [2]), ("2026-10-13-g12-chain", [1]),
        ("2026-10-14-g7-mage-won", [1]), ("2026-10-15-g2-mage-lost", [2]),
        ("2026-09-14-standard", [1]), ("2026-09-19-bug-t10", [2]),
        // Game 2: both sides show a BattleTag.
        ("2026-09-20-bug-t11", [2, 2])
    ]

    private struct GameResult {
        var playerId = -1
        var opponentId = -1
        /// Player ids as they stood when the first creation-tag actions ran.
        var idsAtSetup: (Int, Int)?
        var zones = ""
    }

    /// A CREATED_BY_ id is base64 JSON whose key order changes from run to run.
    private static func stableCardId(_ cardId: String) -> String {
        let prefix = "CREATED_BY_"
        guard cardId.hasPrefix(prefix),
              let data = Data(base64Encoded: String(cardId.dropFirst(prefix.count))),
              let object = try? JSONSerialization.jsonObject(with: data),
              let sorted = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys]),
              let json = String(data: sorted, encoding: .utf8) else {
            return cardId
        }
        return prefix + json
    }

    private static func zones(_ game: Game) -> String {
        func describe(_ player: Player) -> String {
            return player.playerEntities.sorted { $0.id < $1.id }
                .map { "\($0.id):\(stableCardId($0.cardId)):\($0[.zone])" }.joined(separator: ",")
        }
        return "player[\(describe(game.player))] opponent[\(describe(game.opponent))]"
    }

    /// Replays a fixture the way LogReaderManager routes it. `presetPlayerId` stands in for
    /// HearthMirror's MatchInfo; nil leaves the ids to Power.log.
    private func replay(_ fixture: String, presetPlayerId: [Int]? = nil) -> [GameResult] {
        guard let url = Bundle(for: LogFallbackTests.self).url(forResource: fixture, withExtension: "log"),
              let content = try? String(contentsOf: url, encoding: .utf8) else {
            XCTFail("fixture \(fixture) is missing from the test bundle")
            return []
        }
        let game = Game(hearthstoneRunState: HearthstoneRunState(isRunning: false, isActive: false))
        let parser = PowerGameStateParser(with: game)
        let gameInfo = GameInfoHandler(with: game)
        var results: [GameResult] = []
        for raw in content.split(separator: "\n", omittingEmptySubsequences: true) {
            let logLine = LogLine(namespace: .power, line: String(raw))
            if logLine.content.hasPrefix("GameState.") {
                if logLine.content.hasPrefix("GameState.DebugPrintGame")
                    || logLine.content.hasPrefix(GameInfoHandler.createGamePrefix) {
                    gameInfo.handle(logLine: logLine)
                }
                continue
            }
            guard logLine.content.hasPrefix("PowerTaskList.DebugPrintPower") else { continue }
            if logLine.content.contains("CREATE_GAME") {
                if !results.isEmpty {
                    results[results.count - 1].zones = Self.zones(game)
                }
                if !results.isEmpty {
                    // Online the loading screen's Gameplay.Start resets the game in between.
                    game.reset(updateUI: false)
                }
                results.append(GameResult())
                // Online the loading screen's Gameplay scene calls gameStart (and reads HearthMirror).
                game.isInMenu = false
                game.gameEnded = false
            }
            if let preset = presetPlayerId, !results.isEmpty, game.player.id != preset[results.count - 1] {
                game.player.id = preset[results.count - 1]
                game.opponent.id = preset[results.count - 1] % 2 + 1
            }
            let wasSetUp = game.setupDone
            parser.handle(logLine: logLine)
            if !results.isEmpty {
                if !wasSetUp && game.setupDone {
                    results[results.count - 1].idsAtSetup = (game.player.id, game.opponent.id)
                }
                if game.determinedPlayers() {
                    results[results.count - 1].playerId = game.player.id
                    results[results.count - 1].opponentId = game.opponent.id
                }
            }
        }
        if !results.isEmpty {
            results[results.count - 1].zones = Self.zones(game)
        }
        return results
    }

    /// The ids Power.log gives match every game, are there before setup's queued actions run,
    /// and the cards end up where they would with HearthMirror's ids from the start.
    func testPlayersFromLogMatchEveryFixture() {
        for fixture in Self.fixtures {
            let results = replay(fixture.name)
            XCTAssertEqual(results.count, fixture.playerIds.count, fixture.name)
            for (i, (result, playerId)) in zip(results, fixture.playerIds).enumerated() {
                let label = "\(fixture.name) game \(i + 1)"
                XCTAssertEqual(result.playerId, playerId, label)
                XCTAssertEqual(result.opponentId, playerId % 2 + 1, label)
                XCTAssertEqual(result.idsAtSetup?.0, playerId, "\(label): ids known before setup's queued actions")
                XCTAssertEqual(result.idsAtSetup?.1, playerId % 2 + 1, label)
            }

            let preset = replay(fixture.name, presetPlayerId: fixture.playerIds)
            XCTAssertEqual(results.count, preset.count, fixture.name)
            for (i, (a, b)) in zip(results, preset).enumerated() where a.zones != b.zones {
                let left = a.zones.components(separatedBy: CharacterSet(charactersIn: ",[]"))
                let right = b.zones.components(separatedBy: CharacterSet(charactersIn: ",[]"))
                XCTFail("\(fixture.name) game \(i + 1): log only \(left.filter { !right.contains($0) }), "
                    + "preset only \(right.filter { !left.contains($0) })")
            }
            XCTAssertFalse(results.first?.zones.isEmpty ?? true, fixture.name)
        }
    }

    func testNoPlayersFromLogWithoutGameType() {
        let game = makeGame()
        let hand = Entity(id: 10)
        hand.cardId = "CS2_029"
        hand[.zone] = Zone.hand.rawValue
        hand[.controller] = 2
        game.entities[hand.id] = hand

        game.determinePlayersFromLog()
        XCTAssertFalse(game.determinedPlayers(), "no game type: could be Battlegrounds")

        game.set(logGameType: .gt_battlegrounds)
        game.determinePlayersFromLog()
        XCTAssertFalse(game.determinedPlayers())

        game.set(logGameType: .gt_ranked)
        game.determinePlayersFromLog()
        XCTAssertEqual(game.player.id, 2)
        XCTAssertEqual(game.opponent.id, 1)
    }

    func testOpponentHandAloneGivesPlayers() {
        let game = makeGame()
        game.set(logGameType: .gt_casual)
        let hidden = Entity(id: 10)
        hidden[.zone] = Zone.hand.rawValue
        hidden[.controller] = 1
        game.entities[hidden.id] = hidden

        game.determinePlayersFromLog()
        XCTAssertEqual(game.player.id, 2)
        XCTAssertEqual(game.opponent.id, 1)
    }

    // MARK: - Log session directory fallback (W2a)

    private func makeLogsDir(_ entries: [String], files: [String] = []) throws -> String {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("LogFallbackTests-\(UUID().uuidString)", isDirectory: true)
        for name in entries {
            try FileManager.default.createDirectory(at: dir.appendingPathComponent(name),
                                                    withIntermediateDirectories: true)
        }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        for name in files {
            FileManager.default.createFile(atPath: dir.appendingPathComponent(name).path, contents: Data())
        }
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir.path
    }

    private let utc = TimeZone(identifier: "UTC")!
    // 2026-11-29 17:09:19 UTC
    private let launch = Date(timeIntervalSince1970: 1_795_972_159)

    func testFallbackDirPicksNewestSessionSinceLaunch() throws {
        let logs = try makeLogsDir(["Hearthstone_2026_11_28_20_00_00",   // an earlier session
                                    "Hearthstone_2026_11_29_17_09_21",
                                    "Hearthstone_2026_11_29_17_12_00",
                                    "Hearthstone_2026_11_29_17_09_17"],  // within the tolerance
                                   files: ["Hearthstone_2026_11_29_18_00_00"])  // not a directory
        let picked = CoreManager.fallbackLogSessionDir(logsDir: logs, launchDate: launch, timeZone: utc)
        XCTAssertEqual(picked, (logs as NSString).appendingPathComponent("Hearthstone_2026_11_29_17_12_00"))
    }

    func testFallbackDirIgnoresSessionsOlderThanLaunch() throws {
        let logs = try makeLogsDir(["Hearthstone_2026_11_28_20_00_00", "Hearthstone_2026_11_29_17_09_00"])
        XCTAssertNil(CoreManager.fallbackLogSessionDir(logsDir: logs, launchDate: launch, timeZone: utc))
    }

    func testFallbackDirIgnoresNamesItCannotParse() throws {
        let logs = try makeLogsDir(["Hearthstone_latest", "Hearthstone_2026_11_29_17_12", "Hearthstone_2026_13_29_17_12_00",
                                    "Hearthstone_2026_11_29_17_12_00_copy", "BattleNet_2026_11_29_17_12_00"])
        XCTAssertNil(CoreManager.fallbackLogSessionDir(logsDir: logs, launchDate: launch, timeZone: utc))
    }

    func testFallbackDirNeedsLaunchDateAndFolder() throws {
        let logs = try makeLogsDir(["Hearthstone_2026_11_29_17_12_00"])
        XCTAssertNil(CoreManager.fallbackLogSessionDir(logsDir: logs, launchDate: nil, timeZone: utc))
        XCTAssertNil(CoreManager.fallbackLogSessionDir(logsDir: logs + "/missing", launchDate: launch, timeZone: utc))
    }

    /// Runs the main run loop for `seconds`, so the resolver's main-queue work gets to run.
    private func spin(_ seconds: TimeInterval) {
        RunLoop.current.run(until: Date().addingTimeInterval(seconds))
    }

    func testResolverFallsBackWhenHearthMirrorNeverAnswersAndDropsTheLateAnswer() {
        let release = DispatchSemaphore(value: 0)
        let resolver = LogSessionDirResolver(readDir: {
            release.wait()   // HearthMirror(pid:blocking:) stuck
            return "/Logs/Hearthstone_from_mirror"
        }, fallbackDir: { "/Logs/Hearthstone_from_fallback" },
           failureLimit: 5, timeout: 0.5, retryInterval: 0.05)

        var results: [(String, Bool)] = []
        let started = Date()
        let resolved = expectation(description: "resolved")
        resolver.resolve { path, fromFallback in
            results.append((path, fromFallback))
            resolved.fulfill()
        }
        wait(for: [resolved], timeout: 5)
        XCTAssertGreaterThanOrEqual(Date().timeIntervalSince(started), 0.5, "fell back before the timeout")
        XCTAssertEqual(results.first?.0, "/Logs/Hearthstone_from_fallback")
        XCTAssertEqual(results.first?.1, true)

        release.signal()   // the stuck call finally returns
        spin(0.5)
        XCTAssertEqual(results.count, 1, "the late HearthMirror answer started the readers a second time")
    }

    func testResolverFallsBackAfterRepeatedEmptyAnswers() {
        var reads = 0
        let lock = NSLock()
        let resolver = LogSessionDirResolver(readDir: {
            lock.lock(); reads += 1; lock.unlock()
            return ""
        }, fallbackDir: { "/Logs/Hearthstone_from_fallback" },
           failureLimit: 3, timeout: 60, retryInterval: 0.05)

        var results: [(String, Bool)] = []
        let resolved = expectation(description: "resolved")
        resolver.resolve { path, fromFallback in
            results.append((path, fromFallback))
            resolved.fulfill()
        }
        wait(for: [resolved], timeout: 5)
        XCTAssertEqual(results.first?.1, true)
        lock.lock(); let readsAtFallback = reads; lock.unlock()
        XCTAssertGreaterThanOrEqual(readsAtFallback, 3)

        spin(0.3)
        lock.lock(); let readsLater = reads; lock.unlock()
        XCTAssertEqual(readsLater, readsAtFallback, "kept asking HearthMirror after the fallback won")
        XCTAssertEqual(results.count, 1)
    }

    func testResolverKeepsWaitingWhileTheFallbackFindsNothing() {
        var fallbackDir: String?
        let resolver = LogSessionDirResolver(readDir: { "" }, fallbackDir: { fallbackDir },
                                             failureLimit: 1, timeout: 60, retryInterval: 0.05)
        var results: [(String, Bool)] = []
        resolver.resolve { path, fromFallback in results.append((path, fromFallback)) }
        spin(0.4)
        XCTAssertTrue(results.isEmpty)

        fallbackDir = "/Logs/Hearthstone_created_late"
        spin(0.4)
        XCTAssertEqual(results.count, 1)
        XCTAssertEqual(results.first?.0, "/Logs/Hearthstone_created_late")
        resolver.cancel()
    }

    func testResolverUsesHearthMirrorWhenItAnswers() {
        var fallbackAsked = false
        let resolver = LogSessionDirResolver(readDir: { "/Logs/Hearthstone_from_mirror" },
                                             fallbackDir: { fallbackAsked = true; return "/Logs/other" },
                                             failureLimit: 5, timeout: 0.2, retryInterval: 0.05)
        var results: [(String, Bool)] = []
        resolver.resolve { path, fromFallback in results.append((path, fromFallback)) }
        spin(0.5)
        XCTAssertEqual(results.count, 1)
        XCTAssertEqual(results.first?.0, "/Logs/Hearthstone_from_mirror")
        XCTAssertEqual(results.first?.1, false)
        XCTAssertFalse(fallbackAsked)
    }

    func testResolverCancelDropsTheAttempt() {
        let resolver = LogSessionDirResolver(readDir: { "" }, fallbackDir: { "/Logs/Hearthstone_from_fallback" },
                                             failureLimit: 1, timeout: 0.1, retryInterval: 0.05)
        var results: [(String, Bool)] = []
        resolver.resolve { path, fromFallback in results.append((path, fromFallback)) }
        resolver.cancel()
        spin(0.4)
        XCTAssertTrue(results.isEmpty)
    }

    func testDecksLogDeckStringTakesTheLastOneForTheDeck() {
        let log = """
        I 23:39:44.2178080 Deck Contents Received:
        I 23:39:44.2178080 ### 自定义 死亡骑士3
        I 23:39:44.2178080 # Deck ID: 9600700190
        I 23:39:44.2178080 AAEBAf7gBgAAAAA=
        I 23:39:44.2178080 ### 20 暗
        I 23:39:44.2178080 # Deck ID: 9598866811
        I 23:39:44.2178080 AAEBAYfhBgAAAAA=
        I 23:39:56.4390650 Finding Game With Deck:
        I 23:39:56.4390650 ### 自定义 死亡骑士3
        I 23:39:56.4390650 # Deck ID: 9600700190
        I 23:39:56.4390650 AAEBAf7gBij6DsMWAAA=
        I 23:40:00.0000000 Finished Editing Deck:
        """
        XCTAssertEqual(CoreManager.decksLogDeckString(deckId: 9600700190, log: log), "AAEBAf7gBij6DsMWAAA=")
        XCTAssertEqual(CoreManager.decksLogDeckString(deckId: 9598866811, log: log), "AAEBAYfhBgAAAAA=")
        XCTAssertNil(CoreManager.decksLogDeckString(deckId: 1, log: log))
    }

#if DEBUG
    func testSimulateMirrorFailureKeyIsDebugOnly() {
        // Compiles only where the switch exists; the Release check is a build of that configuration.
        XCTAssertEqual(MirrorHelper.simulateFailureKey, "fork.debug.simulateMirrorFailure")
    }
#endif
}
