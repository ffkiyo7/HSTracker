//
//  GoldenOracleExportTests.swift
//  HSTrackerTests
//
//  Replays recorded logs through the test host's own `coreManager.game` and an
//  unstarted `LogReaderManager`, line by line, and writes the deterministic
//  snapshots the Rust rewrite is reconciled against
//  (docs/tasks/stage1-golden-oracle/golden-oracle-exporter.md).
//
//  `testExportGoldenOracle` only runs with HSTRACKER_ORACLE_EXPORT=1 (from
//  xcodebuild: TEST_RUNNER_HSTRACKER_ORACLE_EXPORT=1); the replay engine below
//  is also used by GoldenOracleDriverTests on the bundled fixtures.
//

import XCTest
import CryptoKit
@testable import HSTracker

// MARK: - Lines and time line

struct OracleLine {
    let line: LogLine
    /// 1-based line number in the source file, before filtering.
    let lineNo: Int
    let sourceFile: String
    /// 0 = Power.log, 1 = LoadingScreen.log: the order of LogReaderManager.readers.
    let readerOrder: Int

    var content: String { line.content }
    var isPowerTaskList: Bool { line.namespace == .power && line.content.hasPrefix("PowerTaskList.DebugPrintPower") }
    var isGameStateCreateGame: Bool {
        line.namespace == .power && line.content.hasPrefix("GameState.DebugPrintPower() - CREATE_GAME")
    }
    var isComplete: Bool {
        isPowerTaskList && line.content.contains("TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE")
    }
    var isBlockStart: Bool { isPowerTaskList && line.content.contains("BLOCK_START") }
    var isGameplayStart: Bool { line.namespace == .loadingScreen && line.content.contains("Gameplay.Start") }
}

enum OracleTimeline {
    /// 00:00 UTC of a civil date, by integer arithmetic (days from civil).
    static func utcMidnight(year: Int, month: Int, day: Int) -> Date {
        let y = month <= 2 ? year - 1 : year
        let era = (y >= 0 ? y : y - 399) / 400
        let yoe = y - era * 400
        let mp = (month + 9) % 12
        let doy = (153 * mp + 2) / 5 + day - 1
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        let days = era * 146_097 + doe - 719_468
        return Date(timeIntervalSince1970: TimeInterval(days * 86_400))
    }

    static let power = LogReaderInfo(name: .power,
                                     startsWithFilters: ["PowerTaskList.DebugPrintPower", "GameState.", "PowerProcessor.EndCurrentTaskList"],
                                     containsFilters: ["Begin Spectating", "Start Spectator", "End Spectator"])
    static let loadingScreen = LogReaderInfo(name: .loadingScreen,
                                             startsWithFilters: ["LoadingScreen.OnSceneLoaded", "Gameplay", "LoadingScreen.OnScenePreUnload", "MulliganManager.HandleGameStart"])

    /// Splits a file the way `LogReader` does (lines starting with the
    /// prefix and longer than 20 characters), keeps the original line numbers
    /// and moves each line's base day forward on its own: a step back of more
    /// than 12 hours from the previous line is the next day. A first line
    /// earlier in the day than the session's start is already the next day.
    static func read(data: Data, namespace: LogLineNamespace, info: LogReaderInfo?, prefix: String,
                     baseDay: Date, sessionStartSeconds: Int?, sourceFile: String, readerOrder: Int) -> [OracleLine] {
        var result = [OracleLine]()
        var dayOffset = 0
        var previous: Int?
        var lineNo = 0
        // Split on the bytes: Swift's String treats "\r\n" as one Character.
        for raw in data.split(separator: 0x0A, omittingEmptySubsequences: false) {
            lineNo += 1
            let bytes = raw.last == 0x0D ? raw.dropLast() : raw
            let lineText = String(decoding: bytes, as: UTF8.self)
            guard !lineText.isEmpty, lineText.hasPrefix(prefix), lineText.count > 20 else { continue }
            let probe = LogLine(namespace: namespace, line: lineText, baseDateUTC: baseDay)
            if let info, !info.matches(content: probe.content) { continue }
            let seconds = Int(probe.time.date.timeIntervalSince(baseDay))
            if let previous {
                if seconds < previous - 12 * 3600 { dayOffset += 1 }
            } else if let start = sessionStartSeconds, seconds < start {
                dayOffset += 1
            }
            previous = seconds
            let line = dayOffset == 0 ? probe
                : LogLine(namespace: namespace, line: lineText,
                          baseDateUTC: baseDay.addingTimeInterval(TimeInterval(dayOffset * 86_400)))
            result.append(OracleLine(line: line, lineNo: lineNo, sourceFile: sourceFile, readerOrder: readerOrder))
        }
        return result
    }

    /// A merge of the two files, each kept in its own order; on equal times
    /// Power.log goes first, as in `LogReaderManager.readers`.
    static func merge(_ power: [OracleLine], _ loadingScreen: [OracleLine]) -> [OracleLine] {
        var result = [OracleLine]()
        result.reserveCapacity(power.count + loadingScreen.count)
        var i = 0, j = 0
        while i < power.count || j < loadingScreen.count {
            if j >= loadingScreen.count || (i < power.count && !(loadingScreen[j].line.time < power[i].line.time)) {
                result.append(power[i]); i += 1
            } else {
                result.append(loadingScreen[j]); j += 1
            }
        }
        return result
    }
}

// MARK: - Game structure

struct OracleSegment {
    /// The segment's GameState CREATE_GAME.
    let createIndex: Int
    /// Where the previous segment ends: the reconnect's Gameplay.Start when
    /// the loading screen log has one, otherwise its CREATE_GAME.
    let boundaryIndex: Int
}

struct OracleGameSpec {
    let index: Int
    var segments: [OracleSegment]
    var entryIndex: Int
    var endIndex: Int // exclusive
    var completeIndex: Int?
    var truncated: Bool
    var realLoadingScreen: Bool
    var gameTypeName: String?
    /// `GameState.DebugPrintGame() - PlayerID=n, PlayerName=…` of the first segment.
    var players: [(id: Int, name: String)] = []

    var isPractice: Bool { gameTypeName == "GT_VS_AI" }
}

enum OracleStructure {
    /// GameEntity's TURN and STEP right after a GameState CREATE_GAME.
    static func gameEntityTurnStep(_ lines: [OracleLine], after index: Int) -> (turn: Int, step: Int) {
        var turn = 0, step = 0
        var i = index + 1
        while i < lines.count && i < index + 80 {
            let content = lines[i].content
            if content.contains("Player EntityID=") { break }
            if lines[i].line.namespace == .power && content.hasPrefix("GameState.") {
                if let r = content.range(of: "tag=TURN value=") {
                    turn = Int(content[r.upperBound...].trimmingCharacters(in: .whitespaces)) ?? turn
                } else if let r = content.range(of: "tag=STEP value=") {
                    let name = content[r.upperBound...].trimmingCharacters(in: .whitespaces)
                    step = Step(rawString: name)?.rawValue ?? step
                }
            }
            i += 1
        }
        return (turn, step)
    }

    static func games(_ lines: [OracleLine], hasLoadingScreen: Bool) -> [OracleGameSpec] {
        var games = [OracleGameSpec]()
        var current: OracleGameSpec?
        var lastGameplayStart: Int?
        var lowerBound = 0 // first index after the previous game's end

        func entry(createIndex: Int) -> (Int, Bool) {
            if hasLoadingScreen, let start = lastGameplayStart, start >= lowerBound, start < createIndex {
                return (start, true)
            }
            return (createIndex, false)
        }

        for (i, l) in lines.enumerated() {
            if l.isGameplayStart { lastGameplayStart = i }
            if l.isGameStateCreateGame {
                if var game = current, game.completeIndex == nil {
                    let (turn, step) = gameEntityTurnStep(lines, after: i)
                    if turn > 0 || step > Step.begin_mulligan.rawValue {
                        let boundary = (hasLoadingScreen && lastGameplayStart != nil && lastGameplayStart! > game.segments.last!.createIndex)
                            ? lastGameplayStart! : i
                        game.segments.append(OracleSegment(createIndex: i, boundaryIndex: boundary))
                        current = game
                        continue
                    }
                    // Truncated: the game ends where the next one is entered.
                    let (nextEntry, _) = entry(createIndex: i)
                    game.endIndex = nextEntry
                    game.truncated = true
                    games.append(game)
                    lowerBound = nextEntry
                }
                let (e, real) = entry(createIndex: i)
                current = OracleGameSpec(index: games.count + 1,
                                         segments: [OracleSegment(createIndex: i, boundaryIndex: i)],
                                         entryIndex: e, endIndex: lines.count, completeIndex: nil,
                                         truncated: false, realLoadingScreen: real, gameTypeName: nil)
            }
            if var game = current, game.completeIndex == nil {
                if game.players.count < 2, game.segments.count == 1, l.line.namespace == .power,
                   let r = l.content.range(of: "GameState.DebugPrintGame() - PlayerID=") {
                    let parts = l.content[r.upperBound...].components(separatedBy: ", PlayerName=")
                    if parts.count == 2, let id = Int(parts[0]) {
                        game.players.append((id: id, name: parts[1].trimmingCharacters(in: .whitespaces)))
                        current = game
                    }
                }
                if game.gameTypeName == nil, l.line.namespace == .power,
                   l.content.hasPrefix("GameState.DebugPrintGame() - GameType="),
                   let r = l.content.range(of: "GameType=") {
                    game.gameTypeName = String(l.content[r.upperBound...]).trimmingCharacters(in: .whitespaces)
                    current = game
                }
                if l.isComplete {
                    game.completeIndex = i
                    game.endIndex = i + 1
                    games.append(game)
                    current = nil
                    lowerBound = i + 1
                }
            }
        }
        if let game = current {
            var last = game
            last.endIndex = lines.count
            last.truncated = true
            games.append(last)
        }
        return games
    }
}

// MARK: - Decks

struct OracleDeckFile: Decodable {
    struct Entry: Decodable { let id: String; let count: Int }
    struct Side: Decodable { let owner_card_id: String; let cards: [Entry] }
    let name: String
    let player_class: String
    let cards: [Entry]
    let sideboards: [Side]

    func makeDeck() -> Deck {
        let deck = Deck()
        deck.name = name
        deck.playerClass = CardClass(rawValue: player_class) ?? .neutral
        for card in cards { deck.cards.append(RealmCard(id: card.id, count: card.count)) }
        for side in sideboards {
            let sideboard = RealmSideboard(ownerCardId: side.owner_card_id)
            for card in side.cards { sideboard.cards.append(RealmCard(id: card.id, count: card.count)) }
            deck.sideboards.append(sideboard)
        }
        return deck
    }
}

enum OracleDecks {
    struct Found { let time: LogDate; let deckString: String; let name: String }

    /// The "Finding Game With Deck:" blocks of Decks.log: `### name`,
    /// `# Deck ID: n`, then the deck string.
    static func findingBlocks(_ lines: [OracleLine]) -> [Found] {
        var result = [Found]()
        var i = 0
        while i < lines.count {
            if lines[i].content.hasPrefix("Finding Game With Deck:") {
                var name = ""
                var j = i + 1
                while j < lines.count && j <= i + 4 {
                    let c = lines[j].content
                    if c.hasPrefix("### ") {
                        name = String(c.dropFirst(4))
                    } else if c.hasPrefix("#") {
                        // deck id
                    } else if !c.isEmpty {
                        result.append(Found(time: lines[i].line.time, deckString: c, name: name))
                        break
                    }
                    j += 1
                }
            }
            i += 1
        }
        return result
    }

    static func makePlainDeck(_ deck: Deck) -> OracleValue {
        let cards = deck.cards.map { (id: $0.id, count: $0.count) }.sorted { $0.id < $1.id }
        let sideboards = deck.sideboards.sorted { $0.ownerCardId < $1.ownerCardId }.map { side -> OracleValue in
            .object(["owner_card_id": .string(side.ownerCardId),
                     "cards": .array(side.cards.map { (id: $0.id, count: $0.count) }.sorted { $0.id < $1.id }
                        .map { .object(["card_id": .string($0.id), "count": .int($0.count)]) })])
        }
        return .object(["player_class": .string(deck.playerClass.rawValue),
                        "cards": .array(cards.map { .object(["card_id": .string($0.id), "count": .int($0.count)]) }),
                        "sideboards": .array(sideboards)])
    }
}

// MARK: - Replay engine

final class OracleReplayer {
    struct Sample {
        let time: LogDate
        let lineNo: Int
        let kind: String
        let payload: Data
    }

    struct SelfCheck {
        let rewindIndex: Int
        let compared: Int
        let mismatches: Int
        let firstMismatchLineNo: Int?
    }

    struct Output {
        var records: [(lineNo: Int, value: OracleValue)] = []
        var snapshotCount = 0
        var deduped = 0
        var rewinds: [(segment: Int, playLineNo: Int, rewindLineNo: Int)] = []
        var selfChecks: [SelfCheck] = []
        var playerId = 0
        var opponentId = 0
        var gameType = "GT_UNKNOWN"
        var formatType = "FT_UNKNOWN"
        var buildNumber = 0
        var completed = false
        var queuedActionWarnings = 0
        var blockedSyncStats = 0
        var blockedRealmWrites = 0
        var deckMismatch: String?
        var deckChecked = false
        var warnings: [String] = []
    }

    /// What HearthMirror's MatchInfo would give at game start (the replay has
    /// no mirror): our name and id, the opponent's id, and their name unless
    /// the log hides it. Without it the parser never ties `Entity=<name>` tag
    /// changes to a player entity (no mulligan, no turns, no result).
    struct MatchInfoStandIn {
        let localId: Int
        let localName: String
        let opponentId: Int
        let opponentName: String
    }

    static let unknownHuman = "UNKNOWN HUMAN PLAYER"

    /// The local player: the only named one when the other is hidden, else the
    /// one carrying `preferredLocalName` (the name seen in most games).
    static func matchInfo(_ spec: OracleGameSpec, preferredLocalName: String?) -> MatchInfoStandIn? {
        guard spec.players.count == 2 else { return nil }
        let a = spec.players[0], b = spec.players[1]
        let local: (id: Int, name: String)
        let other: (id: Int, name: String)
        if a.name == unknownHuman && b.name != unknownHuman {
            (local, other) = (b, a)
        } else if b.name == unknownHuman && a.name != unknownHuman {
            (local, other) = (a, b)
        } else if let preferred = preferredLocalName, a.name == preferred || b.name == preferred {
            (local, other) = a.name == preferred ? (a, b) : (b, a)
        } else {
            return nil
        }
        return MatchInfoStandIn(localId: local.id, localName: local.name, opponentId: other.id,
                                opponentName: other.name == unknownHuman ? "" : other.name)
    }

    private var standIn: MatchInfoStandIn?

    /// `Game.updatePlayers(matchInfo:)`, from the stand-in.
    private func applyMatchInfo() {
        guard let standIn else { return }
        game.player.name = standIn.localName
        game.opponent.name = standIn.opponentName
        game.player.id = standIn.localId
        game.opponent.id = standIn.opponentId
    }

    private enum PassEnd {
        case finished
        case rewind(play: LogDate, rewind: LogDate, lineNo: Int, segment: Int)
    }

    let core: CoreManager
    var game: Game { core.game }
    private let logDir: String
    private var reader: LogReaderManager!
    private var pendingRewind: (LogDate, LogDate)?

    init(core: CoreManager, logDir: String) {
        self.core = core
        self.logDir = logDir
    }

    /// Runs the main queue dry: a sentinel, twice, so blocks queued by the
    /// first round run too.
    static func drainMain() {
        for _ in 0 ..< 2 {
            var done = false
            DispatchQueue.main.async { done = true }
            while !done {
                RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.001))
            }
        }
    }

    private func newReader(ranges: [ClosedRange<LogDate>]) {
        let manager = LogReaderManager(logPath: logDir, coreManager: core)
        manager.ignoredTimeRanges = ranges
        reader = manager
        core.logReaderManager = manager
    }

    /// One game, every rewind replayed: the output is the last pass.
    func replay(lines: [OracleLine], spec: OracleGameSpec, deck: Deck?, preferredLocalName: String? = nil) -> Output {
        standIn = Self.matchInfo(spec, preferredLocalName: preferredLocalName)
        OfflineReplay.resetRuntime()
        OfflineReplay.onRewind = { [weak self] play, rewind in
            self?.pendingRewind = (play, rewind)
        }
        defer { OfflineReplay.onRewind = nil }

        let baselineMode: Mode = spec.isPractice ? .adventure : .tournament
        game.inMenu()
        game.currentMode = baselineMode
        game.previousMode = .hub
        Self.drainMain()

        var ranges: [ClosedRange<LogDate>] = []
        newReader(ranges: ranges)
        var output = Output()
        var previousSamples: [Sample]?
        var previousPlayTime: LogDate?
        var pass = 0
        while true {
            var samples = [Sample]()
            var passOutput = Output()
            let end = runPass(lines: lines, spec: spec, deck: deck, injectDeck: pass == 0, ranges: ranges,
                              baselineMode: baselineMode, samples: &samples, output: &passOutput)
            if let previous = previousSamples, let playTime = previousPlayTime {
                let before = previous.filter { $0.time < playTime }
                let now = samples.filter { $0.time < playTime }
                var mismatches = 0
                var first: Int?
                for k in 0 ..< max(before.count, now.count) {
                    let a = k < before.count ? before[k] : nil, b = k < now.count ? now[k] : nil
                    if a?.payload != b?.payload || a?.lineNo != b?.lineNo || a?.kind != b?.kind {
                        mismatches += 1
                        if first == nil { first = a?.lineNo ?? b?.lineNo }
                    }
                }
                output.selfChecks.append(SelfCheck(rewindIndex: output.rewinds.count, compared: max(before.count, now.count),
                                                   mismatches: mismatches, firstMismatchLineNo: first))
            }
            switch end {
            case .finished:
                let rewinds = output.rewinds
                let selfChecks = output.selfChecks
                output = passOutput
                output.rewinds = rewinds
                output.selfChecks = selfChecks
                insertRewindMarkers(&output)
                return output
            case .rewind(let play, let rewind, let lineNo, let segment):
                let playLineNo = lines[spec.entryIndex ..< spec.endIndex].first(where: {
                    $0.isPowerTaskList && $0.line.time == play && $0.content.contains("BLOCK_START BlockType=PLAY")
                })?.lineNo ?? -1
                output.rewinds.append((segment: segment, playLineNo: playLineNo, rewindLineNo: lineNo))
                previousSamples = samples
                previousPlayTime = play
                ranges.append(play ... rewind)
                // CoreManager.resetAndReprocess, minus its thread hops.
                OfflineReplay.clearDeferredChecks()
                game.reset(updateUI: false)
                game.clearPowerLog()
                newReader(ranges: ranges)
                pass += 1
            }
        }
    }

    private func insertRewindMarkers(_ output: inout Output) {
        for rewind in output.rewinds.reversed() {
            let marker: OracleValue = .object(["kind": .string("rewind"), "segment": .int(rewind.segment),
                                               "play_line_no": .int(rewind.playLineNo),
                                               "rewind_line_no": .int(rewind.rewindLineNo)])
            let position = output.records.firstIndex(where: { $0.lineNo > rewind.playLineNo }) ?? output.records.count
            output.records.insert((lineNo: rewind.playLineNo, value: marker), at: position)
        }
    }

    private func bindDeck(_ deck: Deck?) {
        if let deck {
            game.set(activeDeck: deck, autoDetected: false)
        } else {
            game.set(activeDeckId: nil, autoDetected: false)
        }
        Self.drainMain()
    }

    private func runPass(lines: [OracleLine], spec: OracleGameSpec, deck: Deck?, injectDeck: Bool,
                         ranges: [ClosedRange<LogDate>], baselineMode: Mode,
                         samples: inout [Sample], output: inout Output) -> PassEnd {
        var entered = Set<LogDate>()
        var segment = 0
        var setupPending = true
        var outOfBlock = 0
        var lastWritten: Data?
        pendingRewind = nil

        func sample(_ kind: String, _ l: OracleLine, forced: Bool) {
            OfflineReplay.drainDeferredChecks()
            Self.drainMain()
            let queued = reader.powerParserQueuedActionCount
            if queued > 0 { output.queuedActionWarnings += 1 }
            let state = OracleSnapshot.state(game: game, segment: segment, queued: queued)
            let payload = OracleSerializer.encode(state)
            samples.append(Sample(time: l.line.time, lineNo: l.lineNo, kind: kind, payload: payload))
            output.gameType = "\(game.currentGameType)".uppercased()
            output.formatType = "\(game.currentFormatType)".uppercased()
            output.buildNumber = game.buildNumber
            output.playerId = game.player.id
            output.opponentId = game.opponent.id
            if !forced, let lastWritten, lastWritten == payload {
                output.deduped += 1
                return
            }
            lastWritten = payload
            output.snapshotCount += 1
            output.records.append((lineNo: l.lineNo, value: state.merging([
                "kind": .string(kind), "line_no": .int(l.lineNo), "source_file": .string(l.sourceFile)
            ])))
        }

        var i = spec.entryIndex
        while i < spec.endIndex {
            let l = lines[i]
            if segment + 1 < spec.segments.count, spec.segments[segment + 1].boundaryIndex == i {
                sample("segment_end", l, forced: true)
                // A reconnect re-creates every entity: the deck is checked on the first segment.
                if let deck, !output.deckChecked {
                    output.deckMismatch = deckMismatch(deck)
                    output.deckChecked = true
                }
                segment += 1
                setupPending = true
                outOfBlock = 0
            }
            if !spec.realLoadingScreen, i == spec.segments[segment].createIndex {
                // Gameplay.Start's reset, then the deck, before the first CREATE_GAME.
                game.reset()
                Self.drainMain()
                if segment == 0 && injectDeck { bindDeck(deck) }
            }
            let rewound = LogReaderManager.isRewound(l.line, ranges: ranges, entered: &entered)
            if l.isPowerTaskList && !rewound {
                let before = reader.powerGameStateParser.currentBlock == nil
                let isBlockStart = l.isBlockStart
                if isBlockStart && before {
                    if setupPending {
                        if !spec.realLoadingScreen {
                            if segment == 0 {
                                game.previousMode = baselineMode
                                game.currentMode = .gameplay
                                game.gameStart(at: l.line.time)
                            } else {
                                game.handleGameReconnect(timestamp: l.line.time.date)
                            }
                            applyMatchInfo()
                        }
                        sample("setup", l, forced: true)
                        setupPending = false
                        outOfBlock = 0
                    } else if outOfBlock > 0 {
                        sample("out_of_block", l, forced: false)
                        outOfBlock = 0
                    }
                }
                if l.isComplete {
                    if !before { output.warnings.append("STATE=COMPLETE inside a block at line \(l.lineNo)") }
                    sample("game_end_state", l, forced: true)
                }
                reader.processLine(line: l.line)
                if let (play, rewind) = pendingRewind {
                    pendingRewind = nil
                    return .rewind(play: play, rewind: rewind, lineNo: l.lineNo, segment: segment)
                }
                let after = reader.powerGameStateParser.currentBlock == nil
                if !before && after {
                    sample("block_end", l, forced: false)
                    outOfBlock = 0
                } else if before && after && !isBlockStart {
                    outOfBlock += 1
                }
                if l.isComplete {
                    OfflineReplay.drainDeferredChecks()
                    Self.drainMain()
                    output.records.append((lineNo: l.lineNo, value: .object([
                        "kind": .string("game_end_summary"), "line_no": .int(l.lineNo), "segment": .int(segment),
                        "result": .string("\(game.gameResult)".uppercased()), "was_conceded": .bool(game.wasConceded),
                        "turns": .int(game.turnNumber())
                    ])))
                    output.completed = true
                    finish(&output, deck: deck)
                    return .finished
                }
            } else {
                reader.processLine(line: l.line)
                if let (play, rewind) = pendingRewind {
                    pendingRewind = nil
                    return .rewind(play: play, rewind: rewind, lineNo: l.lineNo, segment: segment)
                }
                if l.line.namespace == .loadingScreen {
                    let c = l.content
                    // The loading screen's gameStart / reconnect: MatchInfo arrives here.
                    if (c.hasPrefix("LoadingScreen.OnSceneLoaded") && c.contains("currMode=GAMEPLAY")
                        && !c.contains("prevMode=GAMEPLAY"))
                        || (c.hasPrefix("MulliganManager.HandleGameStart") && c.contains("IsPastBeginPhase()=True")) {
                        applyMatchInfo()
                    }
                }
            }
            if spec.realLoadingScreen && i == spec.entryIndex && injectDeck {
                // The Gameplay.Start the replay starts on has just reset the game.
                bindDeck(deck)
            }
            i += 1
        }
        let last = lines[max(spec.entryIndex, spec.endIndex - 1)]
        sample("eof", last, forced: true)
        finish(&output, deck: deck)
        return .finished
    }

    private func finish(_ output: inout Output, deck: Deck?) {
        output.blockedSyncStats = OfflineReplay.blockedSyncStatsCount
        output.blockedRealmWrites = OfflineReplay.blockedRealmWriteCount
        if let deck, !output.deckChecked {
            output.deckMismatch = deckMismatch(deck)
            output.deckChecked = true
        }
    }

    /// Every card that started in our deck and showed its id has to be in the
    /// bound deck list; a card set aside at setup (a sideboard) in a
    /// sideboard. Returns why not, or nil.
    func deckMismatch(_ deck: Deck) -> String? {
        let listed = Set(deck.cards.map { $0.id })
        let side = Set(deck.sideboards.flatMap { $0.cards.map { $0.id } })
        var missing = Set<String>()
        for entity in game.entities.values {
            guard entity.info.originalZone == .deck, entity.info.originalController == game.player.id,
                  !entity.wasShuffledIntoDeck, entity.hasCardId,
                  !entity.isHero, !entity.isHeroPower, !entity.isEnchantment else { continue }
            // A card some effect put in the deck (a copy, Kil'jaeden's portal) is not from the list.
            if entity.info.created || entity.info.getCreatorId() > 0 { continue }
            // A deck list holds only collectible cards: a token in the deck at setup (titan
            // abilities, King Llane from the opponent's Garona, Aya's coins) says nothing about it.
            let ids = [entity.cardId, entity.info.originalCardId, entity.info.cardIdBeforeReveal].compactMap { $0 }
                .filter { !$0.isEmpty && Cards.by(cardId: $0)?.collectible == true }
            if ids.isEmpty { continue }
            if entity.wasSetAsideAtSetup {
                if !ids.contains(where: { side.contains($0) || listed.contains($0) }) { missing.insert("setaside:" + entity.cardId) }
            } else if !ids.contains(where: { listed.contains($0) }) {
                missing.insert(entity.cardId)
            }
        }
        guard !missing.isEmpty else { return nil }
        return "not in the bound deck: " + missing.sorted().joined(separator: ",")
    }
}

// MARK: - Snapshot state

enum OracleSnapshot {
    static func state(game: Game, segment: Int, queued: Int) -> OracleValue {
        let playerModel = game.computePlayerTrackerModel()
        let opponentModel = game.computeOpponentTrackerModel()
        return .object([
            "segment": .int(segment),
            "turn": .int(game.turnNumber()),
            "step": .string(OracleSerializer.stepName(game.gameEntity?[.step] ?? 0)),
            "queued_action_count": .int(queued),
            "entities": entities(game),
            "player_tracker": playerTracker(playerModel),
            "opponent_tracker": opponentTracker(opponentModel),
            "opponent_hand": opponentHand(game),
            "secrets": secrets(game),
            "counters": counters(game),
            "active_effects": activeEffects(game),
            "highlights": highlights(game, playerModel),
            "related_cards": relatedCards(game, playerModel, opponentModel)
        ])
    }

    static func entities(_ game: Game) -> OracleValue {
        let all = game.entities.values.sorted { $0.id < $1.id }
        return .array(all.map { e in
            .object([
                "id": .int(e.id),
                "card_id": .string(OracleSerializer.stableCardId(e.cardId)),
                "latest_card_id": .string(OracleSerializer.stableCardId(e.info.latestCardId)),
                "zone": .string(OracleSerializer.zoneName(e[.zone])),
                "zone_pos": .int(e[.zone_position]),
                "controller": .int(e[.controller]),
                "original_zone": OracleSerializer.enumName(e.info.originalZone),
                "original_controller": .int(e.info.originalController),
                "created": .bool(e.info.created),
                "was_shuffled_into_deck": .bool(e.wasShuffledIntoDeck),
                "was_set_aside_at_setup": .bool(e.wasSetAsideAtSetup),
                "hidden": .bool(e.info.hidden),
                "discarded": .bool(e.info.discarded),
                "extra_info": OracleSerializer.extraInfo(e.info.extraInfo)
            ])
        })
    }

    static func counts(_ deck: Int, _ hand: Int, _ hasCoin: Bool, _ started: Bool) -> OracleValue {
        return .object(["deck": .int(deck), "hand": .int(hand), "has_coin": .bool(hasCoin), "game_started": .bool(started)])
    }

    static func playerTracker(_ m: Game.PlayerTrackerModel) -> OracleValue {
        return .object([
            "mode": .string(m.groups != nil ? "zone_groups" : "flat"),
            "groups": OracleSerializer.groups(m.groups),
            "cards": OracleSerializer.rows(m.cards),
            "top": OracleSerializer.positionalRows(m.top),
            "bottom": OracleSerializer.positionalRows(m.bottom),
            "sideboards": OracleSerializer.sideboards(m.sideboards),
            "godfrey_cards": OracleSerializer.rows(m.godfreyCards),
            "counts": counts(m.deckCount, m.handCount, m.hasCoin, m.gameStarted)
        ])
    }

    static func opponentTracker(_ m: Game.OpponentTrackerModel) -> OracleValue {
        return .object([
            "cards": OracleSerializer.rows(m.cards),
            "groups": OracleSerializer.groups(m.groups),
            "related_cards": OracleSerializer.rows(m.relatedCards, ordered: false),
            "package_cards": OracleSerializer.rows(m.packageCards),
            "package_label": .string(m.packageLabel),
            "godfrey_cards": OracleSerializer.rows(m.godfreyCards),
            "counts": counts(m.deckCount, m.handCount, m.hasCoin, m.gameStarted)
        ])
    }

    static func opponentHand(_ game: Game) -> OracleValue {
        let hand = game.opponent.hand.sorted { ($0.zonePosition, $0.id) < ($1.zonePosition, $1.id) }
        return .array(hand.map { e in
            let creatorId = e.info.getCreatorId()
            let creator = creatorId > 0 ? game.entities[creatorId]?.cardId : nil
            return .object([
                "id": .int(e.id),
                "zone_pos": .int(e.zonePosition),
                "card_id": .string(OracleSerializer.stableCardId(e.cardId)),
                "card_mark": OracleSerializer.enumName(e.info.cardMark),
                "turn": .int(e.info.turn),
                "created": .bool(e.info.created),
                "creator_card_id": .str(creator.map { OracleSerializer.stableCardId($0) }),
                "cost_reduction": .int(e.info.costReduction)
            ])
        })
    }

    static func secrets(_ game: Game) -> OracleValue {
        guard let manager = game.secretsManager else {
            return .object(["active": .array([]), "secret_list": .array([])])
        }
        let active = manager.secrets.array().sorted { $0.entity.id < $1.entity.id }.map { secret -> OracleValue in
            let candidates = secret.excluded.filter { !$0.value }.compactMap { $0.key.ids.first }.sorted()
            return .object([
                "entity_id": .int(secret.entity.id),
                "card_class": OracleSerializer.enumName(TagClass(rawValue: secret.entity[.class])),
                "candidates": .array(candidates.map { .string($0) })
            ])
        }
        return .object(["active": .array(active),
                        "secret_list": OracleSerializer.rows(manager.getSecretList(), ordered: false)])
    }

    static func counterList(_ counters: [BaseCounter]) -> OracleValue {
        let constructed = counters.filter { !$0.isBattlegroundsCounter }.sorted { $0.counterId < $1.counterId }
        return .array(constructed.map { c in
            let hasValue = c.hasValue
            return .object([
                "id": .string(c.counterId),
                "visible": .bool(c.isVisible()),
                "has_value": .bool(hasValue),
                "value": hasValue ? .string(c.valueToShow()) : .null,
                "sort_value": .int(c.sortValue),
                "cards_to_display": .array((hasValue ? c.getCardsToDisplay() : []).map { OracleSerializer.stableCardId($0) }
                    .sorted().map { .string($0) })
            ])
        })
    }

    static func counters(_ game: Game) -> OracleValue {
        return .object(["player": counterList(game.counterManager.playerCounters),
                        "opponent": counterList(game.counterManager.opponentCounters)])
    }

    /// `ActiveEffects` keeps both lists private; read them without a
    /// production accessor.
    static func effectList(_ effects: ActiveEffects, _ label: String) -> [EntityBasedEffect] {
        for child in Mirror(reflecting: effects).children where child.label == label {
            if let list = child.value as? SynchronizedArray<EntityBasedEffect> { return list.array() }
        }
        return []
    }

    static func activeEffects(_ game: Game) -> OracleValue {
        func list(_ label: String) -> OracleValue {
            let effects = effectList(game.activeEffects, label)
                .sorted { ($0.cardId ?? "", $0.entityId) < ($1.cardId ?? "", $1.entityId) }
            return .array(effects.map {
                .object(["card_id": .str($0.cardId), "entity_id": .int($0.entityId),
                         "duration": OracleSerializer.enumName($0.effectDuration)])
            })
        }
        return .object(["player": list("playerEffects"), "opponent": list("opponentEffects")])
    }

    static func highlights(_ game: Game, _ model: Game.PlayerTrackerModel) -> OracleValue {
        let rows = model.groups?.deck ?? model.cards
        let live = rows.filter { $0.count > 0 }
        var sources = Set<String>()
        for entity in game.player.hand where game.relatedCardsManager.getCardWithHighlight(entity.cardId) != nil {
            sources.insert(entity.cardId)
        }
        let trackerRows = model.cards + (model.groups.map { $0.deck + $0.hand + $0.played } ?? [])
        for card in trackerRows where game.relatedCardsManager.getCardWithHighlight(card.id) != nil {
            sources.insert(card.id)
        }
        var result = [OracleValue]()
        for source in sources.sorted() {
            guard let handler = game.relatedCardsManager.getCardWithHighlight(source) else { continue }
            var matches = Set<String>()
            var pairs = [(String, String)]()
            for card in rows where card.count > 0 && !card.jousted {
                let color = handler.shouldHighlight(card: card, deck: live)
                guard color != .none else { continue }
                let key = OracleSerializer.stableCardId(card.id) + "|" + "\(color)".uppercased()
                if matches.insert(key).inserted {
                    pairs.append((OracleSerializer.stableCardId(card.id), "\(color)".uppercased()))
                }
            }
            pairs.sort { $0 < $1 }
            result.append(.object(["source_card_id": .string(source),
                                   "matches": .array(pairs.map { .object(["card_id": .string($0.0), "color": .string($0.1)]) })]))
        }
        return .array(result)
    }

    static func relatedEntry(_ game: Game, cardId: String, related: [Card?], player: Player, hovered: Entity?,
                             extra: [String: OracleValue]) -> OracleValue {
        let (stats, summary, largePool) = game.relatedCardsManager.getPoolStatistics(cardId: cardId, relatedCards: related,
                                                                                      player: player, hoveredEntity: hovered)
        let ids = related.compactMap { $0?.id }.map { OracleSerializer.stableCardId($0) }
        var object = extra
        object["related_card_ids"] = .array(ids.map { .string($0) })
        object["related_card_ids_sorted"] = .array(ids.sorted().map { .string($0) })
        object["pool_stats"] = OracleSerializer.poolStatistics(stats)
        object["summary"] = OracleSerializer.summary(summary)
        object["has_large_pool"] = .bool(largePool)
        return .object(object)
    }

    static func relatedCards(_ game: Game, _ playerModel: Game.PlayerTrackerModel,
                             _ opponentModel: Game.OpponentTrackerModel) -> OracleValue {
        var byEntity = [(Int, OracleValue)]()
        // Game.tooltipDisplay: our hand.
        for entity in game.player.hand {
            let effectCardId = RelatedCardsManager.getEffectCardId(entity, entity.cardId)
            let related = game.getRelatedCards(player: game.player, cardId: effectCardId, inHand: true,
                                               handPosition: entity.zonePosition)
            guard !related.isEmpty else { continue }
            byEntity.append((entity.id, relatedEntry(game, cardId: effectCardId, related: related, player: game.player,
                                                     hovered: entity, extra: [
                "entity_id": .int(entity.id), "side": .string("player"), "source": .string("hand"),
                "card_id": .string(OracleSerializer.stableCardId(entity.cardId)),
                "effect_card_id": .string(OracleSerializer.stableCardId(effectCardId))])))
        }
        // Our and the opponent's secrets / objective zone.
        let sides: [(String, Player)] = [("player", game.player), ("opponent", game.opponent)]
        for (side, player) in sides {
            for entity in player.objectives {
                let related = game.getRelatedCards(player: player, cardId: entity.cardId, objectiveEntity: entity)
                guard !related.isEmpty else { continue }
                byEntity.append((entity.id, relatedEntry(game, cardId: entity.cardId, related: related, player: player,
                                                         hovered: entity, extra: [
                    "entity_id": .int(entity.id), "side": .string(side), "source": .string("objective"),
                    "card_id": .string(OracleSerializer.stableCardId(entity.cardId)),
                    "effect_card_id": .string(OracleSerializer.stableCardId(entity.cardId))])))
            }
        }
        byEntity.sort { $0.0 < $1.0 }

        // TrackerCardHoverHandler.setRelatedCardsTooltip: the tracker rows.
        var rowKeys = Set<String>()
        var byRow = [((String, String, String), OracleValue)]()
        func addRows(_ cards: [Card], side: String, player: Player) {
            for card in cards {
                let effectCardId = (card.extraInfo as? AssembledHalves)?.effectCardId(card.id) ?? card.id
                let key = (side, OracleSerializer.stableCardId(card.id), OracleSerializer.stableCardId(effectCardId))
                guard rowKeys.insert("\(key.0)|\(key.1)|\(key.2)").inserted else { continue }
                let related = game.getRelatedCards(player: player, cardId: effectCardId)
                guard !related.isEmpty else { continue }
                byRow.append((key, relatedEntry(game, cardId: effectCardId, related: related, player: player, hovered: nil,
                                                extra: ["side": .string(side), "card_id": .string(key.1),
                                                        "effect_card_id": .string(key.2)])))
            }
        }
        let playerRows = playerModel.cards + (playerModel.groups.map { $0.deck + $0.hand + $0.played } ?? [])
        addRows(playerRows, side: "player", player: game.player)
        let opponentRows = opponentModel.cards + (opponentModel.groups.map { $0.deck + $0.hand + $0.played } ?? [])
            + opponentModel.relatedCards
        addRows(opponentRows, side: "opponent", player: game.opponent)
        byRow.sort { $0.0 < $1.0 }
        return .object(["by_entity": .array(byEntity.map { $0.1 }), "by_tracker_row": .array(byRow.map { $0.1 })])
    }
}

// MARK: - Inputs, profile and safety

struct OracleInputs: Decodable {
    struct Fixture: Decodable { let name: String; let power: String; let date: String; let deck: String }
    struct SessionFile: Decodable { let name: String; let role: String }
    struct Session: Decodable { let dir: String; let files: [SessionFile] }
    struct Expected: Decodable {
        let fixture_games: Int
        let gm7_games: Int
        let gm7_reconnect_segments: Int
        let nodeck_variants: Int
    }
    let schema_version: String
    let fixtures: [Fixture]
    let gm7_sessions: [Session]
    let nodeck_variants: [String]
    let expected: Expected

    static func load() throws -> OracleInputs {
        guard let url = Bundle(for: GoldenOracleExportTests.self).url(forResource: "oracle-inputs", withExtension: "json") else {
            throw XCTSkip("oracle-inputs.json 不在测试包里")
        }
        return try JSONDecoder().decode(OracleInputs.self, from: Data(contentsOf: url))
    }
}

enum OracleProfile {
    /// The volatile settings the export runs with: real `Settings.*` keys.
    static let values: [(String, Any)] = [
        (Settings.hsreplay_auto_synchronize_matches, false),
        (Settings.notify_game_start, false),
        (Settings.show_timer, false),
        (Settings.enable_mulligan_guide, false),
        (Settings.hide_all_trackers_when_not_in_game, false),
        (Settings.hide_all_trackers_when_game_in_background, false),
        (Settings.group_cards_by_zone, true),
        (Settings.show_player_tracker, true),
        (Settings.show_opponent_tracker, true),
        (Settings.show_player_get, false),
        (Settings.show_opponent_created, true),
        (Settings.highlight_discarded, true),
        (Settings.remove_cards_from_deck, true),
        (Settings.highlight_cards_in_hand, true),
        (Settings.outfinder_enabled, true),
        (Settings.outfinder_in_deck, true),
        (Settings.outfinder_in_hand, true),
        (Settings.outfinder_use_percentages, true),
        (Settings.clear_trackers_end, false),
        (Settings.counter_visibility_overrides, [String: Any]()),
        (Settings.related_card_visibility_overrides, [String: Any]())
    ]

    /// Merges the profile into the argument domain (keeping XCTest's own
    /// launch arguments); returns the domain as it was.
    @discardableResult
    static func apply() -> [String: Any] {
        let defaults = UserDefaults.standard
        let original = defaults.volatileDomain(forName: UserDefaults.argumentDomain)
        var merged = original
        for (key, value) in values { merged[key] = value }
        defaults.setVolatileDomain(merged, forName: UserDefaults.argumentDomain)
        CounterVisibilitySettings.instance.invalidate()
        RelatedCardVisibilitySettings.instance.invalidate()
        return original
    }

    static func restore(_ original: [String: Any]) {
        UserDefaults.standard.setVolatileDomain(original, forName: UserDefaults.argumentDomain)
        CounterVisibilitySettings.instance.invalidate()
        RelatedCardVisibilitySettings.instance.invalidate()
    }

    static var manifestValue: OracleValue {
        var object = [String: OracleValue]()
        for (key, value) in values {
            if let b = value as? Bool { object[key] = .bool(b) } else { object[key] = .object([:]) }
        }
        return .object(object)
    }
}

enum OracleSafety {
    static var bundleId: String { Bundle.main.bundleIdentifier ?? "net.hearthsim.hstracker" }

    static func persistentDomain() -> [String: Any] {
        return UserDefaults.standard.persistentDomain(forName: bundleId) ?? [:]
    }

    /// Keys whose value differs (or that appeared / went away).
    static func changedKeys(_ before: [String: Any], _ after: [String: Any]) -> [String] {
        var changed = [String]()
        for key in Set(before.keys).union(after.keys) {
            let a = before[key].map { $0 as AnyObject }, b = after[key].map { $0 as AnyObject }
            if let a, let b {
                if !a.isEqual(b) { changed.append(key) }
            } else if a != nil || b != nil {
                changed.append(key)
            }
        }
        return changed.sorted()
    }

    static var realmURL: URL? {
        return FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("HSTracker/hstracker.realm")
    }

    /// Size and SHA-256 of the realm file's bytes: the database is never opened.
    static func realmFingerprint() -> String {
        guard let url = realmURL, let data = try? Data(contentsOf: url) else { return "absent" }
        return "\(data.count):\(sha256(data))"
    }

    static func sha256(_ data: Data) -> String {
        return SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }
}

// MARK: - Exporter

final class GoldenOracleExporter {
    struct SourceGames {
        let slugBase: String
        let sourceType: String
        let sourcePath: String
        let lines: [OracleLine]
        let games: [OracleGameSpec]
        let decks: [OracleDecks.Found]
        let fixtureDeck: Deck?
    }

    struct GameEntry {
        let slug: String
        let file: String
        var sha256 = ""
        let sourceType: String
        let sourcePath: String
        let gameIndex: Int
        let output: OracleReplayer.Output
        let gameStartSource: String
        let deckBound: Bool
        let deckMismatchReason: String?
        let truncated: Bool
        let variant: String?
        let segments: Int
        let practice: Bool
        let header: OracleValue
    }

    let replayer: OracleReplayer
    var timings: [(String, TimeInterval)] = []
    /// The player name seen in the most games of all inputs.
    var preferredLocalName: String?

    static func mostFrequentName(_ sources: [SourceGames]) -> String? {
        var counts = [String: Int]()
        for source in sources {
            for game in source.games {
                for player in game.players where player.name != OracleReplayer.unknownHuman {
                    counts[player.name, default: 0] += 1
                }
            }
        }
        return counts.sorted { $0.value != $1.value ? $0.value > $1.value : $0.key < $1.key }.first?.key
    }

    init(replayer: OracleReplayer) {
        self.replayer = replayer
    }

    static func fixtureSource(_ fixture: OracleInputs.Fixture, bundle: Bundle) throws -> (SourceGames, Data) {
        let parts = fixture.date.split(separator: "-").compactMap { Int($0) }
        let base = OracleTimeline.utcMidnight(year: parts[0], month: parts[1], day: parts[2])
        let name = (fixture.power as NSString).lastPathComponent
        guard let url = bundle.url(forResource: (name as NSString).deletingPathExtension, withExtension: "log") else {
            throw NSError(domain: "oracle", code: 1, userInfo: [NSLocalizedDescriptionKey: "fixture \(name) 不在测试包里"])
        }
        let data = try Data(contentsOf: url)
        let lines = OracleTimeline.read(data: data, namespace: .power, info: OracleTimeline.power, prefix: "D ",
                                        baseDay: base, sessionStartSeconds: nil, sourceFile: name, readerOrder: 0)
        let deckName = ((fixture.deck as NSString).lastPathComponent as NSString).deletingPathExtension
        guard let deckURL = bundle.url(forResource: deckName, withExtension: "json") else {
            throw NSError(domain: "oracle", code: 2, userInfo: [NSLocalizedDescriptionKey: "\(fixture.deck) 不在测试包里"])
        }
        let deck = try JSONDecoder().decode(OracleDeckFile.self, from: Data(contentsOf: deckURL)).makeDeck()
        return (SourceGames(slugBase: "fixture__\(fixture.name)", sourceType: "fixture", sourcePath: fixture.power,
                            lines: lines, games: OracleStructure.games(lines, hasLoadingScreen: false),
                            decks: [], fixtureDeck: deck), data)
    }

    /// `Hearthstone_YYYY_MM_DD_HH_MM_SS`: the base day and the start time.
    static func sessionStart(_ dirName: String) -> (Date, Int)? {
        let parts = dirName.split(separator: "_").compactMap { Int($0) }
        guard parts.count == 6 else { return nil }
        return (OracleTimeline.utcMidnight(year: parts[0], month: parts[1], day: parts[2]),
                parts[3] * 3600 + parts[4] * 60 + parts[5])
    }

    static func sessionSource(_ session: OracleInputs.Session, root: URL) throws -> (SourceGames, [(String, Data)]) {
        let dirName = (session.dir as NSString).lastPathComponent
        guard let (base, start) = sessionStart(dirName) else {
            throw NSError(domain: "oracle", code: 3, userInfo: [NSLocalizedDescriptionKey: "会话目录名无法解析: \(dirName)"])
        }
        var files = [(String, Data)]()
        var power = [OracleLine](), loading = [OracleLine](), decks = [OracleLine]()
        for file in session.files {
            let url = root.appendingPathComponent(session.dir).appendingPathComponent(file.name)
            let data = try Data(contentsOf: url)
            files.append(("\(session.dir)/\(file.name)", data))
            switch file.role {
            case "power":
                power = OracleTimeline.read(data: data, namespace: .power, info: OracleTimeline.power, prefix: "D ",
                                            baseDay: base, sessionStartSeconds: start, sourceFile: file.name, readerOrder: 0)
            case "loading_screen":
                loading = OracleTimeline.read(data: data, namespace: .loadingScreen, info: OracleTimeline.loadingScreen,
                                              prefix: "D ", baseDay: base, sessionStartSeconds: start,
                                              sourceFile: file.name, readerOrder: 1)
            case "decks":
                decks = OracleTimeline.read(data: data, namespace: .decks, info: nil, prefix: "I ",
                                            baseDay: base, sessionStartSeconds: start, sourceFile: file.name, readerOrder: 2)
            default:
                break
            }
        }
        let merged = OracleTimeline.merge(power, loading)
        return (SourceGames(slugBase: dirName, sourceType: "gm7", sourcePath: session.dir, lines: merged,
                            games: OracleStructure.games(merged, hasLoadingScreen: !loading.isEmpty),
                            decks: OracleDecks.findingBlocks(decks), fixtureDeck: nil), files)
    }

    /// The last "Finding Game With Deck:" in (previous game's end, this CREATE_GAME].
    static func gm7Deck(_ source: SourceGames, _ spec: OracleGameSpec) -> Deck? {
        let create = source.lines[spec.segments[0].createIndex].line.time
        var lower: LogDate?
        if let previous = source.games.last(where: { $0.index < spec.index }) {
            let endLine = source.lines[max(previous.entryIndex, min(previous.endIndex, source.lines.count) - 1)]
            lower = endLine.line.time
        }
        let found = source.decks.last { d in d.time <= create && (lower.map { $0 < d.time } ?? true) }
        guard let found, let parsed = DeckSerializer.deserializeDeckString(deckString: found.deckString),
              !parsed.cards.isEmpty else { return nil }
        // A plain in-memory Deck, never added to Realm.
        let deck = Deck()
        deck.name = found.name
        deck.playerClass = parsed.getHero()?.playerClass ?? .neutral
        deck.heroId = parsed.getHero()?.id ?? ""
        for card in parsed.cards { deck.cards.append(RealmCard(id: card.id, count: card.count)) }
        for (owner, cards) in parsed.getSideboards() {
            let sideboard = RealmSideboard(ownerCardId: owner)
            for card in cards { sideboard.cards.append(RealmCard(id: card.id, count: card.count)) }
            deck.sideboards.append(sideboard)
        }
        return deck
    }

    func export(source: SourceGames, spec: OracleGameSpec, variant: String?, gameSuffix: String) throws -> GameEntry {
        guard CoreManager.hearthstoneApp == nil else {
            throw NSError(domain: "oracle", code: 4, userInfo: [NSLocalizedDescriptionKey: "检测到炉石运行，中止导出"])
        }
        let slug = source.slugBase + gameSuffix + (variant.map { "__\($0)" } ?? "")
        let started = Date()
        var deck: Deck? = variant == "nodeck" ? nil : (source.fixtureDeck ?? Self.gm7Deck(source, spec))
        var output = replayer.replay(lines: source.lines, spec: spec, deck: deck, preferredLocalName: preferredLocalName)
        let standIn = OracleReplayer.matchInfo(spec, preferredLocalName: preferredLocalName)
        var mismatch: String?
        if deck != nil, let reason = output.deckMismatch {
            mismatch = reason
            deck = nil
            output = replayer.replay(lines: source.lines, spec: spec, deck: nil, preferredLocalName: preferredLocalName)
        }
        timings.append((slug, Date().timeIntervalSince(started)))
        if let standIn, standIn.localId != output.playerId {
            output.warnings.append("player id \(output.playerId) differs from the MatchInfo stand-in's \(standIn.localId)")
        }
        if standIn == nil {
            output.warnings.append("no MatchInfo stand-in: player names unresolved")
        }
        let header: OracleValue = .object([
            "kind": .string("header"), "schema_version": .string("1.0"), "slug": .string(slug),
            "build_number": .int(output.buildNumber), "game_type": .string(output.gameType),
            "format_type": .string(output.formatType), "player_id": .int(output.playerId),
            "opponent_id": .int(output.opponentId), "deck_bound": .bool(deck != nil),
            "variant": .str(variant), "player_deck": deck.map { OracleDecks.makePlainDeck($0) } ?? .null
        ])
        return GameEntry(slug: slug, file: "games/\(slug).jsonl", sourceType: source.sourceType,
                         sourcePath: source.sourcePath, gameIndex: spec.index, output: output,
                         gameStartSource: spec.realLoadingScreen ? "loading_screen" : "synthetic",
                         deckBound: deck != nil, deckMismatchReason: mismatch, truncated: spec.truncated,
                         variant: variant, segments: spec.segments.count, practice: spec.isPractice, header: header)
    }

    static func jsonl(_ entry: GameEntry) -> Data {
        var data = OracleSerializer.line(entry.header)
        for record in entry.output.records { data.append(OracleSerializer.line(record.value)) }
        return data
    }

    static func manifestGame(_ e: GameEntry) -> OracleValue {
        var tags = [String]()
        if e.variant == nil { tags.append("core") }
        if !e.output.rewinds.isEmpty { tags.append("rewind") }
        if e.segments > 1 { tags.append("reconnect") }
        if e.practice { tags.append("practice") }
        if e.variant == "nodeck" { tags.append("nodeck") }
        if e.truncated { tags.append("truncated") }
        return .object([
            "slug": .string(e.slug), "file": .string(e.file), "sha256": .string(e.sha256),
            "source_type": .string(e.sourceType), "source_path": .string(e.sourcePath),
            "game_index": .int(e.gameIndex), "game_type": .string(e.output.gameType),
            "format_type": .string(e.output.formatType), "build_number": .int(e.output.buildNumber),
            "game_start_source": .string(e.gameStartSource), "deck_bound": .bool(e.deckBound),
            "deck_mismatch_reason": .str(e.deckMismatchReason), "truncated": .bool(e.truncated),
            "variant": .str(e.variant), "tags": .array(tags.map { .string($0) }), "segments": .int(e.segments),
            "rewind_count": .int(e.output.rewinds.count), "snapshot_count": .int(e.output.snapshotCount),
            "deduped_snapshots": .int(e.output.deduped),
            "queued_action_warnings": .int(e.output.queuedActionWarnings),
            "rewind_self_check": .array(e.output.selfChecks.map {
                .object(["rewind_index": .int($0.rewindIndex), "compared": .int($0.compared),
                         "mismatches": .int($0.mismatches), "first_mismatch_line_no": .int($0.firstMismatchLineNo)])
            }),
            "warnings": .array(e.output.warnings.map { .string($0) })
        ])
    }
}

// MARK: - The gated export

class GoldenOracleExportTests: HSTrackerTests {

    static func waitForCoreManager() -> CoreManager? {
        let deadline = Date().addingTimeInterval(30)
        while AppDelegate.instance().coreManager == nil && Date() < deadline {
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.05))
        }
        return AppDelegate.instance().coreManager
    }

    static func makeLogDir() throws -> String {
        let dir = (NSTemporaryDirectory() as NSString).appendingPathComponent("hstracker-oracle-\(UUID().uuidString)")
        try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        return dir
    }

    func testExportGoldenOracle() throws {
        let env = ProcessInfo.processInfo.environment
        guard env["HSTRACKER_ORACLE_EXPORT"] == "1" else {
            throw XCTSkip("Golden Oracle 全量导出只在 HSTRACKER_ORACLE_EXPORT=1 时运行")
        }
        continueAfterFailure = false
        guard let outPath = env["HSTRACKER_ORACLE_OUT"], !outPath.isEmpty else {
            XCTFail("缺 HSTRACKER_ORACLE_OUT")
            return
        }
        let only = env["HSTRACKER_ORACLE_ONLY"].flatMap { $0.isEmpty ? nil : $0 }
        let corpusRoot = URL(fileURLWithPath: env["HSTRACKER_ORACLE_CORPUS"] ?? "/Volumes/GM7/hstracker-corpus")
        print("ORACLE timezone: \(TimeZone.current.identifier)")
        if let expected = env["HSTRACKER_ORACLE_EXPECT_TZ"], !expected.isEmpty {
            // TZ=UTC reads back as the identifier "GMT": compare the variable and the offset.
            XCTAssertEqual(env["TZ"], expected, "TEST_RUNNER_TZ 没有传到测试宿主")
            XCTAssertEqual(TimeZone.current.secondsFromGMT(), TimeZone(identifier: expected)?.secondsFromGMT(),
                           "测试宿主的时区不是 \(expected)")
        }

        let fm = FileManager.default
        let tmpPath = outPath + ".tmp"
        guard !fm.fileExists(atPath: outPath), !fm.fileExists(atPath: tmpPath) else {
            XCTFail("\(outPath) 或 \(tmpPath) 已存在，拒绝覆盖")
            return
        }
        guard let core = Self.waitForCoreManager() else {
            XCTFail("测试宿主没有启动完")
            return
        }
        guard CoreManager.hearthstoneApp == nil else {
            XCTFail("检测到炉石运行，中止导出")
            return
        }

        // Card database: language and build.
        XCTAssertEqual(Settings.hearthstoneLanguage, .zhCN, "卡库语言必须是 zhCN")
        let sample = Cards.by(cardId: "CFM_630")?.name ?? ""
        XCTAssertTrue(sample.unicodeScalars.contains { $0.value >= 0x4E00 && $0.value <= 0x9FFF }, "卡库不是中文: \(sample)")
        let bundledBuild = Bundle.main.url(forResource: "cards-version", withExtension: "txt")
            .flatMap { try? String(contentsOf: $0, encoding: .utf8) }?.trimmingCharacters(in: .whitespacesAndNewlines)
        let repoBuild = (try? String(contentsOf: URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("HSTracker/cards-version.txt"), encoding: .utf8))?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        XCTAssertNotNil(bundledBuild)
        XCTAssertEqual(bundledBuild, repoBuild, "宿主卡库 build 与 cards-version.txt 不一致")

        let defaultsBefore = OracleSafety.persistentDomain()
        let realmBefore = OracleSafety.realmFingerprint()
        let originalDomain = OracleProfile.apply()
        let savedLogReader = core.logReaderManager
        let logDir = try Self.makeLogDir()
        OfflineReplay.isActive = true
        defer {
            OfflineReplay.isActive = false
            OfflineReplay.resetRuntime()
            core.logReaderManager = savedLogReader
            OracleProfile.restore(originalDomain)
            try? fm.removeItem(atPath: logDir)
        }

        let inputs = try OracleInputs.load()
        let bundle = Bundle(for: GoldenOracleExportTests.self)
        let exporter = GoldenOracleExporter(replayer: OracleReplayer(core: core, logDir: logDir))
        var entries = [GoldenOracleExporter.GameEntry]()
        var inputHashes = [String: OracleValue]()
        var fixtureGames = 0, gm7Games = 0, reconnects = 0

        // HSTRACKER_ORACLE_ONLY: comma-separated slug fragments, for trial runs.
        func wanted(_ slug: String) -> Bool {
            guard let only else { return true }
            return only.split(separator: ",").contains { slug.contains($0) }
        }

        do {
            try fm.createDirectory(atPath: tmpPath + "/games", withIntermediateDirectories: true)
            // Pass 1: the name in most games stands for us where both players are named.
            var nameSources = [GoldenOracleExporter.SourceGames]()
            for fixture in inputs.fixtures {
                nameSources.append(try GoldenOracleExporter.fixtureSource(fixture, bundle: bundle).0)
            }
            for session in inputs.gm7_sessions {
                let source = try GoldenOracleExporter.sessionSource(session, root: corpusRoot).0
                nameSources.append(GoldenOracleExporter.SourceGames(slugBase: source.slugBase, sourceType: source.sourceType,
                                                                    sourcePath: source.sourcePath, lines: [],
                                                                    games: source.games, decks: [], fixtureDeck: nil))
            }
            exporter.preferredLocalName = GoldenOracleExporter.mostFrequentName(nameSources)
            nameSources.removeAll()

            for fixture in inputs.fixtures {
                let (source, data) = try GoldenOracleExporter.fixtureSource(fixture, bundle: bundle)
                inputHashes[fixture.power] = .string(OracleSafety.sha256(data))
                if let deckURL = bundle.url(forResource: ((fixture.deck as NSString).lastPathComponent as NSString).deletingPathExtension,
                                            withExtension: "json") {
                    inputHashes[fixture.deck] = .string(OracleSafety.sha256(try Data(contentsOf: deckURL)))
                }
                fixtureGames += source.games.count
                for spec in source.games {
                    let suffix = source.games.count > 1 ? String(format: "__g%02d", spec.index) : ""
                    for variant in [nil, "nodeck"] as [String?] {
                        let slug = source.slugBase + suffix + (variant.map { "__\($0)" } ?? "")
                        if variant != nil && !inputs.nodeck_variants.contains(source.slugBase + suffix) { continue }
                        guard wanted(slug) else { continue }
                        entries.append(try exporter.export(source: source, spec: spec, variant: variant, gameSuffix: suffix))
                        print("ORACLE exported \(slug) in \(String(format: "%.1f", exporter.timings.last?.1 ?? 0)) s")
                    }
                }
            }
            for session in inputs.gm7_sessions {
                let (source, files) = try GoldenOracleExporter.sessionSource(session, root: corpusRoot)
                for (path, data) in files { inputHashes[path] = .string(OracleSafety.sha256(data)) }
                gm7Games += source.games.count
                reconnects += source.games.reduce(0) { $0 + $1.segments.count - 1 }
                for spec in source.games {
                    let suffix = String(format: "__g%02d", spec.index)
                    for variant in [nil, "nodeck"] as [String?] {
                        let slug = source.slugBase + suffix + (variant.map { "__\($0)" } ?? "")
                        if variant != nil && !inputs.nodeck_variants.contains(source.slugBase + suffix) { continue }
                        guard wanted(slug) else { continue }
                        entries.append(try exporter.export(source: source, spec: spec, variant: variant, gameSuffix: suffix))
                        print("ORACLE exported \(slug) in \(String(format: "%.1f", exporter.timings.last?.1 ?? 0)) s")
                    }
                }
            }
            if only == nil {
                XCTAssertEqual(fixtureGames, inputs.expected.fixture_games, "fixture 局数")
                XCTAssertEqual(gm7Games, inputs.expected.gm7_games, "GM7 局数")
                XCTAssertEqual(reconnects, inputs.expected.gm7_reconnect_segments, "GM7 重连段数")
            }

            entries.sort { $0.slug < $1.slug }
            for k in entries.indices {
                let data = GoldenOracleExporter.jsonl(entries[k])
                entries[k].sha256 = OracleSafety.sha256(data)
                try data.write(to: URL(fileURLWithPath: tmpPath + "/" + entries[k].file))
            }
            let counterCount = core.game.counterManager.playerCounters.filter { !$0.isBattlegroundsCounter }.count
                + core.game.counterManager.opponentCounters.filter { !$0.isBattlegroundsCounter }.count
            let manifest: OracleValue = .object([
                "schema_version": .string("1.0"),
                "carddb_build": .int(Int(bundledBuild ?? "") ?? 0),
                "hearthstone_language": .string("zhCN"),
                "constructed_counter_count": .int(counterCount),
                "network_inputs": .string("none"),
                "known_deviations": .array([
                    "secrets_avenge_deferred_to_top_block_end", "secrets_reckoning_deferred_to_top_block_end",
                    "turn_queue_deferred_to_top_block_end", "hero_assignment_deferred_to_top_block_end",
                    "transformed_secret_removal_deferred_to_top_block_end", "remote_live_secrets_disabled",
                    "mulligan_guide_disabled", "per_game_independent_replay", "synthetic_reconnect_resets",
                    "match_info_from_log_player_names"
                ].map { .string($0) }),
                "settings_profile": OracleProfile.manifestValue,
                "sort_notes": .string("sortCardList 按 zhCN 本地化卡名用 Swift String < 排序（Unicode 规范等价）；主键平局的相邻行由序列化层次级键 (card_id, is_created, zone_status, was_discarded, jousted, count) 打破；无序集合按同一主键 + 次级键全排序；top/bottom 保留牌库位置原序"),
                "inputs": .object(inputHashes),
                "games": .array(entries.map { GoldenOracleExporter.manifestGame($0) })
            ])
            var manifestData = OracleSerializer.encode(manifest)
            manifestData.append(0x0A)
            try manifestData.write(to: URL(fileURLWithPath: tmpPath + "/manifest.json"))
            try fm.moveItem(atPath: tmpPath, toPath: outPath)
        } catch {
            try? fm.removeItem(atPath: tmpPath)
            throw error
        }

        // Diagnostics.
        let total = entries.reduce(0) { $0 + $1.output.snapshotCount }
        let time = exporter.timings.reduce(0) { $0 + $1.1 }
        print("ORACLE games=\(entries.count) snapshots=\(total) seconds=\(String(format: "%.1f", time))")
        for e in entries {
            if let reason = e.deckMismatchReason { print("ORACLE deck mismatch \(e.slug): \(reason)") }
            for check in e.output.selfChecks where check.mismatches > 0 {
                print("ORACLE rewind self-check \(e.slug) #\(check.rewindIndex): \(check.mismatches)/\(check.compared) first line \(check.firstMismatchLineNo ?? -1)")
            }
            for w in e.output.warnings { print("ORACLE warning \(e.slug): \(w)") }
            XCTAssertEqual(e.output.blockedSyncStats, 0, "\(e.slug): syncStats 被调用")
        }

        // Nothing written to the user's data.
        Self.drainMainLong()
        let changed = OracleSafety.changedKeys(defaultsBefore, OracleSafety.persistentDomain())
        XCTAssertEqual(changed, [], "导出改动了持久化 UserDefaults 键: \(changed)")
        XCTAssertEqual(OracleSafety.realmFingerprint(), realmBefore, "hstracker.realm 被改动")
    }

    static func drainMainLong() {
        OracleReplayer.drainMain()
        RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.5))
        OracleReplayer.drainMain()
    }
}
