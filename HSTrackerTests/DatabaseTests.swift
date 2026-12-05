//
//  DatabaseTests.swift
//  HSTracker
//
//  Created by Benjamin Michotte on 25/03/17.
//  Copyright © 2017 Benjamin Michotte. All rights reserved.
//

import XCTest
import RealmSwift
@testable import HSTracker

class DatabaseTests: HSTrackerTests {

    static var database: Database!

    override class func setUp() {
        super.setUp()
        database = Database()
        database.loadDatabase(splashscreen: nil, withLanguages: [.enUS])
    }

    override func tearDown() {
        super.tearDown()
    }

    func testFromId() {
        guard let card = Cards.any(byId: "AT_063t") else {
            XCTFail("Dreadscale is nil")
            return
        }

        XCTAssertEqual(card.name, "Dreadscale", "Dreadscale name")
        XCTAssertEqual(card.attack, 4, "Dreadscale attack")
        XCTAssert(card.collectible, "Dreadscale collectible")
        XCTAssertEqual(card.cost, 3, "Dreadscale cost")
        XCTAssertEqual(card.health, 2, "Dreadscale health")
        XCTAssertEqual(card.playerClass, CardClass.hunter, "Dreadscale playerClass")
        XCTAssertEqual(card.race, Race.beast, "Dreadscale race")
        XCTAssertEqual(card.rarity, Rarity.legendary, "Dreadscale rarity")
        XCTAssertEqual(card.type, CardType.minion, "Dreadscale type")
    }

    func testGetFromName() {
        guard let card = Cards.by(englishName: "Baron Geddon") else {
            XCTFail("Baron Geddon is nil")
            return
        }

        XCTAssertEqual(card.id, "CORE_EX1_249", "Baron Geddon")
        XCTAssertEqual(card.attack, 7, "Baron Geddon attack")
        XCTAssert(card.collectible, "Baron Geddon collectible")
        XCTAssertEqual(card.cost, 7, "Baron Geddon cost")
        XCTAssertEqual(card.health, 7, "Baron Geddon health")
        XCTAssertEqual(card.playerClass, CardClass.neutral, "Baron Geddon playerClass")
        XCTAssertEqual(card.race, Race.elemental, "Baron Geddon race")
        XCTAssertEqual(card.rarity, Rarity.legendary, "Baron Geddon rarity")
        XCTAssertEqual(card.type, CardType.minion, "Baron Geddon type")
    }

    func testGetFromNameUncollectible() {
        guard let card = Cards.cards.filter({
            return $0.enName == "Baron Geddon" && !$0.collectible
        }).first else {
            XCTFail("Uncollectible Baron Geddon is nil")
            return
        }

        XCTAssert(card.id.contains("BRMA05"), "Uncollectible Baron Geddon")
        XCTAssertEqual(card.set, CardSet.brm, "Uncollectible Baron Geddon set")
        XCTAssertEqual(card.type, CardType.hero, "Uncollectible Baron Geddon hero")
    }

    func testHeroSkins() {
        guard let alleria = Cards.hero(byId: "HERO_05a") else {
            XCTFail("Alleria is nil")
            return
        }

        XCTAssertEqual(alleria.playerClass, CardClass.hunter, "Alleria")
        XCTAssertEqual(alleria.set, CardSet.hero_skins, "Alleria set")
        XCTAssertEqual(alleria.type, CardType.hero, "Alleria type")

        guard let alleriaPower = Cards.any(byId: "DS1h_292_H1") else {
            XCTFail("Alleria is nil")
            return
        }

        XCTAssertEqual(alleriaPower.name, "Steady Shot", "Alleria power")
        XCTAssertEqual(alleriaPower.type, CardType.hero_power, "Alleria power")
        XCTAssertEqual(alleriaPower.playerClass, CardClass.hunter, "Alleria power playerClass")
    }

    /// Every lookup hands out a `copy()`, which used to drop `enText`.
    func testLookedUpCardsKeepTheirEnglishText() {
        guard let card = Cards.any(byId: "AT_063t") else {
            XCTFail("Dreadscale is nil")
            return
        }
        XCTAssertTrue(card.enText.contains("damage"), "Dreadscale enText")
    }

    // MARK: - Perf P1: no empty write transaction per refresh

    func testHealthyDeckNeedsNoCardCountFix() {
        let deck = Deck()
        deck.cards.append(RealmCard(id: "AT_063t", count: 2))
        deck.cards.append(RealmCard(id: "DS1h_292_H1", count: 30))
        XCTAssertFalse(RealmHelper.needsCardCountFix(deck),
                       "a deck with sane counts must not open a write transaction")
    }

    func testCorruptCardCountIsStillRepaired() {
        guard let realm = try? Realm() else {
            XCTFail("Error accessing Realm database")
            return
        }
        let deck = Deck()
        deck.cards.append(RealmCard(id: "AT_063t", count: 31))
        XCTAssertTrue(RealmHelper.needsCardCountFix(deck))

        try? realm.write { realm.add(deck) }
        RealmHelper.validateCardCounts(deck)

        XCTAssertEqual(deck.cards.first?.count, 1, "a count above 30 is still reset")
        XCTAssertFalse(RealmHelper.needsCardCountFix(deck))
    }

    // MARK: - Card database build 258741

    func testBuild258741AddedAndUpdatedCards() {
        // Added in hsdata 258741 (not present in 255790).
        guard let added = Cards.any(byId: "BE_EVENT_104") else {
            XCTFail("BE_EVENT_104 (The First Corrupted) missing from 258741 card database")
            return
        }
        XCTAssertEqual(added.dbfId, 132666)
        XCTAssertEqual(added.enName, "The First Corrupted")
        XCTAssertTrue(added.collectible)
        XCTAssertEqual(added.cost, 3)
        XCTAssertEqual(added.attack, 2)
        XCTAssertEqual(added.health, 4)
        XCTAssertEqual(added.playerClass, .paladin)
        XCTAssertEqual(added.rarity, .epic)
        XCTAssertEqual(added.type, .minion)
        XCTAssertEqual(added.set, .event)

        // Balance-updated in hsdata 258741: Setesh changed from 7-cost 7/7 (255790) to 6-cost 6/6.
        guard let updated = Cards.any(byId: "BE_557") else {
            XCTFail("BE_557 (Setesh) missing from 258741 card database")
            return
        }
        XCTAssertEqual(updated.dbfId, 129935)
        XCTAssertEqual(updated.enName, "Setesh")
        XCTAssertTrue(updated.collectible)
        XCTAssertEqual(updated.cost, 6)
        XCTAssertEqual(updated.attack, 6)
        XCTAssertEqual(updated.health, 6)
        XCTAssertEqual(updated.playerClass, .warrior)
        XCTAssertEqual(updated.rarity, .legendary)
        XCTAssertEqual(updated.type, .minion)
        XCTAssertEqual(updated.set, .be)
    }
}
