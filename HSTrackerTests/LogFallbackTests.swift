//
//  LogFallbackTests.swift
//  HSTracker
//
//  Package 4: what Power.log alone tells about a game when HearthMirror has nothing (W2b, W2c).
//

import XCTest

@testable import HSTracker

class LogFallbackTests: HSTrackerTests {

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
}
