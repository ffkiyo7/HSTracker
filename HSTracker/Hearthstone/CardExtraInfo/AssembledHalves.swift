//
//  AssembledHalves.swift
//  HSTracker
//
//  Package 6 (W3e, D3): ported from HDT 525e118 CardExtraInfo/AssembledHalves.cs.
//

import Foundation

/// The halves of an assembled card: a trigger (first half) and an effect (second half), each the
/// dbf id of the card the half was taken from, or 0 when the card keeps its own half.
final class AssembledHalves: ICardExtraInfo, Equatable {
    // Card text marks where the trigger half ends and the effect half begins.
    private static let halfSeparator: Character = "&"

    let firstHalfDbfId: Int
    let secondHalfDbfId: Int

    /// D3: the row keeps the base card's name, so no suffix (HDT 980f635 is not ported).
    var cardNameSuffix: String? { nil }

    init(_ firstHalfDbfId: Int, _ secondHalfDbfId: Int) {
        self.firstHalfDbfId = firstHalfDbfId
        self.secondHalfDbfId = secondHalfDbfId
    }

    /// The halves an entity was assembled with, or nil when it is not assembled.
    static func fromEntity(_ entity: Entity) -> AssembledHalves? {
        let first = entity[.craftable_first_half_dbid]
        let second = entity[.craftable_second_half_dbid]
        // 1 marks a choice entity on the Assemble screen, not a finished card.
        if first == 1 || second == 1 || (first <= 1 && second <= 1) {
            return nil
        }
        return AssembledHalves(first > 1 ? first : 0, second > 1 ? second : 0)
    }

    /// The card whose effect (second half) the assembled card has.
    func effectCardId(_ baseCardId: String) -> String {
        guard secondHalfDbfId > 0 else { return baseCardId }
        return Cards.by(dbfId: secondHalfDbfId, collectible: false)?.id ?? baseCardId
    }

    /// The assembled card text: the trigger half's text up to the separator, then the effect
    /// half's text after it. Nil when the text of either half can't be found.
    func assembledText(_ baseCard: Card,
                       lookup: (Int) -> Card? = { Cards.by(dbfId: $0, collectible: false) }) -> String? {
        guard let trigger = Self.halfText(firstHalfDbfId > 0 ? lookup(firstHalfDbfId) : baseCard, 0),
              let effect = Self.halfText(secondHalfDbfId > 0 ? lookup(secondHalfDbfId) : baseCard, 1) else {
            return nil
        }
        // HDT joins the halves with a space. Chinese text ends the trigger with full-width
        // punctuation ("在你的英雄攻击后，"), which needs none.
        let separator = (trigger.last?.isASCII ?? true) ? " " : ""
        return (trigger + separator + effect).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    static func halfText(_ card: Card?, _ half: Int) -> String? {
        guard let parts = card?.formattedText().split(separator: halfSeparator, maxSplits: 1,
                                                       omittingEmptySubsequences: false),
              parts.count == 2 else {
            return nil
        }
        // Card text is broken into lines for the card frame, which don't apply once halves are joined.
        // Chinese text has no spaces between words, so a break between two Chinese characters goes.
        return String(parts[half])
            .replacingOccurrences(of: "(?<=[^\\x00-\\x7F])\\s+(?=[^\\x00-\\x7F])", with: "",
                                  options: .regularExpression)
            .replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression)
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }

    static func == (lhs: AssembledHalves, rhs: AssembledHalves) -> Bool {
        return lhs.firstHalfDbfId == rhs.firstHalfDbfId && lhs.secondHalfDbfId == rhs.secondHalfDbfId
    }

    func copy(with zone: NSZone? = nil) -> Any {
        return AssembledHalves(firstHalfDbfId, secondHalfDbfId)
    }
}
