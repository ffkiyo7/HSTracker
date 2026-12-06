//
//  GoldenOracleSerializer.swift
//  HSTrackerTests
//
//  The Golden Oracle's canonical form (docs/tasks/stage1-golden-oracle/golden-oracle-exporter.md §4):
//  every record is an `OracleValue` tree with no floating point case, encoded
//  by `JSONEncoder` with sorted keys. Unordered collections are put in a
//  canonical order here, never by the production code.
//

import Foundation
@testable import HSTracker

/// A JSON value with no floating point case: the oracle writes integers,
/// strings and booleans only.
indirect enum OracleValue: Encodable, Equatable {
    case null
    case bool(Bool)
    case int(Int)
    case string(String)
    case array([OracleValue])
    case object([String: OracleValue])

    func encode(to encoder: Encoder) throws {
        switch self {
        case .null:
            var c = encoder.singleValueContainer()
            try c.encodeNil()
        case .bool(let v):
            var c = encoder.singleValueContainer()
            try c.encode(v)
        case .int(let v):
            var c = encoder.singleValueContainer()
            try c.encode(v)
        case .string(let v):
            var c = encoder.singleValueContainer()
            try c.encode(v)
        case .array(let v):
            var c = encoder.unkeyedContainer()
            for item in v { try c.encode(item) }
        case .object(let v):
            var c = encoder.container(keyedBy: OracleKey.self)
            for (key, value) in v { try c.encode(value, forKey: OracleKey(key)) }
        }
    }

    static func str(_ s: String?) -> OracleValue { s.map { .string($0) } ?? .null }
    static func int(_ i: Int?) -> OracleValue { i.map { .int($0) } ?? .null }

    /// The same object without some keys: what dedupe compares.
    func removing(_ keys: [String]) -> OracleValue {
        guard case .object(var dict) = self else { return self }
        for key in keys { dict.removeValue(forKey: key) }
        return .object(dict)
    }

    func merging(_ other: [String: OracleValue]) -> OracleValue {
        guard case .object(var dict) = self else { return self }
        for (k, v) in other { dict[k] = v }
        return .object(dict)
    }
}

struct OracleKey: CodingKey {
    let stringValue: String
    var intValue: Int? { nil }
    init(_ s: String) { stringValue = s }
    init?(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { return nil }
}

/// Decodes any JSON keeping integers integers: `Bool` is tried before `Int`
/// and `Int` before `Double`, which `JSONDecoder` keeps apart (unlike
/// `JSONSerialization`'s `NSNumber`).
private indirect enum AnyJSON: Codable {
    case null, bool(Bool), int(Int), double(Double), string(String)
    case array([AnyJSON]), object([String: AnyJSON])

    init(from decoder: Decoder) throws {
        if let c = try? decoder.container(keyedBy: OracleKey.self) {
            var dict = [String: AnyJSON]()
            for key in c.allKeys { dict[key.stringValue] = try c.decode(AnyJSON.self, forKey: key) }
            self = .object(dict)
            return
        }
        if var c = try? decoder.unkeyedContainer() {
            var items = [AnyJSON]()
            while !c.isAtEnd { items.append(try c.decode(AnyJSON.self)) }
            self = .array(items)
            return
        }
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null } else if let b = try? c.decode(Bool.self) { self = .bool(b) } else if let i = try? c.decode(Int.self) { self = .int(i) } else if let d = try? c.decode(Double.self) { self = .double(d) } else { self = .string(try c.decode(String.self)) }
    }

    func encode(to encoder: Encoder) throws {
        switch self {
        case .null: var c = encoder.singleValueContainer(); try c.encodeNil()
        case .bool(let v): var c = encoder.singleValueContainer(); try c.encode(v)
        case .int(let v): var c = encoder.singleValueContainer(); try c.encode(v)
        case .double(let v): var c = encoder.singleValueContainer(); try c.encode(v)
        case .string(let v): var c = encoder.singleValueContainer(); try c.encode(v)
        case .array(let v): var c = encoder.unkeyedContainer(); for i in v { try c.encode(i) }
        case .object(let v):
            var c = encoder.container(keyedBy: OracleKey.self)
            for (k, i) in v { try c.encode(i, forKey: OracleKey(k)) }
        }
    }

    /// `FakeCard`'s `tags` is a `[GameTag: Int]`, which `JSONEncoder` writes as a
    /// flat `[key, value, key, value…]` array in hash order: put the pairs in
    /// key order. Recurses into everything else.
    func canonical(key: String? = nil) -> AnyJSON {
        switch self {
        case .array(let items):
            if key == "tags", items.count % 2 == 0, items.allSatisfy({ if case .int = $0 { return true }; return false }) {
                var pairs = [(Int, Int)]()
                var i = 0
                while i < items.count {
                    if case .int(let k) = items[i], case .int(let v) = items[i + 1] { pairs.append((k, v)) }
                    i += 2
                }
                pairs.sort { $0.0 != $1.0 ? $0.0 < $1.0 : $0.1 < $1.1 }
                return .array(pairs.flatMap { [AnyJSON.int($0.0), AnyJSON.int($0.1)] })
            }
            return .array(items.map { $0.canonical() })
        case .object(let dict):
            return .object(dict.reduce(into: [:]) { $0[$1.key] = $1.value.canonical(key: $1.key) })
        default:
            return self
        }
    }
}

enum OracleSerializer {
    static func makeEncoder() -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return encoder
    }

    static func encode(_ value: OracleValue) -> Data {
        // OracleValue has no case JSONEncoder can refuse.
        return (try? makeEncoder().encode(value)) ?? Data()
    }

    /// One JSONL record: compact, UTF-8, non-ASCII unescaped, ending in "\n".
    static func line(_ value: OracleValue) -> Data {
        var data = encode(value)
        data.append(0x0A)
        return data
    }

    // MARK: - card ids

    /// A `CREATED_BY_` id is base64 JSON whose key order (and `tags` order)
    /// changes from run to run: written back as `CREATED_BY_` + the canonical
    /// JSON text, the way `LogFallbackTests.stableCardId` does. Anything else
    /// is returned as is.
    static func stableCardId(_ cardId: String) -> String {
        let prefix = "CREATED_BY_"
        guard cardId.hasPrefix(prefix),
              let data = Data(base64Encoded: String(cardId.dropFirst(prefix.count))),
              let json = try? JSONDecoder().decode(AnyJSON.self, from: data),
              let sorted = try? makeEncoder().encode(json.canonical()),
              let text = String(data: sorted, encoding: .utf8) else {
            return cardId
        }
        return prefix + text
    }

    // MARK: - enums

    static func enumName<T>(_ value: T?) -> OracleValue {
        guard let value else { return .null }
        return .string("\(value)".uppercased())
    }

    static func zoneName(_ raw: Int) -> String {
        return Zone(rawValue: raw).map { "\($0)".uppercased() } ?? "UNKNOWN_\(raw)"
    }

    static func stepName(_ raw: Int) -> String {
        return Step(rawValue: raw).map { "\($0)".uppercased() } ?? "UNKNOWN_\(raw)"
    }

    static func zoneStatusName(_ status: CardZoneStatus) -> String {
        switch status {
        case .none: return "none"
        case .graveyard: return "graveyard"
        case .burned: return "burned"
        }
    }

    static func extraInfo(_ info: (any ICardExtraInfo)?) -> OracleValue {
        guard let info else { return .null }
        if let incindius = info as? IncindiusCounter {
            return .object(["kind": .string("incindius"), "turn_played": .int(incindius.turnPlayed),
                            "counter": .int(incindius.counter)])
        }
        if let halves = info as? AssembledHalves {
            return .object(["kind": .string("assembled"), "first_half_dbf_id": .int(halves.firstHalfDbfId),
                            "second_half_dbf_id": .int(halves.secondHalfDbfId)])
        }
        return .object(["kind": .string(String(describing: type(of: info)))])
    }

    // MARK: - card rows

    static func cardRow(_ card: Card, withDeckListIndex: Bool = false) -> OracleValue {
        var row: [String: OracleValue] = [
            "card_id": .string(stableCardId(card.id)),
            "count": .int(card.count),
            "cost": .int(card.cost),
            "is_created": .bool(card.isCreated),
            "zone_status": .string(zoneStatusName(card.zoneStatus)),
            "was_discarded": .bool(card.wasDiscarded),
            "highlight_in_hand": .bool(card.highlightInHand),
            "jousted": .bool(card.jousted),
            "extra_info": extraInfo(card.extraInfo),
            "suffix": .str(card.extraInfo?.cardNameSuffix)
        ]
        if withDeckListIndex {
            row["deck_list_index"] = .int(card.deckListIndex)
        }
        return .object(row)
    }

    /// The production comparator of `sortCardList(.cost)`.
    static func primaryOrder(_ a: Card, _ b: Card) -> ComparisonResult {
        if a.cost != b.cost { return a.cost < b.cost ? .orderedAscending : .orderedDescending }
        if a.name != b.name { return a.name < b.name ? .orderedAscending : .orderedDescending }
        let s0 = a.extraInfo?.cardNameSuffix ?? "", s1 = b.extraInfo?.cardNameSuffix ?? ""
        if s0 != s1 { return s0 < s1 ? .orderedAscending : .orderedDescending }
        let h0 = a.extraInfo as? AssembledHalves, h1 = b.extraInfo as? AssembledHalves
        let k0 = (h0?.firstHalfDbfId ?? -1, h0?.secondHalfDbfId ?? -1)
        let k1 = (h1?.firstHalfDbfId ?? -1, h1?.secondHalfDbfId ?? -1)
        if k0 != k1 { return k0 < k1 ? .orderedAscending : .orderedDescending }
        return .orderedSame
    }

    /// The canonical tie breaker: only consulted when the production key ties.
    static func secondaryLess(_ a: Card, _ b: Card) -> Bool {
        let k0 = (stableCardId(a.id), a.isCreated ? 1 : 0, a.zoneStatus.rawValue, a.wasDiscarded ? 1 : 0)
        let k1 = (stableCardId(b.id), b.isCreated ? 1 : 0, b.zoneStatus.rawValue, b.wasDiscarded ? 1 : 0)
        if k0 != k1 { return k0 < k1 }
        let t0 = (a.jousted ? 1 : 0, a.count), t1 = (b.jousted ? 1 : 0, b.count)
        return t0 < t1
    }

    /// Keeps the production order and only orders the runs of adjacent rows
    /// the production comparator cannot tell apart.
    static func breakTies(_ cards: [Card]) -> [Card] {
        var result = [Card]()
        result.reserveCapacity(cards.count)
        var i = 0
        while i < cards.count {
            var j = i + 1
            while j < cards.count && primaryOrder(cards[i], cards[j]) == .orderedSame { j += 1 }
            if j - i > 1 {
                result.append(contentsOf: cards[i..<j].sorted(by: secondaryLess))
            } else {
                result.append(cards[i])
            }
            i = j
        }
        return result
    }

    /// For collections that have no production order (a dictionary's values,
    /// a set): production key first, then the canonical one.
    static func canonicalSort(_ cards: [Card]) -> [Card] {
        return cards.sorted { a, b in
            switch primaryOrder(a, b) {
            case .orderedAscending: return true
            case .orderedDescending: return false
            case .orderedSame: return secondaryLess(a, b)
            }
        }
    }

    static func rows(_ cards: [Card], ordered: Bool = true) -> OracleValue {
        let list = ordered ? breakTies(cards) : canonicalSort(cards)
        return .array(list.map { cardRow($0) })
    }

    /// `top` / `bottom` keep their deck position order.
    static func positionalRows(_ cards: [Card]) -> OracleValue {
        return .array(cards.map { cardRow($0, withDeckListIndex: true) })
    }

    static func groups(_ groups: CardZoneGroups?) -> OracleValue {
        guard let groups else { return .null }
        return .object(["deck": rows(groups.deck), "hand": rows(groups.hand), "played": rows(groups.played)])
    }

    static func sideboards(_ sideboards: [Sideboard]) -> OracleValue {
        return .array(sideboards.sorted { $0.ownerCardId < $1.ownerCardId }.map {
            .object(["owner_card_id": .string($0.ownerCardId), "cards": rows($0.cards, ordered: false)])
        })
    }

    // MARK: - pool statistics

    /// `formatMedian` writes "3" or "3.5" (in the card language's culture):
    /// read back as tenths, so no float leaves the oracle.
    static func medianX10(_ text: String?) -> OracleValue {
        guard let text else { return .null }
        let normalized = text.replacingOccurrences(of: ",", with: ".")
        let parts = normalized.split(separator: ".", omittingEmptySubsequences: false)
        guard let whole = Int(parts[0]) else { return .string(text) }
        var tenths = 0
        if parts.count > 1, let first = parts[1].first, let digit = Int(String(first)) {
            tenths = digit
        }
        return .int(whole * 10 + (whole < 0 ? -tenths : tenths))
    }

    static func bars(_ bars: [StatBar]?) -> OracleValue {
        guard let bars else { return .null }
        return .array(bars.map {
            .object(["label": .string($0.label), "count": .int($0.count), "max_count": .int($0.maxCount),
                     "is_median": .bool($0.isMedian)])
        })
    }

    static func poolStatistics(_ stats: PoolStatistics?) -> OracleValue {
        guard let stats else { return .null }
        return .object([
            "median_cost_x10": medianX10(stats.medianCostText),
            "median_attack_x10": medianX10(stats.medianAttackText),
            "median_health_x10": medianX10(stats.medianHealthText),
            "cost_bars": bars(stats.costBars),
            "attack_bars": bars(stats.attackBars),
            "health_bars": bars(stats.healthBars)
        ])
    }

    static func summary(_ summary: [String: String]?) -> OracleValue {
        guard let summary else { return .null }
        return .object(summary.mapValues { .string($0) })
    }
}
