//
//  GameInfoHandler.swift
//  HSTracker
//
//  Created by Francisco Moraes on 9/5/24.
//  Copyright © 2024 Benjamin Michotte. All rights reserved.
//

import Foundation

class GameInfoHandler: LogEventParser {
    let PlayerRegex = Regex("PlayerID=(\\d+), PlayerName=(.+)")
    let BuildNumberRegex = Regex("BuildNumber=(\\d+)")
    // Fork (W2b): the game type and format, a fallback for when HearthMirror has none.
    let GameTypeRegex = Regex("GameType=(\\w+)")
    let FormatTypeRegex = Regex("FormatType=(\\w+)")
    static let createGamePrefix = "GameState.DebugPrintPower() - CREATE_GAME"

    private let game: Game

    init(with game: Game) {
        self.game = game
    }

    func handle(logLine: LogLine) {
        // Fork (W2b): GameState's CREATE_GAME comes before this game's DebugPrintGame lines, on
        // this same thread - unlike Game.reset(), which the loading screen and queue events call
        // from theirs. PowerTaskList's CREATE_GAME is too late: it follows `GameType=`.
        if logLine.content.hasPrefix(GameInfoHandler.createGamePrefix) {
            game.clearLogGameInfo()
            return
        }
        if !game.parsedBuildNumber {
            if let match = BuildNumberRegex.matches(logLine.line).first, let build = Int(match.value) {
                game.set(buildNumber: build)
                game.parsedBuildNumber = true
                return
            }
        }
        if let match = GameTypeRegex.matches(logLine.line).first {
            if let gameType = GameType(rawString: match.value) {
                game.set(logGameType: gameType)
            }
            return
        }
        if let match = FormatTypeRegex.matches(logLine.line).first {
            if let formatType = FormatType(rawString: match.value) {
                game.set(logFormatType: formatType)
            }
            return
        }

        let matches = PlayerRegex.matches(logLine.line)
        if matches.count == 2 {
            let playerId = Int(matches[0].value)
            let playerName = matches[1].value
            if playerName != "UNKNOWN HUMAN PLAYER" {
                game.playerIdsByPlayerName[playerName] = playerId
            }
        }
    }
}
