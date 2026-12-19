//! 卡牌特例的逻辑测试（只在测试里编译）。
//!
//! 针对对局语料里没出现过、对账照不到的特例：摆好局面，喂合成日志行，看状态。
//! 期望值都按旧版 Swift 的写法推出来；日志行照真实对局的格式拼，但没有真实对局佐证。

use hs_carddb::{CardIdx, CardType, DbfId, Race, Rarity, SpellSchool, cards as db};
use hs_log::{SessionClock, TimelineLine, lex_power};
use hs_model::{CardMark, EntityCardRef, ExtraInfo, GameTag, LogTime, Mulligan, Step, Zone};
use hs_rules::counters::{CounterId, Counters};

use crate::state::{Entity, GameState, GuessedCardState, PlayerTurn, Side, StoredCard};
use crate::{Engine, InputEvent, MatchInfo, Mode, cards, turn_hooks, views};

const T: &str = "D 10:00:00.0000000 ";
const PTL: &str = "PowerTaskList.DebugPrintPower() - ";
const EFFECT: &str = "EffectCardId=System.Collections.Generic.List`1[System.String] EffectIndex=0";
const YETI: CardIdx = db::CS2_182;

struct Game {
    engine: Engine,
}

impl Game {
    /// 换牌已结束、第 3 回合的对局：我方 1（实体 2），对手 2（实体 3）。
    fn new() -> Self {
        let mut g = Self {
            engine: Engine::new(),
        };
        g.engine.step(InputEvent::Reset);
        g.raw(&format!(
            "{T}GameState.DebugPrintPower() - CREATE_GAME\n\
             {T}GameState.DebugPrintGame() - GameType=GT_RANKED\n\
             {T}GameState.DebugPrintGame() - FormatType=FT_STANDARD\n"
        ));
        g.lines(&[
            "CREATE_GAME",
            "    GameEntity EntityID=1",
            "    Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=2]",
            "        tag=CONTROLLER value=1",
            "        tag=PLAYER_ID value=1",
            "    Player EntityID=3 PlayerID=2 GameAccountId=[hi=1 lo=3]",
            "        tag=CONTROLLER value=2",
            "        tag=PLAYER_ID value=2",
        ]);
        g.engine.step(InputEvent::SyntheticGameStart {
            baseline: Mode::Tournament,
            time: LogTime::default(),
        });
        g.engine.step(InputEvent::MatchInfo(&MatchInfo {
            local_id: 1,
            local_name: "Me#1".to_owned(),
            opponent_id: 2,
            opponent_name: "Opp#2".to_owned(),
        }));
        for id in [2, 3] {
            let done = i64::from(Mulligan::Done.to_u32());
            g.set(id, GameTag::MulliganState, done);
        }
        g.set(1, GameTag::Step, i64::from(Step::MainAction.to_u32()));
        g.set(1, GameTag::Turn, 5);
        g.st().setup_done = true;
        g
    }

    fn st(&mut self) -> &mut GameState {
        &mut self.engine.state
    }

    fn raw(&mut self, text: &str) {
        let clock = SessionClock::without_start();
        for line in lex_power(text.as_bytes(), &clock) {
            let line = TimelineLine::Power(line.expect("词法错误"));
            self.engine.step(InputEvent::Line(&line));
        }
    }

    fn lines<S: AsRef<str>>(&mut self, lines: &[S]) {
        for l in lines {
            self.raw(&format!("{T}{PTL}{}\n", l.as_ref()));
        }
    }

    /// 直接摆一个实体。
    fn put(&mut self, id: u32, card: impl Into<EntityCardRef>, owner: i64, zone: Zone) {
        let mut e = Entity::new(id);
        e.card = card.into();
        e.set_tag(GameTag::Controller, owner);
        e.set_tag(GameTag::Zone, i64::from(zone.to_u32()));
        if let Some(c) = e.card.card() {
            e.set_tag(GameTag::Cardtype, i64::from(c.card_type().to_u32()));
        }
        self.st().entities.insert(e);
    }

    fn hidden(&mut self, id: u32, owner: i64, zone: Zone) {
        self.put(id, EntityCardRef::None, owner, zone);
    }

    fn set(&mut self, id: u32, tag: GameTag, value: i64) {
        self.st()
            .entities
            .get_mut(id)
            .expect("实体")
            .set_tag(tag, value);
    }

    fn e(&self, id: u32) -> &Entity {
        self.engine.state.entities.get(id).expect("实体")
    }

    fn card(&self, id: u32) -> Option<CardIdx> {
        self.e(id).card.known()
    }

    /// 日志里的 `[entityName=… id=… …]`。
    fn bracket(&self, id: u32) -> String {
        let e = self.e(id);
        format!(
            "[entityName=X id={id} zone=PLAY zonePos=0 cardId={} player={}]",
            e.card.log_id().unwrap_or(""),
            e.tag(GameTag::Controller)
        )
    }

    fn start(&mut self, block_type: &str, source: u32, target: u32) {
        self.start_with(block_type, source, target, "TAG_NOT_SET");
    }

    fn start_with(&mut self, block_type: &str, source: u32, target: u32, keyword: &str) {
        let target = match target {
            0 => "0".to_owned(),
            t => self.bracket(t),
        };
        let line = format!(
            "BLOCK_START BlockType={block_type} Entity={} {EFFECT} Target={target} SubOption=-1 TriggerKeyword={keyword}",
            self.bracket(source)
        );
        self.lines(&[line]);
    }

    fn end(&mut self) {
        self.lines(&["BLOCK_END"]);
    }

    /// 日志里新建一个没写卡 id 的实体。
    fn create(&mut self, id: u32, owner: i64, zone: &str) {
        self.create_known(id, "", owner, zone);
    }

    fn create_known(&mut self, id: u32, card: &str, owner: i64, zone: &str) {
        self.lines(&[
            format!(
                "    FULL_ENTITY - Updating [entityName=X id={id} zone={zone} zonePos=0 cardId={card} player={owner}] CardID={card}"
            ),
            format!("        tag=ZONE value={zone}"),
            format!("        tag=CONTROLLER value={owner}"),
        ]);
    }

    fn tag(&mut self, id: u32, tag: GameTag, value: i64) {
        let line = format!(
            "    TAG_CHANGE Entity={} tag={} value={value} ",
            self.bracket(id),
            tag.to_u32()
        );
        self.lines(&[line]);
    }

    fn show(&mut self, id: u32, card: CardIdx) {
        let card = EntityCardRef::from(card);
        let line = format!(
            "    SHOW_ENTITY - Updating Entity={} CardID={}",
            self.bracket(id),
            card.log_id().unwrap()
        );
        self.lines(&[line]);
    }

    /// 放一个块，建 `n` 个隐藏实体，返回它们被猜成的牌。
    fn products(&mut self, block: &str, source: u32, target: u32, n: u32) -> Vec<EntityCardRef> {
        let owner = self.e(source).tag(GameTag::Controller);
        self.start(block, source, target);
        for i in 0..n {
            self.create(900 + i, owner, "DECK");
        }
        self.end();
        (0..n).map(|i| self.e(900 + i).card.clone()).collect()
    }

    fn predicted(&self, side: Side) -> Vec<Option<CardIdx>> {
        let list = &self.engine.state.side(side).predicted_cards;
        list.iter().map(|p| p.card.known()).collect()
    }
}

fn stored(cards: &[CardIdx]) -> Vec<StoredCard> {
    cards.iter().map(|&c| StoredCard::Card(c.into())).collect()
}

fn known(cards: &[CardIdx]) -> Vec<EntityCardRef> {
    cards.iter().map(|&c| c.into()).collect()
}

// ---- 预计产物 ----

#[test]
fn table_products_fill_in_order_and_leave_the_rest_unknown() {
    let mut g = Game::new();
    g.put(40, db::NX2_034, 1, Zone::Play);
    let got = g.products("TRIGGER", 40, 0, 4);
    let mut want = known(&[db::NX2_034t, db::NX2_034t1, db::NX2_034t2]);
    want.push(EntityCardRef::None);
    assert_eq!(got, want);
    assert_eq!(g.e(900).info.guessed_card_state, GuessedCardState::Guessed);
}

#[test]
fn bottom_products_get_negative_deck_indexes() {
    let mut g = Game::new();
    g.put(40, cards::BOOTSTRAP_SUNKENEER, 1, Zone::Play);
    g.put(41, YETI, 2, Zone::Play);
    assert_eq!(g.products("POWER", 40, 41, 1), known(&[YETI]));
    assert_eq!(g.e(900).info.deck_index, -1);
}

#[test]
fn target_copies() {
    for (block, card, n) in [
        ("TRIGGER", cards::FROZEN_CLONE, 2),
        ("TRIGGER", cards::MOORABI, 1),
        ("TRIGGER", cards::PUPPET_THEATRE, 1),
        ("POWER", cards::GANG_UP, 3),
        ("POWER", cards::SATHROVARR, 3),
        ("POWER", cards::MANIC_SOULCASTER, 1),
        ("POWER", cards::TOGWAGGLES_SCHEME, 1),
        ("POWER", cards::SHADOW_HUNTER_VOLJIN, 1),
        ("POWER", cards::CELESTIAL_PROJECTIONIST, 1),
    ] {
        let mut g = Game::new();
        g.put(40, card, 1, Zone::Play);
        g.put(41, YETI, 1, Zone::Play);
        let mut want = vec![EntityCardRef::from(YETI); n];
        want.push(EntityCardRef::None);
        assert_eq!(g.products(block, 40, 41, n as u32 + 1), want, "{card:?}");
    }
}

#[test]
fn created_by_cards_only_know_the_shared_traits() {
    let legendary = (Some(CardType::Minion), Some(Rarity::Legendary), Some(1));
    let elite = (GameTag::Elite, 1);
    let fire = i64::from(SpellSchool::Fire.to_u32());
    let dragon = (GameTag::Cardrace, i64::from(Race::Dragon.to_u32()));
    for (card, count, original, (ty, rarity, cost), tags) in [
        (
            cards::SKY_MOTHER_AVIANA,
            10,
            cards::SKY_MOTHER_AVIANA,
            legendary,
            vec![elite],
        ),
        (
            cards::BLASTEROID,
            5,
            cards::BLASTEROID,
            (Some(CardType::Spell), None, None),
            vec![(GameTag::SpellSchool, fire)],
        ),
        (
            cards::ACADEMIC_ESPIONAGE,
            10,
            cards::ACADEMIC_ESPIONAGE,
            (None, None, Some(1)),
            vec![],
        ),
        (
            cards::AGENCY_ESPIONAGE,
            10,
            cards::AGENCY_ESPIONAGE,
            (None, None, Some(1)),
            vec![],
        ),
        (
            cards::ENTHRALL,
            5,
            cards::DEATHWING_WORLDBREAKER,
            legendary,
            vec![elite, dragon],
        ),
    ] {
        let mut g = Game::new();
        g.put(40, card, 1, Zone::Play);
        let got = g.products("POWER", 40, 0, count + 1);
        assert_eq!(got.last(), Some(&EntityCardRef::None));
        for c in &got[..count as usize] {
            let EntityCardRef::Fake(f) = c else {
                panic!("{card:?}: {c:?}");
            };
            assert_eq!(f.original_card_id, original);
            assert_eq!((f.card_type, f.rarity, f.cost), (ty, rarity, cost));
            let mut want = tags.clone();
            want.sort_by_key(|(t, _)| t.to_u32());
            assert_eq!(f.tags(), want);
        }
    }
}

#[test]
fn copies_of_the_last_played_card() {
    let mut g = Game::new();
    g.put(40, cards::TRADE_PRINCE_GALLYWIX, 1, Zone::Play);
    g.put(41, db::CS2_029, 2, Zone::Graveyard);
    g.st().hooks.last_card_played = 41;
    assert_eq!(
        g.products("TRIGGER", 40, 0, 2),
        known(&[db::CS2_029, cards::GALLYWIXS_COIN])
    );

    g.put(42, cards::DILIGENT_NOTETAKER, 1, Zone::Play);
    assert_eq!(g.products("TRIGGER", 42, 0, 1).len(), 1);
}

#[test]
fn educated_elekk_remembers_and_then_shuffles() {
    let mut g = Game::new();
    g.put(40, cards::EDUCATED_ELEKK, 1, Zone::Play);
    for (id, card) in [(41, db::CS2_029), (42, YETI)] {
        g.put(id, card, 1, Zone::Graveyard);
        g.st().hooks.last_card_played = id;
        g.start("TRIGGER", 40, 0);
        g.end();
    }
    assert_eq!(g.e(40).info.stored_cards, stored(&[db::CS2_029, YETI]));
    g.set(40, GameTag::Zone, i64::from(Zone::Graveyard.to_u32()));
    assert_eq!(g.products("TRIGGER", 40, 0, 2), known(&[db::CS2_029, YETI]));
}

#[test]
fn spirit_of_the_dead_and_keymaster() {
    let mut g = Game::new();
    g.put(40, cards::SPIRIT_OF_THE_DEAD, 1, Zone::Play);
    g.put(41, YETI, 1, Zone::Graveyard);
    g.st().player.dead_minions.push(41);
    assert_eq!(g.products("TRIGGER", 40, 0, 1), known(&[YETI]));

    // 对手的钥匙专家复制我方刚抽到的牌；我方的不走这里。
    for (owner, want) in [(2, known(&[YETI])), (1, vec![EntityCardRef::None])] {
        let mut g = Game::new();
        g.put(40, cards::KEYMASTER_ALABASTER, owner, Zone::Play);
        g.st().player.last_drawn_card = Some(YETI.into());
        assert_eq!(g.products("TRIGGER", 40, 0, 1), want);
    }
}

#[test]
fn spells_cast_around_sivara_are_kept_up_to_three() {
    let mut g = Game::new();
    g.put(40, cards::COMMANDER_SIVARA, 1, Zone::Hand);
    g.put(41, db::CS2_029, 1, Zone::Play);
    g.put(42, YETI, 1, Zone::Play);
    for spell in [41, 42, 41, 41, 41] {
        g.start("PLAY", spell, 0);
        g.start("TRIGGER", 40, 0);
        g.end();
        g.end();
    }
    // 随从不算，满三张不再记。
    assert_eq!(g.e(40).info.stored_cards, stored(&[db::CS2_029; 3]));
}

#[test]
fn shattered_cards_are_predicted_for_their_owner() {
    for (block, card, owner, n, first) in [
        (
            "TRIGGER",
            cards::CTHUN_THE_SHATTERED,
            2,
            4,
            cards::EYE_OF_CTHUN,
        ),
        (
            "TRIGGER",
            cards::DRAGON_SOUL_SHATTERED,
            1,
            6,
            cards::BLACK_ASPECT_ESSENCE,
        ),
        ("POWER", cards::LATORVIUS, 2, 9, cards::BARNABUS),
    ] {
        let mut g = Game::new();
        g.put(40, card, owner, Zone::Play);
        g.start(block, 40, 0);
        g.end();
        let side = if owner == 1 {
            Side::Player
        } else {
            Side::Opponent
        };
        let got = g.predicted(side);
        assert_eq!((got.len(), got[0]), (n, Some(first)));
        assert!(g.engine.state.side(side).predicted_cards[0].is_created);
        assert!(g.predicted(side.other()).is_empty());
    }
}

#[test]
fn hemet_removes_cheap_predictions() {
    let mut g = Game::new();
    for c in [db::CS2_029, YETI] {
        crate::player_events::predict_unique(g.st(), Side::Opponent, c.into(), false);
    }
    // 雪人、火球都是 4 费，留下；幸运币 0 费，去掉。
    crate::player_events::predict_unique(g.st(), Side::Opponent, cards::THE_COIN.into(), false);
    g.put(40, cards::HEMET_JUNGLE_HUNTER, 2, Zone::Play);
    g.start("POWER", 40, 0);
    g.end();
    assert_eq!(g.predicted(Side::Opponent), [Some(db::CS2_029), Some(YETI)]);
}

#[test]
fn astral_vigilant_copies_the_last_draenei_with_keywords() {
    let mut g = Game::new();
    let d = hs_carddb::db();
    let is_draenei = |c: &hs_carddb::Card| c.races().any(|r| r == Race::Draenei);
    let all = || (0..d.len() as u32).map(CardIdx);
    let plain = all()
        .find(|&c| is_draenei(&d.card(c)) && d.card(c).mechanics().next().is_none())
        .unwrap();
    let keyword = all()
        .find(|&c| is_draenei(&d.card(c)) && d.card(c).mechanics().next().is_some())
        .unwrap();
    for (id, card) in [(41, keyword), (42, plain), (43, YETI)] {
        g.put(id, card, 2, Zone::Graveyard);
        g.st().opponent.cards_played_this_match.push(id);
    }
    g.put(40, cards::ASTRAL_VIGILANT, 1, Zone::Play);
    assert_eq!(g.products("POWER", 40, 0, 1), known(&[keyword]));
}

// ---- 快照、复制品 ----

#[test]
fn fizzle_snapshot_of_the_opponents_hand_fills_in_later() {
    let mut g = Game::new();
    g.put(40, cards::PHOTOGRAPHER_FIZZLE, 2, Zone::Play);
    g.hidden(41, 2, Zone::Hand);
    g.put(42, YETI, 2, Zone::Hand);
    g.set(41, GameTag::ZonePosition, 2);
    g.set(42, GameTag::ZonePosition, 1);
    g.hidden(50, 2, Zone::Deck);
    g.start("POWER", 40, 0);
    g.show(50, cards::FIZZLES_SNAPSHOT);
    g.end();
    let want = [StoredCard::Card(YETI.into()), StoredCard::Entity(41)];
    assert_eq!(g.e(50).info.stored_cards, want);
    assert_eq!(g.e(50).info.guessed_card_state, GuessedCardState::Guessed);

    // 41 号后来公开，快照里那一格随之补上。
    g.show(41, db::CS2_029);
    assert_eq!(g.e(50).info.stored_cards, stored(&[YETI, db::CS2_029]));
    assert_eq!(g.products("POWER", 50, 0, 2), known(&[YETI, db::CS2_029]));
}

#[test]
fn fizzle_snapshot_of_our_hand_is_known_at_once() {
    let mut g = Game::new();
    g.put(40, cards::PHOTOGRAPHER_FIZZLE, 1, Zone::Play);
    g.put(41, YETI, 1, Zone::Hand);
    g.hidden(50, 1, Zone::Deck);
    g.start("POWER", 40, 0);
    g.show(50, cards::FIZZLES_SNAPSHOT);
    g.end();
    assert_eq!(g.e(50).info.stored_cards, stored(&[YETI]));
}

#[test]
fn repackaged_box_holds_the_board() {
    let mut g = Game::new();
    g.put(40, cards::REPACKAGE, 2, Zone::Play);
    g.st().hooks.minions_in_play = vec![(YETI.into(), 1), (db::CS2_231.into(), 2)];
    g.hidden(50, 2, Zone::Deck);
    g.start("POWER", 40, 0);
    g.show(50, cards::REPACKAGED_BOX);
    g.end();
    assert_eq!(g.e(50).info.stored_cards, stored(&[YETI, db::CS2_231]));
    assert_eq!(g.products("POWER", 50, 0, 2), known(&[YETI, db::CS2_231]));
}

#[test]
fn triangulate_copies_carry_extra_state() {
    let mut g = Game::new();
    g.put(40, cards::TRIANGULATE, 1, Zone::Play);
    g.hidden(41, 1, Zone::Setaside);
    g.st().entities.get_mut(41).unwrap().info.cost_reduction = 2;
    g.start("POWER", 40, 0);
    g.show(41, YETI);
    for id in 50..54 {
        g.create(id, 1, "DECK");
    }
    g.end();
    for id in 50..53 {
        assert_eq!(g.card(id), Some(YETI));
        assert_eq!(g.e(id).info.cost_reduction, 2);
    }
    assert_eq!(g.card(53), None);
}

#[test]
fn opponents_triangulate_links_the_copies() {
    let mut g = Game::new();
    g.put(40, cards::TRIANGULATE, 2, Zone::Play);
    g.hidden(41, 2, Zone::Setaside);
    g.hidden(30, 2, Zone::Deck);
    g.start("POWER", 40, 0);
    g.show(41, YETI);
    assert!(g.engine.state.hooks.triangulate_played);
    let linked = GameTag::LinkedEntity.to_u32();
    g.lines(&[format!("        tag={linked} value=30")]);
    for id in 50..53 {
        g.create(id, 2, "DECK");
    }
    g.end();
    assert!(!g.engine.state.hooks.triangulate_played);
    for id in 50..53 {
        assert_eq!((g.card(id), g.e(id).info.copy_of), (None, Some(30)));
    }
    // 原件公开，三张复制品一起认出来。
    g.show(30, YETI);
    for id in 50..53 {
        assert_eq!(g.card(id), Some(YETI));
    }
}

#[test]
fn hand_filling_copies_track_the_rightmost_card() {
    // 托林的酒杯：每张都复制最右边那张。
    let mut g = Game::new();
    g.put(40, cards::TOLINS_GOBLET_TOKEN, 2, Zone::Play);
    g.hidden(41, 2, Zone::Hand);
    g.hidden(42, 2, Zone::Hand);
    g.set(41, GameTag::ZonePosition, 1);
    g.set(42, GameTag::ZonePosition, 2);
    g.start("POWER", 40, 0);
    g.create(50, 2, "HAND");
    g.end();
    assert_eq!(g.e(50).info.copy_of, Some(42));

    // 无底玩具箱：施法特效行先到，随后建的那张是复制品。
    let mut g = Game::new();
    g.put(40, cards::BOTTOMLESS_TOY_CHEST, 2, Zone::Play);
    g.hidden(41, 2, Zone::Hand);
    g.start("POWER", 40, 0);
    g.lines(&["    SUB_SPELL_START - SpellPrefabGUID=X:1 Source=40 TargetCount=0"]);
    g.create(50, 2, "HAND");
    g.end();
    assert_eq!(g.e(50).info.copy_of, Some(41));
}

#[test]
fn rangari_scout_copies_the_original_behind_the_discover() {
    let mut g = Game::new();
    g.put(40, cards::RANGARI_SCOUT, 2, Zone::Play);
    g.hidden(41, 2, Zone::Setaside);
    g.set(41, GameTag::CopiedFromEntityId, 30);
    g.st().hooks.last_discover_choice = 41;
    g.start("TRIGGER", 40, 0);
    g.create(50, 2, "HAND");
    g.end();
    assert_eq!(g.e(50).info.copy_of, Some(30));
}

#[test]
fn souleaters_scythe_remembers_three_devoured_minions() {
    let mut g = Game::new();
    g.put(40, cards::SOULEATERS_SCYTHE, 1, Zone::Deck);
    for id in 41..46 {
        g.hidden(id, 1, Zone::Deck);
    }
    g.start("TRIGGER", 40, 0);
    g.show(41, db::CS2_029);
    for id in 42..46 {
        g.show(id, YETI);
    }
    g.end();
    assert_eq!(g.e(40).info.stored_cards, stored(&[YETI; 3]));
}

// ---- 锻造、准备（移植自 `HdtPortTests.swift:130-215`）----

/// 手里一张已锻造的牌（40），它预建的抉择选项（81）在 SETASIDE 里被公开。
fn forge(controller: i64, forged: bool, block: &str) -> Game {
    let mut g = Game::new();
    g.hidden(40, controller, Zone::Hand);
    g.st().entities.get_mut(40).unwrap().info.forged = forged;
    g.hidden(81, controller, Zone::Setaside);
    g.start(block, 40, 0);
    g.start("POWER", 40, 0);
    g.show(81, YETI);
    g
}

#[test]
fn opponent_forge_hides_the_revealed_option() {
    let g = forge(2, true, "DECK_ACTION");
    assert_eq!(g.card(81), Some(YETI));
    assert!(g.e(81).info.hidden, "会泄露手里锻造的是哪张");
    assert!(!forge(1, true, "DECK_ACTION").e(81).info.hidden, "我方的");
    assert!(!forge(2, true, "PLAY").e(81).info.hidden, "不是牌库操作");
    assert!(!forge(2, false, "DECK_ACTION").e(81).info.hidden, "没锻造");
}

#[test]
fn prepared_cards_get_cheaper_each_time() {
    let mut g = Game::new();
    g.hidden(40, 2, Zone::Hand);
    g.st().entities.get_mut(40).unwrap().info.hidden = true;
    g.tag(40, GameTag::PrepareRevealed, 1);
    assert_eq!(g.e(40).info.prepared, 2);
    g.tag(40, GameTag::PrepareRevealed, 2);
    assert_eq!((g.e(40).info.prepared, g.e(40).info.cost_reduction), (3, 5));
    assert_eq!(g.e(40).card_mark(), CardMark::Prepared);
}

// ---- 附加信息（移植自 `AssembledHalvesTests.swift`）----

#[test]
fn assembled_halves_follow_the_tags() {
    let mut g = Game::new();
    g.put(40, db::CORE_CFM_753, 1, Zone::Hand);
    let (first, second) = (
        GameTag::CraftableFirstHalfDbid,
        GameTag::CraftableSecondHalfDbid,
    );
    let halves = |a, b| ExtraInfo::Assembled {
        first_half_dbf_id: DbfId(a),
        second_half_dbf_id: DbfId(b),
    };
    for (a, b, want) in [
        (0, 0, ExtraInfo::None),
        // 1 表示还在待选界面上，不是成品。
        (1, 0, ExtraInfo::None),
        (0, 1, ExtraInfo::None),
        (11, 22, halves(11, 22)),
        // 缺一半 = 保留自己那一半，不等于没拼过。
        (0, 349, halves(0, 349)),
    ] {
        g.tag(40, first, a);
        g.tag(40, second, b);
        assert_eq!(g.e(40).extra_info(), want, "{a} {b}");
    }
    let counter = ExtraInfo::Incindius {
        turn_played: 1,
        counter: 1,
    };
    g.st().entities.get_mut(40).unwrap().info.stored_extra_info = counter;
    assert_eq!(g.e(40).extra_info(), counter, "存着的优先");
}

// ---- 回合与减费 ----

#[test]
fn thaurissan_discounts_the_opponents_hand_at_turn_end() {
    let mut g = Game::new();
    g.put(40, cards::EMPEROR_THAURISSAN, 2, Zone::Play);
    g.put(41, cards::EMPEROR_THAURISSAN_WONDERS, 2, Zone::Play);
    g.put(42, cards::EMPEROR_THAURISSAN, 2, Zone::Play);
    g.set(42, GameTag::Silenced, 1);
    g.hidden(50, 2, Zone::Hand);
    g.put(51, YETI, 1, Zone::Hand);
    let turn = |is_player| PlayerTurn { is_player, turn: 4 };
    turn_hooks::handle_turn_start(g.st(), turn(false));
    assert_eq!(g.e(50).info.cost_reduction, 0, "我方回合结束不触发");
    turn_hooks::handle_turn_start(g.st(), turn(true));
    assert_eq!(g.e(50).info.cost_reduction, 2, "被沉默的不算");
    assert_eq!(g.e(51).info.cost_reduction, 0);

    g.put(43, cards::WIZENED_TRUTHSEEKER, 1, Zone::Play);
    g.start("POWER", 43, 0);
    g.end();
    assert_eq!(g.e(50).info.cost_reduction, 0);
}

#[test]
fn incindius_upgrades_every_eruption_in_the_deck() {
    let mut g = Game::new();
    g.put(40, cards::INCINDIUS, 1, Zone::Play);
    g.put(50, cards::INCINDIUS_ERUPTION, 1, Zone::Deck);
    g.put(51, cards::INCINDIUS_ERUPTION, 2, Zone::Deck);
    for turn in [5, 6] {
        let t = PlayerTurn {
            is_player: false,
            turn,
        };
        turn_hooks::handle_turn_start(g.st(), t);
    }
    let want = ExtraInfo::Incindius {
        turn_played: 4,
        counter: 2,
    };
    assert_eq!(g.e(50).extra_info(), want);
    assert_eq!(g.e(51).extra_info(), ExtraInfo::None);
}

#[test]
fn mother_discounts_by_distance() {
    let mut g = Game::new();
    g.put(40, cards::MOTHER, 2, Zone::Play);
    for (id, pos) in [(50, 1), (51, 3), (52, 8)] {
        g.hidden(id, 2, Zone::Hand);
        g.set(id, GameTag::ZonePosition, pos);
    }
    g.set(40, GameTag::CardTarget, 51);
    turn_hooks::mother(g.st(), 40);
    let got = [50, 51, 52].map(|id| g.e(id).info.cost_reduction);
    assert_eq!(got, [3, 5, 0]);
}

#[test]
fn hero_power_counts_once_per_turn() {
    let mut g = Game::new();
    g.put(40, db::HERO_08bp, 1, Zone::Play);
    g.set(2, GameTag::CurrentPlayer, 1);
    for _ in 0..2 {
        g.start("POWER", 40, 0);
        g.end();
    }
    assert_eq!(g.engine.state.player.hero_power_count, 1);
    g.lines(&["TAG_CHANGE Entity=GameEntity tag=TURN value=7 "]);
    g.start("POWER", 40, 0);
    g.end();
    assert_eq!(g.engine.state.player.hero_power_count, 2);
    assert_eq!(g.engine.state.opponent.hero_power_count, 0);
}

// ---- 牌库位置 ----

/// 我方打出一张探底牌，看到 `ids` 三张（从牌库底往上）。
fn dredge(g: &mut Game, outer: Option<CardIdx>) {
    g.put(40, db::TSC_911, 1, Zone::Play);
    g.set(40, GameTag::Dredge, 1);
    for id in 50..53 {
        g.hidden(id, 1, Zone::Deck);
    }
    if let Some(card) = outer {
        g.put(39, card, 1, Zone::Play);
        g.start("POWER", 39, 0);
    }
    g.start("POWER", 40, 0);
    for i in 0..3 {
        let id = 60 + i;
        g.create_known(id, "CS2_182", 1, "SETASIDE");
        g.tag(id, GameTag::Creator, 40);
        g.tag(id, GameTag::LinkedEntity, i64::from(50 + i));
        g.tag(id, GameTag::CopiedFromEntityId, i64::from(50 + i));
    }
}

#[test]
fn dredge_orders_the_bottom_three_and_moves_the_pick_to_the_top() {
    let mut g = Game::new();
    dredge(&mut g, None);
    let index = |g: &Game| [50, 51, 52].map(|id| g.e(id).info.deck_index);
    assert_eq!(index(&g), [-3, -2, -1]);
    g.show(51, YETI);
    g.end();
    assert_eq!(index(&g), [-3, 4, -1]);

    // 洗牌后位置作废。
    g.lines(&["SHUFFLE_DECK PlayerID=1"]);
    assert_eq!(index(&g), [0, 0, 0]);
}

#[test]
fn dredge_cast_by_another_card_is_not_shown() {
    let mut g = Game::new();
    dredge(&mut g, Some(cards::CONVOKE_THE_SPIRITS));
    for id in 50..53 {
        assert_eq!(g.e(id).info.deck_index, 0);
    }
}

#[test]
fn sphere_of_sapience_places_the_card_it_looked_at() {
    for (chosen, want) in [(60, 1), (61, -1)] {
        let mut g = Game::new();
        g.put(40, cards::SPHERE_OF_SAPIENCE, 1, Zone::Play);
        g.hidden(50, 1, Zone::Deck);
        g.put(60, YETI, 1, Zone::Setaside);
        g.set(60, GameTag::LinkedEntity, 50);
        g.put(61, cards::A_NEW_FATE, 1, Zone::Setaside);
        g.st().hooks.player_ids_by_name = vec![("Me#1".into(), 1), ("Opp#2".into(), 2)];
        let (source, a, b) = (g.bracket(40), g.bracket(60), g.bracket(61));
        let picked = g.bracket(chosen);
        let choices = format!("{T}GameState.DebugPrintEntityChoices() - ");
        let done = format!("{T}GameState.DebugPrintEntitiesChosen() - ");
        g.raw(&format!(
            "{choices}id=3 Player=Me#1 TaskList=9 ChoiceType=GENERAL CountMin=1 CountMax=1\n\
             {choices}  Source={source}\n\
             {choices}  Entities[0]={a}\n\
             {choices}  Entities[1]={b}\n\
             {done}id=3 Player=Me#1 EntitiesCount=1\n\
             {done}  Entities[0]={picked}\n"
        ));
        g.lines(&["TAG_CHANGE Entity=GameEntity tag=TURN value=7 "]);
        assert_eq!(g.e(50).info.deck_index, want);
    }
}

// ---- 不该泄露 / 该认出来的牌 ----

#[test]
fn copies_tell_us_what_the_opponents_card_is() {
    let mut g = Game::new();
    g.put(40, db::CS2_029, 1, Zone::Play);
    g.hidden(50, 2, Zone::Hand);
    g.start("POWER", 40, 0);
    g.put(60, YETI, 1, Zone::Setaside);
    g.tag(60, GameTag::CopiedFromEntityId, 50);
    g.end();
    assert_eq!(g.card(50), Some(YETI));

    // 似曾相识只说明“对手牌组里有这张”，不能认到那张手牌上。
    let mut g = Game::new();
    g.put(40, cards::DEJA_VU, 1, Zone::Play);
    g.hidden(50, 2, Zone::Hand);
    g.start("POWER", 40, 0);
    g.put(60, YETI, 1, Zone::Setaside);
    g.tag(60, GameTag::CopiedFromEntityId, 50);
    g.end();
    assert_eq!(g.card(50), None);
    assert_eq!(g.predicted(Side::Opponent), [Some(YETI)]);
}

#[test]
fn eyes_in_the_sky_reveals_the_linked_card() {
    let mut g = Game::new();
    g.put(40, cards::EYES_IN_THE_SKY, 1, Zone::Play);
    g.hidden(50, 2, Zone::Hand);
    g.put(60, YETI, 1, Zone::Setaside);
    g.start("POWER", 40, 0);
    g.tag(60, GameTag::LinkedEntity, 50);
    g.end();
    assert_eq!(g.card(50), Some(YETI));
    assert_eq!(g.e(50).info.guessed_card_state, GuessedCardState::Guessed);
}

#[test]
fn chameleos_predicts_the_card_it_became() {
    let mut g = Game::new();
    g.put(40, cards::CHAMELEOS, 1, Zone::Hand);
    g.set(40, GameTag::Shifting, 1);
    g.start("TRIGGER", 40, 0);
    // 与旧版一致：上一次变形留下的 `TRANSFORMED_FROM_CARD` 在，才认得出是它。
    g.set(40, GameTag::TransformedFromCard, cards::CHAMELEOS_DBF_ID);
    let line = format!(
        "    CHANGE_ENTITY - Updating Entity={} CardID=CS2_182",
        g.bracket(40)
    );
    g.lines(&[line]);
    g.end();
    assert_eq!(g.predicted(Side::Opponent), [Some(YETI)]);
}

#[test]
fn whizbang_is_noticed_from_the_deck_tag() {
    let mut g = Game::new();
    g.tag(3, GameTag::WhizbangDeckId, 12);
    let st = &g.engine.state;
    assert!(st.opponent.is_playing_whizbang && !st.player.is_playing_whizbang);

    let mut g = Game::new();
    g.hidden(40, 2, Zone::Deck);
    g.show(40, cards::SPLENDIFEROUS_WHIZBANG);
    assert!(g.engine.state.opponent.is_playing_whizbang);
    // 还不知道职业，查不出是哪副套牌。
    assert_eq!(g.engine.state.known_opponent_deck, None);

    // 知道职业时旧版会链接一副张数全为 0 的套牌。
    let mut g = Game::new();
    g.st().opponent.original_class = Some("mage".into());
    g.hidden(40, 2, Zone::Deck);
    g.show(40, cards::SPLENDIFEROUS_WHIZBANG);
    assert_eq!(g.engine.state.known_opponent_deck, Some(Vec::new()));
    // 局末取消链接，只有第一次结算算数。
    crate::lifecycle::game_end(g.st());
    assert_eq!(g.engine.state.known_opponent_deck, None);
    assert!(!g.engine.state.opponent.is_playing_whizbang);
}

/// 回溯只退对局，卡组与设置是用户给的，保持最新。
#[test]
fn a_rewind_keeps_the_linked_deck_and_settings() {
    let mut g = Game::new();
    g.put(70, YETI, 1, Zone::Hand);
    g.lines(&[&format!(
        "BLOCK_START BlockType=PLAY Entity={} {EFFECT} Target=0 SubOption=-1 ",
        g.bracket(70)
    )]);
    let deck = [crate::DeckCard::new("CS2_182", 2)];
    let settings = hs_model::TrackerSettings {
        group_cards_by_zone: false,
        ..Default::default()
    };
    g.engine.step(InputEvent::LinkOpponentDeck(Some(&deck)));
    g.engine.step(InputEvent::SettingsChanged(settings));
    g.set(70, GameTag::Zone, i64::from(Zone::Play.to_u32()));
    g.lines(&[&format!(
        "    BLOCK_START BlockType=POWER Entity=[entityName=X id=90 zone=PLAY zonePos=0 cardId=TIME_000tb player=1] {EFFECT} Target=0 SubOption=-1 "
    )]);
    assert!(g.engine.skipping_rewound_tail(), "触发了回溯");
    assert!(g.e(70).is_in_zone(Zone::Hand));
    let st = &g.engine.state;
    assert_eq!(st.known_opponent_deck.as_deref(), Some(&deck[..]));
    assert_eq!(st.settings, settings);
}

// ---- 计数器（T3-03）的接线 ----

fn count(g: &Game, id: CounterId, side: Side) -> i64 {
    g.engine.state.rules.counters.value(id, side)
}

/// 我方块外召一只野兽（语料外的最短累计路径）。
fn summon_beast(g: &mut Game, id: u32) {
    g.put(id, db::CS2_237, 1, Zone::Setaside);
    g.tag(id, GameTag::Zone, i64::from(Zone::Play.to_u32()));
}

#[test]
fn counters_live_for_one_match() {
    let beasts = |g: &Game| count(g, CounterId::BeastsSummonedThisGame, Side::Player);
    let mut g = Game::new();
    summon_beast(&mut g, 50);
    assert_eq!(beasts(&g), 1);
    // 旧版 `Game.reset()` 不动 `CounterManager`
    g.engine.step(InputEvent::Reset);
    assert_eq!(beasts(&g), 1);
    // 开局重建
    g.engine.step(InputEvent::SyntheticGameStart {
        baseline: Mode::Tournament,
        time: LogTime::default(),
    });
    assert_eq!(g.engine.state.rules.counters, Counters::default());

    // 局末清零（Game.swift:2759）
    let mut g = Game::new();
    summon_beast(&mut g, 50);
    g.tag(50, GameTag::Zone, i64::from(Zone::Graveyard.to_u32()));
    assert_eq!(count(&g, CounterId::MinionsDiedThisGame, Side::Player), 1);
    g.lines(&["TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE "]);
    assert_eq!(g.engine.state.rules.counters, Counters::default());
}

/// 回溯丢弃的那段里累计的数不作数，检查点之前的保留。
#[test]
fn a_rewind_takes_the_counters_back() {
    let mut g = Game::new();
    summon_beast(&mut g, 50);
    g.put(70, YETI, 1, Zone::Hand);
    g.start("PLAY", 70, 0); // 这里存检查点
    g.tag(70, GameTag::Zone, i64::from(Zone::Play.to_u32()));
    summon_beast(&mut g, 51);
    assert_eq!(
        count(&g, CounterId::BeastsSummonedThisGame, Side::Player),
        2
    );
    assert_eq!(count(&g, CounterId::CardsPlayedThisTurn, Side::Player), 1);
    g.put(90, cards::REWIND_TIMELINE_TOKEN, 1, Zone::Play);
    g.start("POWER", 90, 0);
    assert!(g.engine.skipping_rewound_tail(), "触发了回溯");
    assert_eq!(
        count(&g, CounterId::BeastsSummonedThisGame, Side::Player),
        1
    );
    assert_eq!(count(&g, CounterId::CardsPlayedThisTurn, Side::Player), 0);
}

/// 一组抉择：给出 `options`，`task_list` 为空时不写那一段。
fn offer(g: &mut Game, id: u32, player: &str, task_list: &str, source: u32, options: &[u32]) {
    let p = format!("{T}GameState.DebugPrintEntityChoices() - ");
    let mut text = format!(
        "{p}id={id} Player={player} TaskList={task_list} ChoiceType=GENERAL CountMin=1 CountMax=1\n\
         {p}  Source={}\n",
        g.bracket(source)
    );
    for (i, &o) in options.iter().enumerate() {
        text += &format!("{p}  Entities[{i}]={}\n", g.bracket(o));
    }
    g.raw(&text);
}

fn choose(g: &mut Game, id: u32, player: &str, option: u32) {
    let p = format!("{T}GameState.DebugPrintEntitiesChosen() - ");
    let text = format!(
        "{p}id={id} Player={player} EntitiesCount=1\n{p}  Entities[0]={}\n",
        g.bracket(option)
    );
    g.raw(&text);
}

/// 随便一行，让 `ChoicesHandler` 收掉正在读的段落。
fn settle(g: &mut Game) {
    g.lines(&["TAG_CHANGE Entity=GameEntity tag=TURN value=7 "]);
}

/// 给我方的选项算「已知的牌」（BaseCounter.swift:240-247）：带任务表的等那个任务表跑完才算。
#[test]
fn offered_options_make_our_counters_visible() {
    let shown = |g: &Game| {
        let [mine, _] = views::counters(&g.engine.state, None);
        mine[CounterId::AmountHealedThisGame as usize].visible
    };
    for (task_list, player, want) in [
        ("", "Me#1", true),
        ("9", "Me#1", true),
        ("9", "Opp#2", false),
    ] {
        let mut g = Game::new();
        g.st().hooks.player_ids_by_name = vec![("Me#1".into(), 1), ("Opp#2".into(), 2)];
        let owner = if player == "Me#1" { 1 } else { 2 };
        g.put(40, YETI, owner, Zone::Play);
        // 除外区里的选项本身不算已知
        g.put(60, db::DAL_799, owner, Zone::Setaside);
        assert!(!shown(&g));
        offer(&mut g, 3, player, task_list, 40, &[60]);
        settle(&mut g);
        if task_list.is_empty() {
            assert!(shown(&g));
        } else {
            assert!(!shown(&g), "任务表还没跑完");
            g.raw(&format!(
                "{T}PowerProcessor.EndCurrentTaskList() - m_currentTaskList=8\n"
            ));
            assert!(!shown(&g), "不是这个任务表");
            g.raw(&format!(
                "{T}PowerProcessor.EndCurrentTaskList() - m_currentTaskList=9\n"
            ));
        }
        assert_eq!(shown(&g), want, "{player} {task_list:?}");
    }
}

#[test]
fn discovers_are_counted_when_the_choice_is_made() {
    let mut g = Game::new();
    g.st().hooks.player_ids_by_name = vec![("Me#1".into(), 1), ("Opp#2".into(), 2)];
    g.put(40, YETI, 1, Zone::Play);
    g.set(40, GameTag::Discover, 1);
    g.put(41, YETI, 2, Zone::Play);
    g.set(41, GameTag::Discover, 1);
    g.put(60, YETI, 1, Zone::Setaside);
    offer(&mut g, 3, "Me#1", "9", 40, &[60]);
    settle(&mut g);
    let both = |g: &Game| {
        [Side::Player, Side::Opponent].map(|s| count(g, CounterId::DiscoversThisGame, s))
    };
    assert_eq!(both(&g), [0, 0], "只是给出，还没选");
    choose(&mut g, 3, "Me#1", 60);
    settle(&mut g);
    assert_eq!(both(&g), [1, 0]);
    offer(&mut g, 4, "Opp#2", "10", 41, &[60]);
    choose(&mut g, 4, "Opp#2", 60);
    settle(&mut g);
    assert_eq!(both(&g), [1, 1]);
}

/// 对手可能带什么要看职业：引擎存的是小写枚举名，14 种都得认得回来。
#[test]
fn opponent_class_reaches_the_counter_views() {
    use hs_carddb::CardClass;
    let mut g = Game::new();
    for raw in 2..=14 {
        let class = CardClass::from_u32(raw);
        // 与 `lifecycle.rs` 写入时的写法一致
        g.st().opponent.original_class = Some(format!("{class:?}").to_lowercase().into());
        let input = views::counter_input(&g.engine.state, None);
        assert_eq!(input.classes[1], Some(class));
    }

    g.st().opponent.original_class = Some("warlock".into());
    g.put(50, db::TSC_955t, 1, Zone::Hand);
    g.tag(50, GameTag::TagScriptDataNum1, 2);
    g.put(51, db::BOT_283, 2, Zone::Hand);
    g.start("PLAY", 51, 0);
    g.tag(51, GameTag::Zone, i64::from(Zone::Play.to_u32()));
    g.end();
    let pogo = |g: &Game, legal| {
        let [_, theirs] = views::counters(&g.engine.state, legal);
        theirs[CounterId::PogoHopper as usize].clone()
    };
    let legal = std::collections::BTreeSet::from([db::BOT_283]);
    assert!(!pogo(&g, Some(&legal)).visible, "职业对不上");
    g.st().opponent.original_class = Some("rogue".into());
    assert!(pogo(&g, Some(&legal)).visible);
    // 旧版离线时取不到赛制合法性，全当不合法（见 `ViewInput::legal`）
    assert!(!pogo(&g, None).visible);
}

// ---- 打出之后的累计 ----

#[test]
fn scenic_vista_remembers_later_spells() {
    let mut g = Game::new();
    g.put(40, cards::SCENIC_VISTA, 1, Zone::Play);
    g.put(50, db::CS2_029, 1, Zone::Hand);
    g.put(51, YETI, 1, Zone::Hand);
    for id in [50, 51] {
        g.start("PLAY", id, 0);
        g.tag(id, GameTag::Zone, i64::from(Zone::Play.to_u32()));
        g.end();
    }
    assert_eq!(g.e(40).info.stored_cards, stored(&[db::CS2_029]));
    assert_eq!(g.engine.state.player.spells_played, [50]);
    assert_eq!(g.engine.state.player.cards_played_this_match, [50, 51]);
}

#[test]
fn abyssal_curses_grow_for_the_other_side() {
    let mut g = Game::new();
    g.put(40, cards::DRAGGED_BELOW, 1, Zone::Play);
    g.start("POWER", 40, 0);
    g.end();
    assert_eq!(g.engine.state.opponent.abyssal_curse, 1);
    g.put(60, EntityCardRef::None, 2, Zone::Hand);
    g.set(60, GameTag::Creator, 40);
    g.set(60, GameTag::TagScriptDataNum1, 4);
    g.start("POWER", 40, 0);
    g.end();
    assert_eq!(g.engine.state.opponent.abyssal_curse, 4);
    assert_eq!(g.engine.state.player.abyssal_curse, 0);
}

#[test]
fn starship_launch_is_recorded_once_with_its_pieces() {
    let mut g = Game::new();
    let ship = cards::STARSHIPS[0];
    g.put(40, ship, 1, Zone::Play);
    g.put(50, YETI, 1, Zone::Graveyard);
    g.put(51, db::CS2_231, 1, Zone::Graveyard);
    for id in [50, 51] {
        g.tag(id, GameTag::ParentCard, 40);
    }
    g.start("POWER", 40, 0);
    for id in [50, 51] {
        g.tag(id, GameTag::ParentCard, 0);
    }
    g.end();
    let want = known(&[ship, YETI, db::CS2_231]);
    assert_eq!(g.engine.state.player.launched_starships, want);
}

// ---- 旧版判断读错字段，12-12 拍板修正 ----

#[test]
fn secret_trigger_blocks_count_the_secret() {
    for (owner, side) in [(1, Side::Player), (2, Side::Opponent)] {
        let mut g = Game::new();
        g.put(40, db::EX1_287, owner, Zone::Secret);
        g.set(40, GameTag::Secret, 1);
        g.start("TRIGGER", 40, 0);
        g.end();
        assert!(g.st().side(side).secrets_triggered.is_empty());
        g.start_with("TRIGGER", 40, 0, "SECRET");
        g.end();
        assert_eq!(g.st().side(side).secrets_triggered, [40]);
        assert!(g.st().side(side.other()).secrets_triggered.is_empty());
    }
}

#[test]
fn godfreys_atlas_records_the_void_entity() {
    let mut g = Game::new();
    g.put(40, cards::GODFREYS_ATLAS, 2, Zone::Play);
    g.put(41, YETI, 2, Zone::Deck);
    g.start_with("TRIGGER", 40, 0, "TRIGGER_VISUAL");
    g.create(50, 2, "SETASIDE");
    let burned = [
        "    META_DATA - Meta=BURNED_CARD Data=0 InfoCount=1".to_owned(),
        format!("        Info[0] = {}", g.bracket(41)),
    ];
    g.lines(&burned);
    g.end();
    let void = &g.engine.state.opponent.godfrey_cards;
    assert_eq!(void.len(), 1);
    assert_eq!(void[0].new_entity_id, Some(50));
    assert_eq!(void[0].copied_entity_id, Some(41));
}

#[test]
fn start_of_game_blocks_hide_opponent_reveals_after_the_mulligan_step() {
    for (keyword, hidden) in [("TAG_NOT_SET", false), ("START_OF_GAME_KEYWORD", true)] {
        let mut g = Game::new();
        g.put(40, YETI, 2, Zone::Deck);
        g.set(3, GameTag::MulliganState, 0);
        g.start_with("TRIGGER", 40, 0, keyword);
        g.tag(40, GameTag::Revealed, 1);
        g.end();
        let info = &g.e(40).info;
        assert_eq!(
            (info.hidden, info.pending_start_of_game_reveal),
            (hidden, hidden)
        );
    }
}

#[test]
fn unseen_deck_shuffling_forgets_only_our_own_order() {
    for card in [
        cards::SIGHTLESS_WATCHER_CORE,
        cards::SIGHTLESS_WATCHER_LEGACY,
        cards::AMBASSADOR_FAELIN,
    ] {
        for (owner, want) in [(1, 0), (2, 3)] {
            let mut g = Game::new();
            g.put(40, card, owner, Zone::Play);
            g.hidden(50, 1, Zone::Deck);
            g.st().entities.get_mut(50).unwrap().info.deck_index = 3;
            g.start("POWER", 40, 0);
            g.end();
            assert_eq!(g.e(50).info.deck_index, want, "{card:?} {owner}");
        }
    }
}

// ---- 手牌标记 ----

#[test]
fn routine_draws_do_not_mark_the_card() {
    // 雪人不在随仓库带的名单里，滋养在。
    for (source, want) in [
        (YETI, CardMark::DrawnByEntity),
        (db::EX1_164, CardMark::None),
    ] {
        let mut g = Game::new();
        g.put(40, source, 2, Zone::Play);
        g.hidden(50, 2, Zone::Deck);
        g.start("POWER", 40, 0);
        g.tag(50, GameTag::Zone, i64::from(Zone::Hand.to_u32()));
        g.end();
        let hand = views::opponent_hand(&g.engine.state);
        assert_eq!((hand[0].id, hand[0].mark), (50, want));
    }
}

#[test]
fn history_targets_are_public() {
    for meta in ["HISTORY_TARGET", "HISTORY_TARGET_DONT_DUPLICATE_UNTIL_END"] {
        let mut g = Game::new();
        g.put(40, YETI, 2, Zone::Hand);
        g.st().entities.get_mut(40).unwrap().info.hidden = true;
        let info = format!("                Info[0] = {}", g.bracket(40));
        g.lines(&[
            format!("    META_DATA - Meta={meta} Data=0 InfoCount=1"),
            info,
        ]);
        assert!(!g.e(40).info.hidden, "{meta}");
    }
}

// ---- 其余零散特例 ----

#[test]
fn efficient_octo_bot_and_truthseeker() {
    let mut g = Game::new();
    g.put(40, cards::EFFICIENT_OCTO_BOT, 2, Zone::Play);
    g.hidden(50, 2, Zone::Hand);
    g.start("TRIGGER", 40, 0);
    g.end();
    assert_eq!(g.e(50).info.cost_reduction, 1);

    g.put(41, cards::ALDOR_TRUTHSEEKER, 1, Zone::Play);
    g.put(42, cards::ALDOR_ATTENDANT, 1, Zone::Play);
    for id in [41, 42] {
        g.start("POWER", id, 0);
        g.end();
    }
    assert_eq!(g.engine.state.player.libram_reduction, 3);
}

#[test]
fn blackhorn_keeps_the_cards_it_shows_hidden() {
    let mut g = Game::new();
    g.put(40, cards::WARMASTER_BLACKHORN, 2, Zone::Play);
    g.hidden(50, 2, Zone::Deck);
    g.hidden(51, 2, Zone::Deck);
    g.start("POWER", 40, 0);
    g.show(50, YETI);
    g.end();
    assert!(g.e(50).info.hidden);
    g.show(51, YETI);
    assert!(!g.e(51).info.hidden, "块外照常公开");
}

#[test]
fn cards_put_into_our_deck_at_a_known_end() {
    for (source, want) in [
        (cards::OVERPLANNER, 1),
        (cards::KALDOREI_CULTIVATOR, -1),
        (cards::SIR_FINLEY_SEA_GUIDE, 0),
    ] {
        let mut g = Game::new();
        g.put(40, source, 1, Zone::Play);
        g.put(50, YETI, 1, Zone::Setaside);
        g.start("POWER", 40, 0);
        g.tag(50, GameTag::Zone, i64::from(Zone::Deck.to_u32()));
        g.end();
        assert_eq!(g.e(50).info.deck_index, want, "{source:?}");
    }

    // 芬利爵士：整手牌放到牌库底。
    let mut g = Game::new();
    g.put(40, cards::SIR_FINLEY_SEA_GUIDE, 1, Zone::Play);
    g.put(50, YETI, 1, Zone::Hand);
    g.put(51, YETI, 1, Zone::Hand);
    g.start("POWER", 40, 0);
    for id in [50, 51] {
        g.tag(id, GameTag::Zone, i64::from(Zone::Deck.to_u32()));
    }
    g.end();
    assert_eq!([50, 51].map(|id| g.e(id).info.deck_index), [-1, -2]);
}

#[test]
fn maestra_gives_away_a_disguised_rogue() {
    let mut g = Game::new();
    let disguise = hs_carddb::db().card(cards::MAESTRA_DISGUISE).dbf_id();
    g.put(40, cards::VALEERA_SANGUINAR, 2, Zone::Setaside);
    g.set(40, GameTag::CreatorDbid, i64::from(disguise.0));
    g.tag(40, GameTag::Zone, i64::from(Zone::Play.to_u32()));
    assert_eq!(
        g.predicted(Side::Opponent),
        [Some(cards::MAESTRA_OF_THE_MASQUERADE)]
    );
    let hero = &g.engine.state.opponent.hero_card;
    assert!(hero.is(cards::VALEERA_SANGUINAR));
}

#[test]
fn beatrix_fills_in_the_cards_she_shuffled_before_the_mulligan() {
    let mut g = Game::new();
    g.put(40, cards::COMMANDER_BEATRIX, 2, Zone::Deck);
    g.set(1, GameTag::Step, i64::from(Step::BeginFirst.to_u32()));
    g.start("TRIGGER", 40, 0);
    g.create(50, 2, "DECK");
    g.create(51, 2, "DECK");
    g.put(60, YETI, 2, Zone::Deck);
    let info = format!("                Info[0] = {}", g.bracket(60));
    g.lines(&[
        "    META_DATA - Meta=HISTORY_TARGET Data=0 InfoCount=1".to_owned(),
        info,
    ]);
    g.end();
    assert_eq!([50, 51].map(|id| g.card(id)), [Some(YETI); 2]);
}

#[test]
fn tourist_cards_removed_from_the_game_are_in_the_opponents_deck() {
    for (owner, want) in [(2, vec![Some(YETI)]), (1, vec![])] {
        let mut g = Game::new();
        g.put(40, cards::TOURIST_VFX_ENCHANTMENT, owner, Zone::Play);
        g.start("TRIGGER", 40, 0);
        g.create_known(50, "CS2_182", owner, "REMOVEDFROMGAME");
        g.end();
        assert_eq!(g.predicted(Side::Opponent), want);
    }
}

#[test]
fn togwaggle_hides_swapped_cards_again() {
    let mut g = Game::new();
    g.put(40, cards::KING_TOGWAGGLE, 2, Zone::Play);
    g.put(50, YETI, 2, Zone::Deck);
    g.start("POWER", 40, 0);
    let line = format!(
        "    HIDE_ENTITY - Entity={} tag=ZONE value=DECK",
        g.bracket(50)
    );
    g.lines(&[line]);
    g.end();
    assert!(g.e(50).info.hidden);
}

#[test]
fn burnt_up_hands_forget_the_old_card_except_the_coin() {
    let mut g = Game::new();
    g.put(50, YETI, 2, Zone::Hand);
    g.put(51, cards::THE_COIN, 2, Zone::Hand);
    for id in [50, 51] {
        g.tag(id, GameTag::Immolatestage, 3);
        assert!(g.card(id).is_some());
        g.tag(id, GameTag::Immolatestage, 4);
    }
    assert_eq!((g.card(50), g.card(51)), (None, Some(cards::THE_COIN)));
}

#[test]
fn countered_cards_leave_the_played_lists() {
    let mut g = Game::new();
    g.put(50, db::CS2_029, 1, Zone::Hand);
    g.start("PLAY", 50, 0);
    g.tag(50, GameTag::Zone, i64::from(Zone::Play.to_u32()));
    assert_eq!(g.engine.state.player.spells_played, [50]);
    g.tag(50, GameTag::CantPlay, 1);
    g.end();
    let p = &g.engine.state.player;
    assert!(p.spells_played.is_empty() && p.cards_played_this_match.is_empty());
}

#[test]
fn slime_em_stores_the_board_in_each_ectoplasm() {
    let mut g = Game::new();
    g.put(40, cards::SLIME_EM, 1, Zone::Play);
    g.put(41, db::CS2_231, 2, Zone::Play);
    g.put(42, YETI, 2, Zone::Play);
    g.start("POWER", 40, 0);
    g.hidden(50, 2, Zone::Setaside);
    g.tag(50, GameTag::DisplayedCreator, 40);
    g.end();
    assert_eq!(g.card(50), Some(cards::ECTOPLASM));
    assert_eq!(g.e(50).info.stored_cards, stored(&[YETI, db::CS2_231]));
}

#[test]
fn azalina_is_remembered_by_controller() {
    let mut g = Game::new();
    g.put(40, cards::AZALINA_SOULSEVER, 2, Zone::Deck);
    g.hidden(50, 2, Zone::Deck);
    g.tag(50, GameTag::DisplayedCreator, 40);
    let copied = &g.engine.state.hooks.controllers_with_deck_copied_from_enemy;
    assert!(copied.iter().eq([&2]));
}

// ---- 奥秘推导（T3-04）的接线 ----
//
// 排除条件在 `hs-rules/tests/secrets/logic.rs`；这里验证旧版每个调用点都接上了、时刻没错。

use hs_model::TagClass;
use hs_rules::secrets::{SecretId, SecretSet};

const MY_HERO: u32 = 4;
const OPP_HERO: u32 = 5;
const SECRET: u32 = 60;

impl Game {
    /// 我方回合，双方英雄在场，对手已经从手里挂上一个没亮明的 `class` 奥秘。
    fn facing(class: TagClass) -> Self {
        let mut g = Self::new();
        for (id, owner) in [(MY_HERO, 1), (OPP_HERO, 2)] {
            g.put(id, db::HERO_08, owner, Zone::Play);
            g.set(id, GameTag::Health, 30);
        }
        g.set(2, GameTag::CurrentPlayer, 1);
        g.hang(SECRET, class);
        g
    }

    fn hang(&mut self, id: u32, class: TagClass) {
        self.hidden(id, 2, Zone::Hand);
        self.set(id, GameTag::Secret, 1);
        self.set(id, GameTag::Class, i64::from(class.to_u32()));
        self.zone(id, Zone::Secret);
    }

    fn zone(&mut self, id: u32, zone: Zone) {
        self.tag(id, GameTag::Zone, i64::from(zone.to_u32()));
    }

    /// 场上的随从。
    fn minion(&mut self, id: u32, owner: i64) {
        self.put(id, YETI, owner, Zone::Play);
        self.set(id, GameTag::Health, 5);
    }

    /// 我方从手里打出一张牌。
    fn play_card(&mut self, id: u32, card: CardIdx) {
        self.put(id, card, 1, Zone::Hand);
        self.start("PLAY", id, 0);
        self.zone(id, Zone::Play);
        self.end();
    }

    fn candidates(&self, id: u32) -> Option<SecretSet> {
        let active = self.engine.state.rules.secrets.active();
        active
            .iter()
            .find(|s| s.entity == id)
            .map(|s| s.candidates())
    }

    /// 那个奥秘还有没有可能是 `s`。
    fn maybe(&self, s: SecretId) -> bool {
        self.candidates(SECRET).expect("奥秘还在").contains(s)
    }

    /// 最外层区块结束：驱动方接着送一次 `DrainDeferred`。
    fn close(&mut self) {
        self.end();
        assert!(!self.engine.state.in_block());
        self.drain();
    }

    fn drain(&mut self) {
        self.engine.step(InputEvent::DrainDeferred);
    }

    /// 轮到某一方：英雄的 `NUM_TURNS_IN_PLAY` 先变，回合队列在块结束时排空。
    fn next_turn(&mut self, turn: i64, mine: bool) {
        self.set(1, GameTag::Turn, turn);
        self.set(2, GameTag::CurrentPlayer, i64::from(mine));
        self.set(3, GameTag::CurrentPlayer, i64::from(!mine));
        let hero = if mine { MY_HERO } else { OPP_HERO };
        self.start("TRIGGER", hero, 0);
        self.tag(hero, GameTag::NumTurnsInPlay, turn);
        self.close();
    }
}

#[test]
fn secrets_come_and_go_with_their_zone() {
    let mut g = Game::facing(TagClass::Mage);
    let all = SecretSet::of_class(TagClass::Mage);
    assert_eq!(g.candidates(SECRET), Some(all));
    // 造出来的（直接建在奥秘区）、从牌库挂上的（Game.swift:4162）
    g.hidden(61, 2, Zone::Deck);
    g.set(61, GameTag::Secret, 1);
    g.set(61, GameTag::Class, i64::from(TagClass::Rogue.to_u32()));
    g.zone(61, Zone::Secret);
    assert_eq!(g.candidates(61), Some(SecretSet::of_class(TagClass::Rogue)));
    // 亮明后进坟场（TagChangeActions.swift:1260）
    g.hang(62, TagClass::Mage);
    g.show(SECRET, db::EX1_295);
    g.zone(SECRET, Zone::Graveyard);
    assert_eq!(g.candidates(SECRET), None);
    assert!(!g.candidates(62).unwrap().contains(SecretId::IceBlock));
    // 移到搁置区（:1269 → Game.swift:4277）
    g.zone(62, Zone::Setaside);
    assert_eq!(g.candidates(62), None);
    // 我方的奥秘不管
    g.put(63, db::EX1_295, 1, Zone::Hand);
    g.set(63, GameTag::Secret, 1);
    g.set(63, GameTag::Class, i64::from(TagClass::Mage.to_u32()));
    g.zone(63, Zone::Secret);
    assert_eq!(g.candidates(63), None);
}

/// Game.swift:4149-4163：`CLASS` 认不得时退回对手的职业；都没有就不加。
#[test]
fn a_secret_without_a_known_class_needs_the_opponents() {
    for (class, added) in [(None, false), (Some("mage"), true)] {
        let mut g = Game::new();
        g.st().opponent.original_class = class.map(Into::into);
        g.hidden(SECRET, 2, Zone::Hand);
        g.set(SECRET, GameTag::Secret, 1);
        // 12（中立）在 `TagClass` 里有，999 没有
        g.set(SECRET, GameTag::Class, 999);
        g.zone(SECRET, Zone::Secret);
        assert_eq!(g.candidates(SECRET), None, "职业不认得，Secret 建不起来");
        let mage = i64::from(TagClass::Mage.to_u32());
        g.set(SECRET, GameTag::Class, mage);
        g.put(61, EntityCardRef::None, 1, Zone::Secret);
        g.set(61, GameTag::Secret, 1);
        g.set(61, GameTag::Class, mage);
        // 偷走我方的奥秘（Game.swift:4010-4019）只看对手的职业
        g.tag(61, GameTag::Controller, 2);
        assert_eq!(g.candidates(61).is_some(), added);
        // 我方偷走对手的（:4313）
        g.tag(61, GameTag::Controller, 1);
        assert_eq!(g.candidates(61), None);
    }
}

/// 触发块一开始就移除，并记作「刚触发过」（Game.swift:4281-4286、Player.swift:1233）。
#[test]
fn a_secret_trigger_block_removes_it() {
    let mut g = Game::facing(TagClass::Mage);
    g.hang(61, TagClass::Mage);
    g.show(SECRET, db::MAW_006);
    g.start_with("TRIGGER", SECRET, 0, "SECRET");
    assert_eq!(g.candidates(SECRET), None);
    assert!(!g.candidates(61).unwrap().contains(SecretId::Objection));
    g.end();
    // 之后进坟场再移除一次，什么也不多做
    let before = g.engine.state.rules.secrets.clone();
    g.zone(SECRET, Zone::Graveyard);
    assert_eq!(g.engine.state.rules.secrets, before);
}

/// 打出的随从死于刚触发的奥秘：其余同类恢复（Game.swift:4390、:4394）。
#[test]
fn a_minion_killed_by_a_secret_restores_the_others() {
    let run = |secret: CardIdx| {
        let mut g = Game::facing(TagClass::Mage);
        g.hang(61, TagClass::Mage);
        g.play_card(50, YETI);
        assert!(!g.maybe(SecretId::MirrorEntity) && !g.maybe(SecretId::Objection));
        g.show(61, secret);
        g.start_with("TRIGGER", 61, 0, "SECRET");
        g.zone(50, Zone::Graveyard);
        g.end();
        (
            g.maybe(SecretId::MirrorEntity),
            g.maybe(SecretId::FrozenClone),
        )
    };
    // 爆炸符文触发：镜像实体恢复；寒冰克隆没存过，不恢复（照抄）
    assert_eq!(run(db::LOOT_101), (true, false));
    // 触发的不是「打出随从」类
    assert_eq!(run(db::EX1_289), (false, false));
}

#[test]
fn our_plays_reach_the_secrets() {
    // 法术（:3381）
    let mut g = Game::facing(TagClass::Mage);
    g.play_card(50, db::CS2_029);
    assert!(!g.maybe(SecretId::Counterspell) && g.maybe(SecretId::MirrorEntity));
    // 从手里挂奥秘 / 任务也算打牌（:3420）
    let mut g = Game::facing(TagClass::Mage);
    g.put(50, db::EX1_295, 1, Zone::Hand);
    g.set(50, GameTag::Secret, 1);
    g.zone(50, Zone::Secret);
    assert!(!g.maybe(SecretId::Counterspell));
    // 不是打出来的（召唤）不算
    let mut g = Game::facing(TagClass::Mage);
    g.put(50, YETI, 1, Zone::Deck);
    g.start("POWER", MY_HERO, 0);
    g.zone(50, Zone::Play);
    g.end();
    assert!(g.maybe(SecretId::MirrorEntity));
    // 对手打牌不算
    g.put(51, db::CS2_029, 2, Zone::Hand);
    g.start("PLAY", 51, 0);
    g.zone(51, Zone::Play);
    g.end();
    assert!(g.maybe(SecretId::Counterspell));
}

/// 欢乐作弊施放法术时当前区块是它（Game.swift:3379 的 `parentCardId`）。
#[test]
fn spells_cast_inside_sparkjoy_cheat_are_ignored() {
    for (source, ignored) in [(db::YOP_016, true), (YETI, false)] {
        let mut g = Game::facing(TagClass::Mage);
        g.put(40, source, 1, Zone::Play);
        g.put(50, db::CS2_029, 1, Zone::Hand);
        g.start("PLAY", 40, 0);
        g.zone(50, Zone::Play);
        g.end();
        assert_eq!(g.maybe(SecretId::Counterspell), ignored);
    }
}

/// TagChangeActions.swift:1345-1357：磁力随从贴到右边的机械上，不算打出随从。
#[test]
fn magnetic_attachments_are_not_minions_played() {
    for (neighbour, position, counted) in [
        (db::GVG_082, 2, false),
        (YETI, 2, true),
        (db::GVG_082, 3, true),
    ] {
        let mut g = Game::facing(TagClass::Mage);
        g.put(40, neighbour, 1, Zone::Play);
        g.set(40, GameTag::ZonePosition, position);
        g.put(50, db::BOT_312, 1, Zone::Hand);
        g.set(50, GameTag::Modular, 1);
        g.set(50, GameTag::ZonePosition, 1);
        g.start("PLAY", 50, 0);
        g.zone(50, Zone::Play);
        g.end();
        assert_eq!(
            !g.maybe(SecretId::Objection),
            counted,
            "{neighbour:?} {position}"
        );
    }
}

/// `ATTACKING` 与 `DEFENDING` 到齐才算一次攻击，先后不论；只看我方攻、对手守（Game.swift:4355-4374）。
#[test]
fn attacks_need_both_tags() {
    for attacker_first in [true, false] {
        let mut g = Game::facing(TagClass::Mage);
        g.minion(40, 1);
        g.start("ATTACK", 40, OPP_HERO);
        let mut steps = [(40, GameTag::Attacking), (OPP_HERO, GameTag::Defending)];
        if !attacker_first {
            steps.reverse();
        }
        g.tag(steps[0].0, steps[0].1, 1);
        assert!(g.maybe(SecretId::IceBarrier));
        g.tag(steps[1].0, steps[1].1, 1);
        assert!(!g.maybe(SecretId::IceBarrier));
    }
    // 攻击者的标签已经撤掉
    let mut g = Game::facing(TagClass::Mage);
    g.minion(40, 1);
    g.tag(40, GameTag::Attacking, 1);
    g.tag(40, GameTag::Attacking, 0);
    g.tag(OPP_HERO, GameTag::Defending, 1);
    assert!(g.maybe(SecretId::IceBarrier));
    // 对手攻我方
    let mut g = Game::facing(TagClass::Mage);
    g.minion(40, 2);
    g.tag(40, GameTag::Attacking, 1);
    g.tag(MY_HERO, GameTag::Defending, 1);
    assert!(g.maybe(SecretId::IceBarrier) && g.maybe(SecretId::MysticMisdirection));
}

/// 照抄：`PROPOSED_*` 记进了没人读的字段，快速战斗在真实日志流里从不生效（Game.swift:1450、
/// TagChangeActions.swift:604）。哪天修好，这条会红。
#[test]
fn fast_combat_never_runs_from_the_log() {
    let mut g = Game::facing(TagClass::Hunter);
    g.hang(61, TagClass::Mage);
    g.minion(40, 1);
    g.tag(1, GameTag::ProposedAttacker, 40);
    g.tag(1, GameTag::ProposedDefender, i64::from(OPP_HERO));
    g.show(SECRET, db::EX1_611);
    g.start_with("TRIGGER", SECRET, 0, "SECRET");
    g.end();
    assert_eq!(g.candidates(SECRET), None);
    assert_eq!(g.candidates(61), Some(SecretSet::of_class(TagClass::Mage)));
}

#[test]
fn hero_power_draws_and_mana_reach_the_secrets() {
    let mut g = Game::facing(TagClass::Hunter);
    g.put(40, db::HERO_08bp, 1, Zone::Play);
    g.start("POWER", 40, 0);
    g.end();
    assert!(!g.maybe(SecretId::DartTrap));

    // 抽第二张（:3930）：标签先变，再换区
    let mut g = Game::facing(TagClass::Rogue);
    for (id, drawn, still) in [(50, 0, true), (51, 1, false)] {
        g.set(2, GameTag::NumCardsDrawnThisTurn, drawn);
        g.put(id, YETI, 1, Zone::Deck);
        g.zone(id, Zone::Hand);
        assert_eq!(g.maybe(SecretId::Shenanigans), still);
    }
    // 对手抽牌不算
    let mut g = Game::facing(TagClass::Rogue);
    g.set(2, GameTag::NumCardsDrawnThisTurn, 1);
    g.hidden(50, 2, Zone::Deck);
    g.zone(50, Zone::Hand);
    assert!(g.maybe(SecretId::Shenanigans));

    // 剩余法力（TagChangeActions.swift:227-235）：含临时法力，只看我方
    let mut g = Game::facing(TagClass::Rogue);
    g.set(2, GameTag::Resources, 3);
    g.set(2, GameTag::TempResources, 1);
    g.set(3, GameTag::Resources, 3);
    g.tag(3, GameTag::ResourcesUsed, 3);
    g.tag(2, GameTag::ResourcesUsed, 3);
    assert!(g.maybe(SecretId::DoubleCross), "还剩 1");
    g.tag(2, GameTag::ResourcesUsed, 4);
    assert!(!g.maybe(SecretId::DoubleCross));
}

/// 我方回合收尾时没有剩余法力（TagChangeActions.swift:575-585）。
#[test]
fn unspent_mana_at_cleanup() {
    for (used, mine, kept) in [(3, true, false), (2, true, true), (3, false, true)] {
        let mut g = Game::facing(TagClass::Hunter);
        g.set(2, GameTag::CurrentPlayer, i64::from(mine));
        g.set(2, GameTag::Resources, 3);
        g.set(2, GameTag::ResourcesUsed, used);
        g.lines(&["TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_END "]);
        assert!(g.maybe(SecretId::HiddenMeaning));
        g.lines(&["TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_CLEANUP "]);
        assert_eq!(g.maybe(SecretId::HiddenMeaning), kept, "{used} {mine}");
    }
}

/// 伤害立刻算，清算推到最外层区块结束；伤害是标签的增量（TagChangeActions.swift:917-930）。
#[test]
fn damage_is_tallied_now_and_reckoning_waits() {
    let hit = |g: &mut Game, target: u32, total: i64| {
        g.set(target, GameTag::LastAffectedBy, 40);
        g.tag(target, GameTag::Damage, total);
    };
    let mut g = Game::facing(TagClass::Paladin);
    g.minion(40, 1);
    g.minion(41, 2);
    g.set(41, GameTag::Damage, 2);
    g.start("ATTACK", 40, 41);
    hit(&mut g, OPP_HERO, 1);
    assert!(!g.maybe(SecretId::EyeForAnEye), "立刻");
    hit(&mut g, 41, 5);
    assert!(g.maybe(SecretId::Reckoning));
    g.close();
    assert!(!g.maybe(SecretId::Reckoning));

    // 增量不到 3；总量到了也不算
    let mut g = Game::facing(TagClass::Paladin);
    g.minion(40, 1);
    g.minion(41, 2);
    g.set(41, GameTag::Damage, 2);
    g.start("ATTACK", 40, 41);
    hit(&mut g, 41, 4);
    // 新区块从头累计（PowerGameStateParser.swift:77）
    g.start("TRIGGER", 40, 0);
    hit(&mut g, 41, 6);
    g.end();
    g.close();
    assert!(g.maybe(SecretId::Reckoning));
    // 同一区块里加起来到 3
    g.start("ATTACK", 40, 41);
    hit(&mut g, 41, 7);
    hit(&mut g, 41, 9);
    g.close();
    assert!(!g.maybe(SecretId::Reckoning));

    // 对手回合里的伤害不管
    let mut g = Game::facing(TagClass::Paladin);
    g.set(2, GameTag::CurrentPlayer, 0);
    g.minion(40, 1);
    hit(&mut g, OPP_HERO, 1);
    assert!(g.maybe(SecretId::EyeForAnEye));
}

/// 复仇推到最外层区块结束：死亡时还有随从、结束时没有了，就不排除。
#[test]
fn avenge_waits_for_the_outermost_block() {
    let run = |both: bool| {
        let mut g = Game::facing(TagClass::Paladin);
        g.minion(40, 2);
        g.minion(41, 2);
        g.start("PLAY", MY_HERO, 0);
        g.start("DEATHS", 40, 0);
        g.zone(40, Zone::Graveyard);
        g.end();
        assert!(g.maybe(SecretId::Avenge), "内层结束不算");
        assert!(!g.maybe(SecretId::Redemption), "其余立刻排除");
        if both {
            g.zone(41, Zone::Graveyard);
        }
        g.close();
        g.maybe(SecretId::Avenge)
    };
    assert!(!run(false));
    assert!(run(true));
}

/// 对手随从死在对手回合不算；我方随从死亡只走恢复那一支（Game.swift:3967、:4204）。
#[test]
fn deaths_only_matter_on_our_turn() {
    let mut g = Game::facing(TagClass::Paladin);
    g.set(2, GameTag::CurrentPlayer, 0);
    g.minion(40, 2);
    g.zone(40, Zone::Graveyard);
    assert!(g.maybe(SecretId::Redemption));
    g.set(2, GameTag::CurrentPlayer, 1);
    g.minion(41, 1);
    g.zone(41, Zone::Graveyard);
    assert!(g.maybe(SecretId::Redemption));
    g.minion(42, 2);
    g.zone(42, Zone::Graveyard);
    assert!(!g.maybe(SecretId::Redemption));
}

/// 掉护甲记进受伤回合（TagChangeActions.swift:645），回合开始的检查随非英雄实体的
/// `NUM_TURNS_IN_PLAY` 走（Game.swift:2941）。
#[test]
fn start_of_the_opponents_turn() {
    for (armor, kept) in [(Some(2), true), (Some(7), false), (None, false)] {
        let mut g = Game::facing(TagClass::Mage);
        g.set(2, GameTag::FirstPlayer, 1);
        g.minion(40, 2);
        if let Some(left) = armor {
            g.set(OPP_HERO, GameTag::Armor, 5);
            g.tag(OPP_HERO, GameTag::Armor, left);
        }
        g.next_turn(5, false);
        assert!(g.maybe(SecretId::SummoningWard), "英雄的标签不触发");
        g.tag(40, GameTag::NumTurnsInPlay, 1);
        assert!(!g.maybe(SecretId::SummoningWard));
        assert_eq!(g.maybe(SecretId::RiggedFaireGame), kept, "{armor:?}");
    }
}

/// 照抄：对手回合开始时我方「本回合打过的牌」已经清空，抄袭从不被排除（Game.swift:2999-3000）。
/// 我方回合开始清掉存下的排除（:2996）。
#[test]
fn turn_starts_reach_the_secrets_in_the_old_order() {
    let mut g = Game::facing(TagClass::Rogue);
    g.play_card(50, YETI);
    assert_eq!(g.engine.state.player.cards_played_this_turn.len(), 1);
    g.next_turn(6, false);
    assert!(g.engine.state.player.cards_played_this_turn.is_empty());
    assert!(g.maybe(SecretId::Plagiarize));

    let run = |pass: bool| {
        let mut g = Game::facing(TagClass::Mage);
        g.hang(61, TagClass::Mage);
        g.play_card(50, YETI);
        if pass {
            g.next_turn(7, true);
        }
        g.show(61, db::LOOT_101);
        g.start_with("TRIGGER", 61, 0, "SECRET");
        g.zone(50, Zone::Graveyard);
        g.end();
        g.maybe(SecretId::MirrorEntity)
    };
    assert!(run(false) && !run(true));
}

/// 变形过的奥秘实体在对手回合离场：晚到最外层区块结束才移除（Game.swift:4211-4224）。
#[test]
fn transformed_secrets_leave_late() {
    for (transformed, mine) in [(true, false), (false, false), (true, true)] {
        let mut g = Game::facing(TagClass::Mage);
        g.set(2, GameTag::CurrentPlayer, i64::from(mine));
        // 摆成已经变成场上随从的样子，奥秘记录还在
        g.zone(SECRET, Zone::Play);
        g.set(
            SECRET,
            GameTag::Cardtype,
            i64::from(CardType::Minion.to_u32()),
        );
        if transformed {
            g.st().entities.get_mut(SECRET).unwrap().info.original_card = YETI.into();
        }
        assert!(g.candidates(SECRET).is_some());
        g.start("DEATHS", SECRET, 0);
        g.zone(SECRET, Zone::Graveyard);
        assert!(g.candidates(SECRET).is_some(), "推迟");
        g.close();
        assert_eq!(g.candidates(SECRET).is_none(), transformed && !mine);
    }
}

/// 打出随从时在对手手里的牌，后来揭示为随从（TagChangeActions.swift:1583）。
#[test]
fn a_hand_card_revealed_as_a_minion() {
    for (kind, kept) in [(CardType::Minion, false), (CardType::Spell, true)] {
        let mut g = Game::facing(TagClass::Hunter);
        g.hidden(70, 2, Zone::Hand);
        g.play_card(50, YETI);
        assert!(g.maybe(SecretId::HiddenCache));
        g.tag(70, GameTag::Cardtype, i64::from(kind.to_u32()));
        assert_eq!(g.maybe(SecretId::HiddenCache), kept);
    }
}

/// S8：奥秘在 `Game.reset()` 与每次局末都清（计数器只在开局、局末清）；合成重连照旧先 `Reset`。
#[test]
fn secrets_are_cleared_on_reset_and_at_the_end() {
    let gone = |g: &Game| g.engine.state.rules.secrets.active().is_empty();
    let mut g = Game::facing(TagClass::Mage);
    g.engine.step(InputEvent::Reset);
    assert!(gone(&g));

    let mut g = Game::facing(TagClass::Mage);
    g.lines(&["TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE "]);
    assert!(gone(&g));
    // 局末只结算一次，但每次都清（Game.swift:2421 在去重之前）
    g.hang(61, TagClass::Mage);
    assert!(!gone(&g));
    crate::lifecycle::game_end(g.st());
    assert!(gone(&g));

    // 同一局断线重连的第二段：先 Reset 再 SyntheticReconnect，从空的开始
    let mut g = Game::facing(TagClass::Mage);
    g.engine.step(InputEvent::Reset);
    g.engine.step(InputEvent::SyntheticReconnect {
        time: LogTime::default(),
    });
    assert!(gone(&g));
}

/// S8：检查点带着活跃奥秘与没排空的延迟检查；回溯后两样都一字不差地回来，块结束时照常执行。
#[test]
fn a_rewind_restores_secrets_and_pending_checks() {
    let mut g = Game::facing(TagClass::Paladin);
    g.minion(40, 2);
    g.minion(41, 2);
    g.minion(45, 1);
    // 外层块里死了一个：复仇在排队；再打 3 点伤害：清算在排队
    g.start("TRIGGER", MY_HERO, 0);
    g.zone(40, Zone::Graveyard);
    g.set(41, GameTag::LastAffectedBy, 45);
    g.tag(41, GameTag::Damage, 3);
    let pending = g.engine.state.deferred_checks.clone();
    assert_eq!(pending.len(), 2);
    let saved = g.engine.state.rules.clone();
    assert!(saved.heap_bytes() > 0);

    g.put(70, YETI, 1, Zone::Hand);
    g.start("PLAY", 70, 0); // 这里存检查点
    g.zone(70, Zone::Play);
    g.show(SECRET, db::EX1_379);
    g.start_with("TRIGGER", SECRET, 0, "SECRET");
    g.zone(SECRET, Zone::Graveyard);
    g.zone(41, Zone::Graveyard);
    assert!(g.engine.state.rules.secrets.active().is_empty());
    assert_ne!(g.engine.state.rules, saved);

    g.put(90, cards::REWIND_TIMELINE_TOKEN, 1, Zone::Play);
    g.start("POWER", 90, 0);
    assert!(g.engine.skipping_rewound_tail(), "触发了回溯");
    assert_eq!(g.engine.state.rules, saved);
    assert_eq!(g.engine.state.deferred_checks, pending);
    // 回到外层块里：结束时复仇、清算都执行
    assert!(g.maybe(SecretId::Avenge) && g.maybe(SecretId::Reckoning));
    g.drain();
    assert!(!g.maybe(SecretId::Avenge) && !g.maybe(SecretId::Reckoning));
}

/// 面板视图：只取对手的，按卡条的次序（费用、名字）排，张数 0 的行也在。
#[test]
fn the_secret_list_view_is_sorted_like_the_tracker() {
    let mut g = Game::facing(TagClass::Paladin);
    let rows = views::secret_list(g.st(), None, None);
    assert_eq!(
        rows.len(),
        SecretSet::of_class(TagClass::Paladin)
            .iter()
            .filter(|s| {
                let db = hs_carddb::db();
                // 标准赛制：有一版不在狂野系列里
                s.ids().iter().any(|&c| {
                    db.card(c)
                        .set()
                        .is_none_or(|x| !x.is_wild_set() && !x.is_classic_set())
                })
            })
            .count()
    );
    assert!(rows.iter().all(|r| r.count == 1));
    assert!(rows.is_sorted_by_key(|r| r.cost));
    for id in [61, 62] {
        g.put(id, db::CORE_FP1_020, 2, Zone::Graveyard);
        g.set(id, GameTag::Secret, 1);
    }
    let rows = views::secret_list(g.st(), None, None);
    let avenge = rows
        .iter()
        .find(|r| r.card.known() == Some(db::CORE_FP1_020));
    assert_eq!(avenge.map(|r| r.count), Some(0));
}
