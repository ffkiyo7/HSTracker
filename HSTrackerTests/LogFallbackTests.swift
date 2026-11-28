//
//  LogFallbackTests.swift
//  HSTracker
//
//  Package 4: what Power.log alone tells about a game when HearthMirror has nothing (W2b, W2c).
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
}
