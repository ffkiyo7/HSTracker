// 跨语言往返的 Swift 一侧（T2-08 §3.3），由 `xtask proto-roundtrip` 用 swiftc 与 Proto.swift 直编：
//   swiftc -swift-version 6 -warnings-as-errors -parse-as-library Proto.swift roundtrip.swift
//
// 1. 校验 Rust 写的 SCHEMA_HASH 与本端相同；
// 2. 逐个解码 Rust 写的 `<kind>__<name>.bin`，对关键用例断言字段值，复编写出 `<kind>__<name>.swift.bin`；
// 3. 构造与 Rust `cases.rs` 里 swift_* 相同的值，编码写出 `swift__<kind>__<name>.bin`。
// 任何失败打印原因并以退出码 1 结束。

import Foundation

struct Failure: Error, CustomStringConvertible {
    let description: String
}

func expect(_ cond: Bool, _ msg: @autoclosure () -> String) throws {
    if !cond { throw Failure(description: msg()) }
}

func readBytes(_ url: URL) throws -> [UInt8] {
    [UInt8](try Data(contentsOf: url))
}

func writeBytes(_ bytes: [UInt8], _ url: URL) throws {
    try Data(bytes).write(to: url)
}

/// 按种类解码再复编。
func reencode(kind: String, _ bytes: [UInt8]) throws -> [UInt8] {
    switch kind {
    case "meta":
        let h = try UInt64(decoding: bytes)
        try expect(h == SCHEMA_HASH, "SCHEMA_HASH 不一致：Rust \(h)，Swift \(SCHEMA_HASH)")
        return h.encoded()
    case "frame":
        var d = SnapshotDecoder()
        let changed = try d.apply(bytes)
        try expect(changed.count == PanelId.allCases.count, "首帧应解码全部面板，实际 \(changed.count)")
        return try encodeSnapshotFrame(version: d.version, generations: d.generations, panels: d.panels)
    case "cardrow": return try CardRow(decoding: bytes).encoded()
    case "cardinfo": return try CardInfo(decoding: bytes).encoded()
    case "coldresp": return try ColdResponse(decoding: bytes).encoded()
    case "coldreq": return try ColdRequest(decoding: bytes).encoded()
    case "input": return try InputEvent(decoding: bytes).encoded()
    case "config": return try EngineConfig(decoding: bytes).encoded()
    default: throw Failure(description: "未知种类 \(kind)")
    }
}

/// 关键字段断言（值与 Rust cases.rs 对应）。
func checkKeyFields(_ dir: URL) throws {
    let v1 = try readBytes(dir.appendingPathComponent("frame__rich_v1.bin"))
    let v2 = try readBytes(dir.appendingPathComponent("frame__rich_v2.bin"))
    var d = SnapshotDecoder()
    try d.apply(v1)
    try expect(d.version == 1, "rich_v1 version \(d.version)")
    guard let pt = d.panels.playerTracker, let hand = d.panels.opponentHand,
          let session = d.panels.sessionState, let alerts = d.panels.syncAlerts else {
        throw Failure(description: "rich_v1 缺面板")
    }
    try expect(pt.counts.deck == Int64.max && pt.counts.hand == Int64.min && pt.counts.hasCoin, "playerTracker.counts")
    guard let groups = pt.groups, let row = groups.deck.first else { throw Failure(description: "playerTracker.groups") }
    try expect(row.count == Int32.min && row.cost == Int32.max && row.zoneStatus == .burned, "边界行 count/cost/zoneStatus")
    try expect(row.extraInfo == .incindius(turnPlayed: Int32.min, counter: UInt16.max), "边界行 extraInfo")
    try expect(row.deckListIndex == Int64.min && row.suffix == "(+65535)", "边界行 deckListIndex/suffix")
    try expect(groups.played.last?.card == .unknown(cardId: "中文卡牌·测试🃏"), "中文卡 id")
    if case .fake(let fake)? = pt.top.first?.card {
        try expect(fake.tags.last == CardTag(tag: UInt32.max, value: Int64.min) && fake.rarity == nil && fake.cost == -3, "占位牌")
    } else {
        throw Failure(description: "top[0] 不是占位牌")
    }
    try expect(hand.cards.count == 2 && hand.cards[0].mark == .shatterCombined, "对手手牌")
    try expect(hand.cards[0].creatorCard == .some(.unknown(cardId: "创造者")) && hand.cards[1].creatorCard == nil, "creatorCard")
    try expect(session.phase == .inGame(mode: .other(name: "冒险模式"), gameType: "GT_RANKED", formatType: "FT_STANDARD"), "会话态")
    try expect(alerts.alerts.count == 5 && alerts.alerts[2] == .logSectionMisconfigured(section: "Power", key: "Verbose"), "同步告警")
    for p in PanelId.allCases {
        try expect(d.generations[p] == 1, "rich_v1 \(p) generation \(String(describing: d.generations[p]))")
    }

    // 第二帧只改了对手手牌：只解码这一个面板，其余沿用。
    let before = d.panels
    let changed = try d.apply(v2)
    try expect(changed == [.opponentHand], "rich_v2 应只解码 opponentHand，实际 \(changed)")
    try expect(d.version == 2 && d.generations[.opponentHand] == 2 && d.generations[.playerTracker] == 1, "rich_v2 version/generation")
    try expect(d.panels.opponentHand?.cards.count == 1 && d.panels.playerTracker == before.playerTracker, "rich_v2 内容")
    // 重复应用同一帧不解码任何面板。
    try expect(try d.apply(v2).isEmpty, "重复帧不应解码面板")

    let info = try CardInfo(decoding: try readBytes(dir.appendingPathComponent("cardinfo__cs2_231.bin")))
    try expect(info.cardId == "CS2_231" && !info.nameZh.isEmpty && !info.nameEn.isEmpty, "CardInfo CS2_231")

    // 畸形输入只抛错、不崩溃。
    var bad = v1
    bad[0] ^= 0xff
    do { _ = try SnapshotHeader.parse(bad); throw Failure(description: "坏魔数没被拒绝") } catch ProtoError.badMagic {}
    bad = v1
    bad[4] ^= 0x01
    do { _ = try SnapshotHeader.parse(bad); throw Failure(description: "错 schema_hash 没被拒绝") } catch ProtoError.schemaMismatch {}
    for cut in [0, 10, 21, 30, v1.count - 1] {
        var fresh = SnapshotDecoder()
        do { try fresh.apply(Array(v1.prefix(cut))); throw Failure(description: "截断到 \(cut) 字节没被拒绝") } catch is ProtoError {}
    }
    do { _ = try Bool(decoding: [2]); throw Failure(description: "非法 bool 没被拒绝") } catch ProtoError.invalidBool(2) {}
    do { _ = try [UInt64](decoding: [0xff, 0xff, 0xff, 0xff, 0]); throw Failure(description: "超大长度没被拒绝") } catch ProtoError.lengthTooLarge {}
    do { _ = try CardRef(decoding: [9]); throw Failure(description: "非法 tag 没被拒绝") } catch ProtoError.invalidTag(type: "CardRef", tag: 9) {}
}

let alternating = TrackerSettings(groupCardsByZone: true, showPlayerGet: false, showOpponentCreated: true,
                                  highlightDiscarded: false, removeCardsFromDeck: true, highlightCardsInHand: false,
                                  clearTrackersEnd: true)

/// 与 Rust `cases::swift_input_events` 一致。
let swiftInputs: [(String, InputEvent)] = [
    ("hover_none", .hover(target: HoverTarget.none)),
    ("hover_card", .hover(target: .card(cardIdx: UInt32.max))),
    ("hover_entity", .hover(target: .entity(entityId: 0))),
    ("settings", .settingsChanged(settings: alternating)),
    ("geometry", .windowGeometry(x: -1920.5, y: 0.0, width: 3840.0, height: Float.greatestFiniteMagnitude,
                                 scale: Float.leastNormalMagnitude)),
    ("process", .hearthstoneProcessState(running: true, frontmost: false)),
    ("deck_override", .manualDeckOverride(deck: DeckDef(
        playerClass: "德鲁伊",
        cards: [DeckCard(cardId: "CS2_231", count: 2), DeckCard(cardId: "", count: UInt32.max)],
        sideboards: [DeckSideboard(ownerCardId: "ETC_080", cards: [DeckCard(cardId: "CS2_231", count: 1)])]))),
    ("deck_override_clear", .manualDeckOverride(deck: nil)),
    ("link_opponent_empty", .linkOpponentDeck(cards: [])),
    ("link_opponent_clear", .linkOpponentDeck(cards: nil)),
    ("mirror_hint", .optionalMirrorHint(key: "opponent_name", value: "对手#1234")),
]

/// 与 Rust `cases::swift_cold_requests` 一致。
let swiftColdRequests: [(String, ColdRequest)] = [
    ("card_info", .cardInfo(cardIdx: 0)),
    ("by_card_id", .cardByCardId(cardId: "CS2_231")),
    ("by_dbf_id", .cardByDbfId(dbfId: UInt32.max)),
]

/// 与 Rust `cases::swift_engine_configs` 一致。
let swiftConfigs: [(String, EngineConfig)] = [
    ("full", EngineConfig(logsRoot: "/Applications/Hearthstone/Logs",
                          logConfigPath: "/Users/测试/Library/Preferences/Blizzard/Hearthstone/log.config",
                          corpusRoot: "/Volumes/GM7/hstracker-corpus", settings: alternating)),
    ("no_corpus", EngineConfig(logsRoot: "", logConfigPath: "", corpusRoot: nil,
                               settings: TrackerSettings(groupCardsByZone: false, showPlayerGet: true,
                                                         showOpponentCreated: false, highlightDiscarded: true,
                                                         removeCardsFromDeck: false, highlightCardsInHand: true,
                                                         clearTrackersEnd: false))),
]

func run(_ dir: URL) throws {
    let names = try FileManager.default.contentsOfDirectory(atPath: dir.path)
        .filter { $0.hasSuffix(".bin") && !$0.hasSuffix(".swift.bin") && !$0.hasPrefix("swift__") }
        .sorted()
    try expect(!names.isEmpty, "\(dir.path) 下没有 Rust 用例")
    for name in names {
        let stem = String(name.dropLast(4))
        guard let sep = stem.range(of: "__") else { throw Failure(description: "文件名 \(name) 缺种类") }
        let kind = String(stem[..<sep.lowerBound])
        do {
            let out = try reencode(kind: kind, try readBytes(dir.appendingPathComponent(name)))
            try writeBytes(out, dir.appendingPathComponent(stem + ".swift.bin"))
        } catch {
            throw Failure(description: "\(name)：\(error)")
        }
    }
    try checkKeyFields(dir)

    try writeBytes(SCHEMA_HASH.encoded(), dir.appendingPathComponent("swift__meta__schema_hash.bin"))
    var made = 0
    func emit(_ kind: String, _ name: String, _ bytes: [UInt8]) throws {
        try writeBytes(bytes, dir.appendingPathComponent("swift__\(kind)__\(name).bin"))
        made += 1
    }
    for (n, v) in swiftInputs { try emit("input", n, v.encoded()) }
    for (n, v) in swiftColdRequests { try emit("coldreq", n, v.encoded()) }
    for (n, v) in swiftConfigs { try emit("config", n, v.encoded()) }
    print("roundtrip.swift：解码并复编 \(names.count) 个 Rust 用例、关键字段与畸形输入断言通过；写出 \(made) 个 Swift 用例")
}

@main
enum Roundtrip {
    static func main() {
        let args = CommandLine.arguments
        guard args.count == 2 else {
            print("用法：proto-roundtrip <golden 目录>")
            exit(2)
        }
        do {
            try run(URL(fileURLWithPath: args[1], isDirectory: true))
        } catch {
            print("roundtrip.swift 失败：\(error)")
            exit(1)
        }
    }
}
