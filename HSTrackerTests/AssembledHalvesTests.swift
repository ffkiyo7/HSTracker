//
//  AssembledHalvesTests.swift
//  HSTracker
//
//  Package 6 (W3e, D3): assembled cards. The first half ports HDT's AssembledEffectCardIdTests
//  (as of 525e118); the suffix test is turned around, since D3 keeps the base card's name.
//

import XCTest

@testable import HSTracker

class AssembledHalvesTests: HSTrackerTests {

    // From a real game: Sandcrafter assembled a Yesterloc whose effect half came from CORE_REV_308
    // ("Battlecry: Summon a random 2-Cost minion").
    private let assembledCardId = "TIME_428"
    private let effectHalfCardId = "CORE_REV_308"
    private let triggerHalfCardId = "CORE_RLK_083"

    // From a real game: Shadow Sculpt assembled a Grimestreet Outfitter, offering Eyemaul and
    // Veteran Warmedic. Each half is its own choice entity, marked by setting the half it does
    // not provide to 1.
    private let target = "CORE_CFM_753"
    private let eyemaul = "BE_349"
    private let warmedic = "CORE_BAR_878"

    private func waitForCard(_ cardId: String, line: UInt = #line) {
        let deadline = Date().addingTimeInterval(60)
        while Cards.any(byId: cardId) == nil && Date() < deadline {
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.05))
        }
        XCTAssertNotNil(Cards.any(byId: cardId), "\(cardId) never showed up in the card database", line: line)
    }

    private func dbfId(_ cardId: String) -> Int {
        waitForCard(cardId)
        return Cards.any(byId: cardId)?.dbfId ?? -1
    }

    private func assembled(_ cardId: String, id: Int = 1, _ firstHalfDbfId: Int, _ secondHalfDbfId: Int) -> Entity {
        let entity = Entity(id: id)
        entity.cardId = cardId
        entity[.craftable_first_half_dbid] = firstHalfDbfId
        entity[.craftable_second_half_dbid] = secondHalfDbfId
        return entity
    }

    private func choice(_ id: Int, _ cardId: String, _ marker: GameTag) -> Entity {
        let entity = Entity(id: id)
        entity.cardId = cardId
        entity[marker] = 1
        return entity
    }

    private var choices: [Entity] {
        [choice(121, eyemaul, .craftable_second_half_dbid),
         choice(122, eyemaul, .craftable_first_half_dbid),
         choice(123, warmedic, .craftable_second_half_dbid),
         choice(124, warmedic, .craftable_first_half_dbid)]
    }

    // MARK: - RelatedCardsManager (HDT AssembledEffectCardIdTests)

    func testResolvesToEffectHalf() {
        let entity = assembled(assembledCardId, dbfId(triggerHalfCardId), dbfId(effectHalfCardId))
        XCTAssertEqual(RelatedCardsManager.getEffectCardId(entity, assembledCardId), effectHalfCardId)
    }

    func testTriggerHalfAloneKeepsOwnCardId() {
        let entity = assembled(assembledCardId, dbfId(triggerHalfCardId), 0)
        XCTAssertEqual(RelatedCardsManager.getEffectCardId(entity, assembledCardId), assembledCardId)
    }

    func testHalfOnOfferOrMissingIsNotACard() {
        for secondHalfDbfId in [0, 1] {
            let entity = assembled(assembledCardId, 0, secondHalfDbfId)
            XCTAssertEqual(RelatedCardsManager.getEffectCardId(entity, assembledCardId), assembledCardId)
        }
    }

    func testMismatchedEntityKeepsHoveredCardId() {
        // Hover entities are found by zone position, so the entity may not be the hovered card.
        let entity = assembled(assembledCardId, 0, dbfId(effectHalfCardId))
        XCTAssertEqual(RelatedCardsManager.getEffectCardId(entity, "EX1_001"), "EX1_001")
    }

    func testNoEntityKeepsHoveredCardId() {
        XCTAssertEqual(RelatedCardsManager.getEffectCardId(nil, assembledCardId), assembledCardId)
    }

    func testFindsChoiceBehindHalfButton() {
        for (choiceIndex, half, expected) in [(0, 1, 121), (0, 2, 122), (1, 1, 123), (1, 2, 124)] {
            XCTAssertEqual(RelatedCardsManager.getAssembleChoice(choices, choiceIndex, half)?.id, expected)
        }
    }

    func testNoChoiceOutsideTheButtons() {
        for (choiceIndex, half) in [(-1, 1), (2, 1), (0, 0), (0, 3)] {
            XCTAssertNil(RelatedCardsManager.getAssembleChoice(choices, choiceIndex, half))
        }
    }

    func testEffectHalfChoiceBringsItsOwnEffect() {
        let targetEntity = assembled(target, id: 120, 0, 0)
        XCTAssertEqual(RelatedCardsManager.getAssembleChoiceEffectCardId(choices[1], targetEntity), eyemaul)
    }

    func testTriggerHalfChoiceKeepsTargetEffect() {
        let targetEntity = assembled(target, id: 120, 0, 0)
        XCTAssertEqual(RelatedCardsManager.getAssembleChoiceEffectCardId(choices[0], targetEntity), target)
    }

    func testTriggerHalfChoiceKeepsAlreadyAssembledTargetEffect() {
        let targetEntity = assembled(target, id: 120, 0, dbfId(effectHalfCardId))
        XCTAssertEqual(RelatedCardsManager.getAssembleChoiceEffectCardId(choices[2], targetEntity), effectHalfCardId)
    }

    // MARK: - AssembledHalves.fromEntity / extraInfo

    func testUnassembledCardHasNoHalves() {
        let entity = Entity(id: 120)
        entity.cardId = target
        XCTAssertNil(AssembledHalves.fromEntity(entity))
        XCTAssertNil(entity.info.extraInfo)
    }

    func testChoiceEntityIsNotAnAssembledCard() {
        for choice in choices {
            XCTAssertNil(AssembledHalves.fromEntity(choice), "1 marks a half still on offer")
        }
    }

    func testBothHalvesAreRead() {
        let halves = AssembledHalves.fromEntity(assembled(target, 11, 22))
        XCTAssertEqual(halves, AssembledHalves(11, 22))
    }

    /// A missing half (0) is the card keeping its own half, not an unassembled card.
    func testAssembledCardIsToldApartByItsHalves() {
        let first = assembled(target, id: 120, 0, 349)
        XCTAssertEqual(first.info.extraInfo as? AssembledHalves, AssembledHalves(0, 349))
        XCTAssertTrue(first.info.extraInfo?.isEqual(to: AssembledHalves(0, 349)) ?? false)
        XCTAssertFalse(first.info.extraInfo?.isEqual(to: AssembledHalves(0, 878)) ?? true)
    }

    func testHalvesFollowTheTags() {
        let entity = assembled(target, 0, 0)
        XCTAssertNil(entity.info.extraInfo)
        entity[.craftable_second_half_dbid] = 349
        XCTAssertEqual(entity.info.extraInfo as? AssembledHalves, AssembledHalves(0, 349),
                       "read when asked for, so a finished Assemble shows up right away")
    }

    func testSetExtraInfoWinsOverHalves() {
        let entity = assembled(target, 0, 349)
        let counter = IncindiusCounter(1)
        entity.info.extraInfo = counter
        XCTAssertTrue((entity.info.extraInfo as? IncindiusCounter) === counter)
    }

    func testEntityCopyKeepsHalvesFromItsTags() {
        let entity = assembled(target, 0, 349)
        let copy: Entity = entity.copy()
        XCTAssertEqual(copy.info.extraInfo as? AssembledHalves, AssembledHalves(0, 349))
        XCTAssertNil(copy.info.storedExtraInfo, "the halves are not frozen into the copy")
    }

    func testAssembledHalvesHaveNoNameSuffix() {
        XCTAssertNil(AssembledHalves(0, 349).cardNameSuffix, "D3: the row keeps the base card's name")
    }

    func testCopyIsEqualAndIndependent() {
        let halves = AssembledHalves(11, 22)
        let copied = halves.copy() as? AssembledHalves
        XCTAssertEqual(copied, halves)
        XCTAssertFalse(copied === halves)
    }

    func testAssembledRelatedCardsComeFromTheEffectHalf() {
        XCTAssertEqual(AssembledHalves(0, dbfId(eyemaul)).effectCardId(target), eyemaul)
        XCTAssertEqual(AssembledHalves(dbfId(eyemaul), 0).effectCardId(target), target)
    }

    // MARK: - assembledText

    private func fakeCard(_ text: String) -> Card {
        let card = Card()
        card.text = text
        return card
    }

    private let base = "<b>Battlecry:</b>&Give a random\nminion in your hand +2/+2."
    private let half = "After your hero attacks,&summon two 2/2 Elementals with <b>Rush</b>."

    func testAssembledTextTakesTheEffectHalf() {
        let text = AssembledHalves(0, 7).assembledText(fakeCard(base)) { $0 == 7 ? self.fakeCard(self.half) : nil }
        XCTAssertEqual(text, "Battlecry: summon two 2/2 Elementals with Rush.")
    }

    func testAssembledTextTakesTheTriggerHalfAndSqueezesWhitespace() {
        let text = AssembledHalves(7, 0).assembledText(fakeCard(base)) { $0 == 7 ? self.fakeCard(self.half) : nil }
        XCTAssertEqual(text, "After your hero attacks, Give a random minion in your hand +2/+2.")
    }

    func testChineseTextGetsNoSpaces() {
        let zh = fakeCard("在你的英雄攻击后，&召唤两个2/2并具有<b>突袭</b>的元素。")
        let zhBase = fakeCard("<b>战吼：</b>&随机使你手牌中的\n一张随从牌获得+2/+2。")
        let text = AssembledHalves(7, 0).assembledText(zhBase) { $0 == 7 ? zh : nil }
        XCTAssertEqual(text, "在你的英雄攻击后，随机使你手牌中的一张随从牌获得+2/+2。")
    }

    func testAssembledTextIsNilWhenAHalfIsMissing() {
        let halves = AssembledHalves(7, 0)
        XCTAssertNil(halves.assembledText(fakeCard(base)) { _ in nil }, "the half's card isn't in the database")
        XCTAssertNil(halves.assembledText(fakeCard(base)) { _ in self.fakeCard("No separator here.") },
                     "a half without the separator")
    }

    // MARK: - Hover

    func testHoverShowsTheAssembledTextOfAMinion() {
        waitForCard(target)
        guard let card = Cards.any(byId: target) else { return XCTFail("no \(target)") }
        XCTAssertNil(TrackerRowCardPreview.request(for: card).assembledText, "not assembled: the render as it is")

        card.extraInfo = AssembledHalves(0, dbfId(eyemaul))
        let request = TrackerRowCardPreview.request(for: card)
        XCTAssertEqual(request.cardId, target, "the base card's render")
        XCTAssertEqual(request.assembledText, AssembledHalves(0, dbfId(eyemaul)).assembledText(card))
        XCTAssertFalse(request.assembledText?.isEmpty ?? true)

        card.type = .spell
        XCTAssertNil(TrackerRowCardPreview.request(for: card).assembledText, "the plate is laid out for minions")
    }

    func testHoverFallsBackToTheRenderWithoutBothHalves() {
        waitForCard(target)
        guard let card = Cards.any(byId: target) else { return XCTFail("no \(target)") }
        card.extraInfo = AssembledHalves(0, 999_999_999)
        XCTAssertNil(TrackerRowCardPreview.request(for: card).assembledText)
    }

    // MARK: - Rows

    private func makeGame() -> Game {
        let game = Game(hearthstoneRunState: HearthstoneRunState(isRunning: false, isActive: false))
        game.player.id = 1
        game.opponent.id = 2
        return game
    }

    private func addDeckMinion(_ game: Game, id: Int, _ firstHalfDbfId: Int, _ secondHalfDbfId: Int) {
        let entity = assembled(target, id: id, firstHalfDbfId, secondHalfDbfId)
        entity[.zone] = Zone.deck.rawValue
        entity[.controller] = 1
        entity[.cardtype] = CardType.minion.rawValue
        game.entities[id] = entity
    }

    func testDifferentAssembliesOfOneCardAreSeparateRows() {
        waitForCard(target)
        let game = makeGame()
        addDeckMinion(game, id: 10, 0, 349)
        addDeckMinion(game, id: 11, 0, 349)
        addDeckMinion(game, id: 12, 0, 878)
        addDeckMinion(game, id: 13, 0, 0)

        let rows = game.player.knownCardsInDeck.filter { $0.id == target }
        XCTAssertEqual(rows.count, 3, "two assemblies and the unassembled copy")
        XCTAssertEqual(rows.first { ($0.extraInfo as? AssembledHalves) == AssembledHalves(0, 349) }?.count, 2)
        XCTAssertEqual(rows.first { ($0.extraInfo as? AssembledHalves) == AssembledHalves(0, 878) }?.count, 1)
        XCTAssertEqual(rows.first { $0.extraInfo == nil }?.count, 1)
        XCTAssertTrue(rows.all { $0.extraInfo?.cardNameSuffix == nil })
    }

    private func row(_ halves: AssembledHalves?) -> TrackerCardRow {
        let card = Card()
        card.id = target
        card.name = "Grimestreet Outfitter"
        card.cost = 2
        card.count = 1
        card.extraInfo = halves
        return TrackerCardRow(id: TrackerCardRowID.matchingAnimatedCardList(card), card: card, highlight: .none)
    }

    func testRowsThatDifferOnlyInTheirAssemblyAreNotEqual() {
        XCTAssertNotEqual(row(AssembledHalves(0, 349)), row(AssembledHalves(0, 878)))
        XCTAssertNotEqual(row(AssembledHalves(0, 349)), row(nil))
        XCTAssertEqual(row(AssembledHalves(0, 349)), row(AssembledHalves(0, 349)))
        XCTAssertNotEqual(RowKey(row(AssembledHalves(0, 349)).card), RowKey(row(AssembledHalves(0, 878)).card))
    }

    func testAssembliesSortStablyWhateverTheInputOrder() {
        let cards = [row(AssembledHalves(0, 878)).card, row(nil).card, row(AssembledHalves(0, 349)).card]
        let expected = [nil, AssembledHalves(0, 349), AssembledHalves(0, 878)]
        for input in [cards, cards.reversed(), [cards[1], cards[2], cards[0]]] {
            XCTAssertEqual(input.sortCardList().map { $0.extraInfo as? AssembledHalves }, expected)
        }
    }
}
