//
//  GoldenOracleDriverTests.swift
//  HSTrackerTests
//
//  The Golden Oracle exporter's parts, on bundled fixtures only (no GM7):
//  run by every `xcodebuild test`.
//

import XCTest
@testable import HSTracker

class GoldenOracleDriverTests: HSTrackerTests {

    private var core: CoreManager!
    private var savedLogReader: LogReaderManager?
    private var savedDomain: [String: Any] = [:]
    private var logDir = ""

    override func setUp() {
        super.setUp()
        core = GoldenOracleExportTests.waitForCoreManager()
        XCTAssertNotNil(core, "the test host app never finished launching")
        savedLogReader = core?.logReaderManager
        savedDomain = OracleProfile.apply()
        logDir = (try? GoldenOracleExportTests.makeLogDir()) ?? NSTemporaryDirectory()
    }

    override func tearDown() {
        OfflineReplay.isActive = false
        OfflineReplay.resetRuntime()
        if let savedLogReader { core?.logReaderManager = savedLogReader }
        OracleProfile.restore(savedDomain)
        try? FileManager.default.removeItem(atPath: logDir)
        super.tearDown()
    }

    private var bundle: Bundle { Bundle(for: GoldenOracleDriverTests.self) }

    private func fixture(_ name: String) throws -> GoldenOracleExporter.SourceGames {
        let inputs = try OracleInputs.load()
        guard let entry = inputs.fixtures.first(where: { $0.name == name }) else {
            throw XCTSkip("\(name) 不在 oracle-inputs.json")
        }
        return try GoldenOracleExporter.fixtureSource(entry, bundle: bundle).0
    }

    private func exporter() -> GoldenOracleExporter {
        return GoldenOracleExporter(replayer: OracleReplayer(core: core, logDir: logDir))
    }

    // MARK: - LogLine and the time line

    func testLogLineFromBaseDateIgnoresClockAndTimeZone() {
        let base = OracleTimeline.utcMidnight(year: 2026, month: 12, day: 1)
        XCTAssertEqual(base.timeIntervalSince1970, 1_796_083_200)
        let text = "D 23:59:58.1234567 PowerTaskList.DebugPrintPower() - BLOCK_END"
        let saved = NSTimeZone.default
        defer { NSTimeZone.default = saved }
        NSTimeZone.default = TimeZone(identifier: "Asia/Shanghai")!
        let shanghai = LogLine(namespace: .power, line: text, baseDateUTC: base)
        NSTimeZone.default = TimeZone(identifier: "UTC")!
        let utc = LogLine(namespace: .power, line: text, baseDateUTC: base)
        XCTAssertEqual(shanghai.time, utc.time)
        XCTAssertEqual(utc.time.date.timeIntervalSince(base), 86_398)
        XCTAssertEqual(utc.time.subseconds, 1_234_567)
        XCTAssertEqual(utc.content, "PowerTaskList.DebugPrintPower() - BLOCK_END")
        // A line too short to carry a time sits at the base date, not at "now".
        let short = LogLine(namespace: .power, line: "D 00:00:01", baseDateUTC: base)
        XCTAssertEqual(short.time.date, base)
        XCTAssertEqual(short.content, "")
    }

    func testTimelineCrossesMidnightAndSessionStart() {
        let base = OracleTimeline.utcMidnight(year: 2026, month: 12, day: 1)
        let text = """
        D 00:32:00.0000000 GameState.DebugPrintPower() - CREATE_GAME
        I 00:33:00.0000000 GameState.DebugPrintPower() - not this reader's prefix
        D 23:59:00.0000000 GameState.DebugPrintPower() - later the same day
        D 00:01:00.0000000 GameState.DebugPrintPower() - after midnight\r
        D 00:02:00.0000000 Gameplay.Start() - filtered out
        """
        let lines = OracleTimeline.read(data: Data(text.utf8), namespace: .power, info: OracleTimeline.power,
                                        prefix: "D ", baseDay: base, sessionStartSeconds: 23 * 3600 + 52 * 60 + 12,
                                        sourceFile: "Power.log", readerOrder: 0)
        XCTAssertEqual(lines.map { $0.lineNo }, [1, 3, 4])
        // 00:32 is before the session's 23:52:12 start: already the next day.
        XCTAssertEqual(lines[0].line.time.date.timeIntervalSince(base), 86_400 + 32 * 60)
        // 23:59 steps back more than 12 hours from 00:32 the day after? No: it is later
        // in the clock, so it is the same (second) day.
        XCTAssertEqual(lines[1].line.time.date.timeIntervalSince(base), 86_400 + 23 * 3600 + 59 * 60)
        // 00:01 after 23:59 is one more day.
        XCTAssertEqual(lines[2].line.time.date.timeIntervalSince(base), 2 * 86_400 + 60)
        XCTAssertEqual(lines[2].content, "GameState.DebugPrintPower() - after midnight")
    }

    func testMergeKeepsFileOrderAndPutsPowerFirstOnTies() {
        let base = OracleTimeline.utcMidnight(year: 2026, month: 12, day: 5)
        let power = OracleTimeline.read(data: Data("""
        D 10:00:01.0000000 GameState.DebugPrintPower() - A
        D 10:00:00.5000000 GameState.DebugPrintPower() - B
        D 10:00:02.0000000 PowerTaskList.DebugPrintPower() - C
        """.utf8), namespace: .power, info: OracleTimeline.power, prefix: "D ", baseDay: base,
                                        sessionStartSeconds: nil, sourceFile: "Power.log", readerOrder: 0)
        let loading = OracleTimeline.read(data: Data("""
        D 10:00:00.0000000 Gameplay.Start()
        D 10:00:02.0000000 LoadingScreen.OnSceneLoaded() - prevMode=TOURNAMENT currMode=GAMEPLAY
        """.utf8), namespace: .loadingScreen, info: OracleTimeline.loadingScreen, prefix: "D ", baseDay: base,
                                          sessionStartSeconds: nil, sourceFile: "LoadingScreen.log", readerOrder: 1)
        let merged = OracleTimeline.merge(power, loading).map { $0.content.prefix(20) }
        XCTAssertEqual(merged, ["Gameplay.Start()", "GameState.DebugPrint", "GameState.DebugPrint",
                                "PowerTaskList.DebugP", "LoadingScreen.OnScen"])
    }

    func testLogReaderInfoMatches() {
        let power = OracleTimeline.power
        XCTAssertTrue(power.matches(content: "PowerTaskList.DebugPrintPower() - BLOCK_END"))
        XCTAssertTrue(power.matches(content: "GameState.DebugPrintGame() - GameType=GT_RANKED"))
        XCTAssertTrue(power.matches(content: "Something - Begin Spectating"))
        XCTAssertFalse(power.matches(content: "PowerTaskList.DebugDump() - Block Start=(null)"))
        let loading = OracleTimeline.loadingScreen
        XCTAssertTrue(loading.matches(content: "Gameplay.Start()"))
        XCTAssertTrue(loading.matches(content: "MulliganManager.HandleGameStart() - IsPastBeginPhase()=True"))
        XCTAssertFalse(loading.matches(content: "LoadingScreen.OnSceneUnloaded() - prevMode=GAMEPLAY"))
        XCTAssertTrue(LogReaderInfo(name: .rachelle).matches(content: "anything"))
    }

    // MARK: - Canonical order

    func testTieBreakKeepsProductionOrderAndOrdersTies() throws {
        guard let base = Cards.by(cardId: "CFM_630") else { throw XCTSkip("卡库没有 CFM_630") }
        let created = base.copy(); created.isCreated = true; created.count = 1
        let plain = base.copy(); plain.count = 2
        let burned = base.copy(); burned.zoneStatus = .burned; burned.count = 1
        guard let cheaper = Cards.by(cardId: "CORE_EX1_145") else { throw XCTSkip("卡库没有 CORE_EX1_145") }
        let a = OracleSerializer.breakTies([cheaper, created, burned, plain]).map { OracleSerializer.cardRow($0) }
        let b = OracleSerializer.breakTies([cheaper, plain, created, burned]).map { OracleSerializer.cardRow($0) }
        XCTAssertEqual(a, b)
        // The production order is kept: the cheaper card stays first.
        if case .object(let first)? = a.first {
            XCTAssertEqual(first["card_id"], .string("CORE_EX1_145"))
        } else {
            XCTFail("no rows")
        }
    }

    func testCreatedByIdsAreCanonical() {
        let fake = FakeCard("CFM_630")
        fake.tags = [.cost: 1, .taunt: 1, .atk: 3, .health: 2]
        let first = OracleSerializer.stableCardId(fake.serialize())
        for _ in 0 ..< 5 {
            let again = FakeCard("CFM_630")
            again.tags = [.health: 2, .atk: 3, .taunt: 1, .cost: 1]
            XCTAssertEqual(OracleSerializer.stableCardId(again.serialize()), first)
        }
        XCTAssertTrue(first.hasPrefix("CREATED_BY_{"))
    }

    // MARK: - Settings profile

    func testVolatileProfileIsReadButNeverPersisted() {
        let before = OracleSafety.persistentDomain()
        OracleProfile.apply()
        XCTAssertTrue(Settings.groupCardsByZone)
        XCTAssertFalse(Settings.showTimer)
        XCTAssertFalse(Settings.showPlayerGet)
        XCTAssertTrue(Settings.highlightDiscarded)
        XCTAssertEqual(OracleSafety.changedKeys(before, OracleSafety.persistentDomain()), [])
        // XCTest's own launch arguments survive the merge.
        XCTAssertEqual(UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain).count,
                       savedDomain.merging(OracleProfile.values.map { ($0.0, $0.1) }, uniquingKeysWith: { $1 }).count)
    }

    // MARK: - Debounces

    func testGameStartAndReconnectSkipTheWallClockOffline() {
        let game = Game(hearthstoneRunState: HearthstoneRunState(isRunning: false, isActive: false))
        OfflineReplay.isActive = true
        game.gameStart(at: LogDate(date: Date(timeIntervalSince1970: 1_000)))
        XCTAssertFalse(game.isInMenu)
        game.inMenu()
        XCTAssertTrue(game.isInMenu)
        // Online this second start inside 5 s is dropped and the game stays in the menu.
        game.gameStart(at: LogDate(date: Date(timeIntervalSince1970: 2_000)))
        XCTAssertFalse(game.isInMenu, "gameStart's 5 s debounce still applies offline")
        // Synchronous, twice in a row, and no 0.5 s polling for a game entity that is not there.
        let started = Date()
        game.handleGameReconnect(timestamp: Date())
        game.handleGameReconnect(timestamp: Date())
        XCTAssertLessThan(Date().timeIntervalSince(started), 0.4)
        OfflineReplay.isActive = false
    }

    // MARK: - Replays

    private func replay(_ source: GoldenOracleExporter.SourceGames, variant: String? = nil) throws -> [GoldenOracleExporter.GameEntry] {
        OfflineReplay.isActive = true
        defer { OfflineReplay.isActive = false }
        let ex = exporter()
        ex.preferredLocalName = GoldenOracleExporter.mostFrequentName([source])
        return try source.games.map { try ex.export(source: source, spec: $0, variant: variant, gameSuffix: "") }
    }

    func testTrackerModelsAreWhatTheTrackersAreGiven() throws {
        let source = try fixture("2026-09-19-bug-t10")
        _ = try replay(source)
        let game = core.game
        let model = game.computePlayerTrackerModel()
        let snapshot = game.player.playerTrackerSnapshot(useZoneGroups: Settings.groupCardsByZone)
        XCTAssertEqual(model.cards.map { "\($0.id)x\($0.count)" }, snapshot.cards.map { "\($0.id)x\($0.count)" })
        XCTAssertEqual(model.groups?.deck.count, snapshot.groups?.deck.count)
        XCTAssertEqual(model.deckCount, game.player.deckCount)
        XCTAssertEqual(model.handCount, game.player.handCount)
        let opponent = game.computeOpponentTrackerModel()
        XCTAssertEqual(opponent.cards.map { $0.id }, game.opponent.opponentCardList.map { $0.id })
        XCTAssertEqual(opponent.handCount, game.opponent.handCount)
    }

    func testRewindIsReplayedTwiceAndSelfChecked() throws {
        let entries = try replay(try fixture("2026-10-05-g7-rewind"))
        XCTAssertEqual(entries.count, 1)
        guard let entry = entries.first else { return }
        XCTAssertEqual(entry.output.rewinds.count, 2)
        XCTAssertEqual(entry.output.selfChecks.count, 2)
        for check in entry.output.selfChecks {
            XCTAssertGreaterThan(check.compared, 0)
            XCTAssertEqual(check.mismatches, 0,
                           "rewind self-check #\(check.rewindIndex) mismatched \(check.mismatches)/\(check.compared), first line \(check.firstMismatchLineNo ?? -1)")
        }
        let markers = entry.output.records.filter {
            if case .object(let o) = $0.value, o["kind"] == .string("rewind") { return true }
            return false
        }
        XCTAssertEqual(markers.count, 2)
        XCTAssertTrue(entry.output.completed)
    }

    func testRealAndSyntheticLoadingScreenAgree() throws {
        guard let powerURL = bundle.url(forResource: "2026-12-05-practice-Power", withExtension: "log"),
              let loadingURL = bundle.url(forResource: "2026-12-05-practice-LoadingScreen", withExtension: "log") else {
            XCTFail("LoadingScreenEquivalence fixture 不在测试包里")
            return
        }
        guard let (base, start) = GoldenOracleExporter.sessionStart("Hearthstone_2026_12_05_14_38_36") else {
            XCTFail("bad session name")
            return
        }
        let power = OracleTimeline.read(data: try Data(contentsOf: powerURL), namespace: .power, info: OracleTimeline.power,
                                        prefix: "D ", baseDay: base, sessionStartSeconds: start, sourceFile: "Power.log", readerOrder: 0)
        let loading = OracleTimeline.read(data: try Data(contentsOf: loadingURL), namespace: .loadingScreen,
                                          info: OracleTimeline.loadingScreen, prefix: "D ", baseDay: base,
                                          sessionStartSeconds: start, sourceFile: "LoadingScreen.log", readerOrder: 1)
        let merged = OracleTimeline.merge(power, loading)
        let real = GoldenOracleExporter.SourceGames(slugBase: "lse", sourceType: "fixture", sourcePath: "",
                                                    lines: merged, games: OracleStructure.games(merged, hasLoadingScreen: true),
                                                    decks: [], fixtureDeck: nil)
        let synthetic = GoldenOracleExporter.SourceGames(slugBase: "lse", sourceType: "fixture", sourcePath: "",
                                                         lines: power, games: OracleStructure.games(power, hasLoadingScreen: false),
                                                         decks: [], fixtureDeck: nil)
        XCTAssertEqual(real.games.count, 1)
        XCTAssertEqual(real.games.first?.realLoadingScreen, true)
        XCTAssertEqual(synthetic.games.first?.realLoadingScreen, false)
        let a = try replay(real), b = try replay(synthetic)
        XCTAssertEqual(a.count, 1)
        XCTAssertEqual(b.count, 1)
        guard let ra = a.first, let rb = b.first else { return }
        XCTAssertTrue(ra.output.completed)
        XCTAssertEqual(ra.output.records.count, rb.output.records.count)
        for (x, y) in zip(ra.output.records, rb.output.records) where x.value != y.value {
            XCTFail("real vs synthetic differ at line \(x.lineNo) / \(y.lineNo)")
            break
        }
        XCTAssertEqual(GoldenOracleExporter.jsonl(ra), GoldenOracleExporter.jsonl(rb))
    }

    func testOfflineReplayNeverPersistsAGame() throws {
        let activeDeck = Settings.activeDeck
        let entries = try replay(try fixture("2026-10-01-g3-lost"))
        guard let entry = entries.first else {
            XCTFail("no game")
            return
        }
        XCTAssertTrue(entry.output.completed)
        XCTAssertEqual(entry.output.blockedSyncStats, 0, "syncStats was reached")
        XCTAssertEqual(entry.output.blockedRealmWrites, entry.deckBound ? 1 : 0, "the Realm write was not the one held back")
        XCTAssertEqual(Settings.activeDeck, activeDeck, "Settings.activeDeck was written")
        // The game is followed to its end: turns counted, the loss recorded.
        let summary = entry.output.records.last?.value
        if case .object(let o)? = summary {
            XCTAssertEqual(o["kind"], .string("game_end_summary"))
            XCTAssertEqual(o["result"], .string("LOSS"))
            if case .int(let turns)? = o["turns"] { XCTAssertGreaterThan(turns, 5) } else { XCTFail("no turns") }
        } else {
            XCTFail("no summary")
        }
    }
}
