//! 记牌器行模型的纯单元测试（零 serde）。
//!
//! 分区部分照旧版 `HSTrackerTests/CardZoneGroupsTests.swift` 移植（bug T6～T11、2.7、2.9）；其余针对对局语料
//! 没覆盖到的路径：链接对手卡组、不分区的列表、奇利亚斯、同名卡按附加信息分行、高弗雷、排队态。

use std::collections::BTreeMap;

use hs_carddb::{CardIdx, CardType, cards as db};
use hs_engine::views::{opponent_tracker, player_tracker};
use hs_engine::{
    DeckCard, DeckSideboard, DeckSpec, Engine, Entity, FindGameState, GameState, GodfreyCard,
    GuessedCardState, InputEvent, PredictedCard, SessionState,
};
use hs_model::{
    CardRow, CardZoneGroups, CardZoneStatus, DbfId, EntityCardRef, ExtraInfo, GameTag, Mulligan,
    TrackerSettings, Zone,
};

const ME: i64 = 1;
const OPP: i64 = 2;
/// 奇利亚斯豪华版 3000 型与它的一个外观模块。
const ZILLIAX: CardIdx = db::TOY_330;
const COSMETIC: CardIdx = db::TOY_330t10;

const PLAIN: (bool, CardZoneStatus) = (false, CardZoneStatus::None);
const DEAD: (bool, CardZoneStatus) = (false, CardZoneStatus::Graveyard);
const BURNED: (bool, CardZoneStatus) = (false, CardZoneStatus::Burned);
const GIFT: (bool, CardZoneStatus) = (true, CardZoneStatus::None);
const DEAD_GIFT: (bool, CardZoneStatus) = (true, CardZoneStatus::Graveyard);
const BURNED_GIFT: (bool, CardZoneStatus) = (true, CardZoneStatus::Burned);

fn game() -> GameState {
    let mut st = GameState::default();
    st.player.id = ME;
    st.opponent.id = OPP;
    st
}

fn deck_cards(list: &[(CardIdx, u32)]) -> Vec<DeckCard> {
    list.iter()
        .map(|&(card, count)| DeckCard {
            card: card.into(),
            count,
        })
        .collect()
}

/// 绑定我方卡组的对局。
fn ours(list: &[(CardIdx, u32)]) -> GameState {
    let mut st = game();
    st.bound_deck = Some(DeckSpec {
        player_class: "demonhunter".into(),
        cards: deck_cards(list),
        sideboards: Vec::new(),
    });
    st
}

/// 链接了对手卡组的对局。
fn theirs(list: &[(CardIdx, u32)]) -> GameState {
    let mut st = game();
    st.known_opponent_deck = Some(deck_cards(list));
    st
}

/// 放一个随从（类型可以再改）；`origin` 是最初的区域与控制者。
fn put(
    st: &mut GameState,
    id: u32,
    card: CardIdx,
    zone: Zone,
    controller: i64,
    origin: (Zone, i64),
) -> &mut Entity {
    let mut e = Entity::new(id);
    e.card = card.into();
    e.set_tag(GameTag::Controller, controller);
    e.set_tag(GameTag::Cardtype, i64::from(CardType::Minion.to_u32()));
    e.info.original_zone = Some(origin.0);
    e.info.original_controller = origin.1;
    st.entities.insert(e);
    let e = st.entities.get_mut(id).unwrap();
    move_to(e, zone);
    e
}

fn move_to(e: &mut Entity, zone: Zone) {
    e.set_tag(GameTag::Zone, i64::from(zone.to_u32()));
}

fn set_type(e: &mut Entity, t: CardType) {
    e.set_tag(GameTag::Cardtype, i64::from(t.to_u32()));
}

/// 从场上死去（`playToGraveyard`）。
fn die(st: &mut GameState, id: u32) {
    let e = st.entities.get_mut(id).unwrap();
    move_to(e, Zone::Graveyard);
    let controller = e.tag(GameTag::Controller);
    let p = if controller == ME {
        &mut st.player
    } else {
        &mut st.opponent
    };
    p.dead_minions.push(id);
}

fn our_groups(st: &GameState) -> CardZoneGroups {
    player_tracker(st).groups.expect("有卡组就分区")
}

fn their_groups(st: &GameState) -> CardZoneGroups {
    opponent_tracker(st).groups.expect("链接了卡组就分区")
}

/// 一张牌的各行：（礼物, 下场）→ 张数。同一状态不许出现两行。
fn rows(list: &[CardRow], card: CardIdx) -> Vec<((bool, CardZoneStatus), i32)> {
    let mut out = BTreeMap::new();
    for r in list.iter().filter(|r| r.card.is(card)) {
        let old = out.insert((r.is_created, r.zone_status), r.count.abs());
        assert!(old.is_none(), "同一状态出现两行：{r:?}");
    }
    out.into_iter().collect()
}

fn totals(list: &[CardRow]) -> Vec<(CardIdx, i32)> {
    let mut out: BTreeMap<CardIdx, i32> = BTreeMap::new();
    for r in list {
        *out.entry(r.card.known().unwrap()).or_default() += r.count.abs();
    }
    out.into_iter().collect()
}

fn sorted(list: &[(CardIdx, i32)]) -> Vec<(CardIdx, i32)> {
    let mut v = list.to_vec();
    v.sort();
    v
}

/// 每张已知的牌正好在一个分区里；牌库区没有 0 张的行。
#[track_caller]
fn assert_conserved(g: &CardZoneGroups, known: &[(CardIdx, i32)]) {
    let all: Vec<CardRow> = [&g.deck, &g.hand, &g.played]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    assert_eq!(totals(&all), sorted(known));
    assert!(g.deck.iter().all(|r| r.count > 0));
    assert!(g.hand.iter().all(|r| r.count > 0 && r.highlight_in_hand));
    assert!(g.played.iter().all(|r| r.count < 0));
}

// ---- 守恒与 T6～T8：张数按实际区域数 ----

#[test]
fn an_untouched_deck_is_entirely_in_the_deck_section() {
    let st = ours(&[(db::BT_753, 2), (db::SC_010, 1)]);
    let g = our_groups(&st);
    assert_eq!(totals(&g.deck), sorted(&[(db::BT_753, 2), (db::SC_010, 1)]));
    assert!(g.hand.is_empty() && g.played.is_empty());
    assert!(player_tracker(&st).cards.is_empty(), "分区时不给平铺列表");
}

#[test]
fn drawn_and_played_cards_leave_the_deck_section() {
    let mut st = ours(&[(db::BT_753, 2), (db::SC_010, 2), (db::SW_041, 1)]);
    for (id, card, zone) in [
        (10, db::BT_753, Zone::Play),
        (11, db::BT_753, Zone::Graveyard),
        (12, db::SC_010, Zone::Hand),
    ] {
        // 普通抽牌也常被标成衍生（T6），不能影响张数。
        put(&mut st, id, card, zone, ME, (Zone::Deck, ME))
            .info
            .created = true;
    }
    let g = our_groups(&st);
    assert_eq!(totals(&g.deck), sorted(&[(db::SC_010, 1), (db::SW_041, 1)]));
    assert_eq!(rows(&g.hand, db::SC_010), [(PLAIN, 1)]);
    assert_eq!(rows(&g.played, db::BT_753), [(PLAIN, 2)]);
    let sc = g.deck.iter().find(|r| r.card.is(db::SC_010)).unwrap();
    assert!(sc.highlight_in_hand);
    assert_conserved(&g, &[(db::BT_753, 2), (db::SC_010, 2), (db::SW_041, 1)]);
}

/// 套牌不完整时，牌库里看得见的张数是下限。
#[test]
fn more_known_copies_than_the_list_has_are_all_shown() {
    let mut st = ours(&[(db::BT_753, 2)]);
    for id in 10..13 {
        put(&mut st, id, db::BT_753, Zone::Deck, ME, (Zone::Deck, ME));
    }
    assert_eq!(rows(&our_groups(&st).deck, db::BT_753), [(PLAIN, 3)]);
}

/// T7 / T8：洗进来的同名牌单独算，抽走它不扣套牌自己的。
#[test]
fn a_shuffled_in_copy_never_costs_the_deck_list_a_card() {
    let mut st = ours(&[(db::BT_753, 2)]);
    put(&mut st, 10, db::BT_753, Zone::Deck, ME, (Zone::Deck, ME)).was_shuffled_into_deck = true;
    let g = our_groups(&st);
    assert_eq!(rows(&g.deck, db::BT_753), [(PLAIN, 2), (GIFT, 1)]);
    assert_conserved(&g, &[(db::BT_753, 3)]);

    move_to(st.entities.get_mut(10).unwrap(), Zone::Hand);
    let g = our_groups(&st);
    assert_eq!(rows(&g.deck, db::BT_753), [(PLAIN, 2)]);
    assert_eq!(rows(&g.hand, db::BT_753), [(GIFT, 1)]);

    move_to(st.entities.get_mut(10).unwrap(), Zone::Graveyard);
    let g = our_groups(&st);
    assert_eq!(rows(&g.deck, db::BT_753), [(PLAIN, 2)]);
    assert_eq!(rows(&g.played, db::BT_753), [(GIFT, 1)]);
    assert_conserved(&g, &[(db::BT_753, 3)]);

    // 对照：没有洗入标记的就是套牌自己的。
    st.entities.get_mut(10).unwrap().was_shuffled_into_deck = false;
    assert_eq!(rows(&our_groups(&st).deck, db::BT_753), [(PLAIN, 1)]);
}

/// 归属看最初的控制者：被抢走的牌照样离开了牌库，抢来的不算我方的。
#[test]
fn a_change_of_control_does_not_move_cards_between_the_decks() {
    let mut st = theirs(&[(db::BT_753, 1), (db::SC_010, 1)]);
    put(&mut st, 10, db::BT_753, Zone::Play, ME, (Zone::Deck, OPP));
    put(&mut st, 11, db::SC_010, Zone::Play, OPP, (Zone::Deck, ME));
    let g = their_groups(&st);
    assert_eq!(totals(&g.deck), [(db::SC_010, 1)]);
    assert_eq!(rows(&g.played, db::BT_753), [(BURNED, 1)]);
}

#[test]
fn predicted_cards_join_the_deck_section_unless_already_listed() {
    let mut st = ours(&[(db::BT_753, 1)]);
    for (card, is_created) in [(db::BT_753, false), (db::SC_010, false), (db::SW_041, true)] {
        st.player.predicted_cards.push(PredictedCard {
            card: card.into(),
            turn: 1,
            is_created,
        });
    }
    let g = our_groups(&st);
    let got: Vec<_> = g.deck.iter().map(|r| (r.card.known(), r.count)).collect();
    assert_eq!(got.len(), 3);
    assert!(got.contains(&(Some(db::BT_753), 1)));
    // 旧版只有衍生的推测牌带张数。
    assert!(got.contains(&(Some(db::SC_010), 0)));
    assert!(got.contains(&(Some(db::SW_041), 1)));
}

// ---- T9：备牌不进分区 ----

#[test]
fn the_sideboard_is_in_no_section_but_the_pick_is_a_gift() {
    let mut st = ours(&[(db::ETC_080, 1), (db::BT_753, 1)]);
    put(&mut st, 6, db::ETC_080, Zone::Play, ME, (Zone::Deck, ME));
    for (id, card) in [(34, db::TOY_644), (35, db::JAIL_205)] {
        put(&mut st, id, card, Zone::Setaside, ME, (Zone::Deck, ME)).was_set_aside_at_setup = true;
    }
    put(
        &mut st,
        186,
        db::TOY_644,
        Zone::Graveyard,
        ME,
        (Zone::Hand, ME),
    )
    .info
    .created = true;
    let g = our_groups(&st);
    assert_eq!(rows(&g.played, db::TOY_644), [(GIFT, 1)]);
    assert_conserved(&g, &[(db::ETC_080, 1), (db::BT_753, 1), (db::TOY_644, 1)]);
}

// ---- 2.7：礼物与下场 ----

#[test]
fn every_copy_gets_its_gift_and_status() {
    let mut st = theirs(&[(db::BT_753, 2), (db::SC_010, 1), (db::SW_041, 1)]);
    let deck = (Zone::Deck, OPP);
    let hand = (Zone::Hand, OPP);
    put(&mut st, 10, db::BT_753, Zone::Play, OPP, deck);
    st.opponent.cards_played_this_match.push(10);
    die(&mut st, 10);
    put(&mut st, 11, db::BT_753, Zone::Graveyard, OPP, deck)
        .info
        .discarded = true;
    put(&mut st, 12, db::SW_041, Zone::Play, OPP, deck);
    put(&mut st, 13, db::VAC_933, Zone::Play, OPP, hand);
    st.opponent.cards_played_this_match.extend([12, 13]);
    put(&mut st, 14, db::SC_010, Zone::Hand, OPP, deck)
        .info
        .created = true;
    put(&mut st, 15, db::SW_039, Zone::Hand, OPP, hand);
    put(
        &mut st,
        16,
        db::VAC_933t,
        Zone::Play,
        OPP,
        (Zone::Play, OPP),
    );
    die(&mut st, 16);

    let g = their_groups(&st);
    assert_eq!(rows(&g.played, db::BT_753), [(DEAD, 1), (BURNED, 1)]);
    assert_eq!(rows(&g.played, db::SW_041), [(PLAIN, 1)]);
    assert_eq!(rows(&g.played, db::VAC_933), [(GIFT, 1)]);
    assert_eq!(rows(&g.played, db::VAC_933t), [(DEAD_GIFT, 1)]);
    assert_eq!(rows(&g.hand, db::SC_010), [(PLAIN, 1)]);
    assert_eq!(rows(&g.hand, db::SW_039), [(GIFT, 1)]);
    assert!(
        g.played
            .iter()
            .all(|r| r.was_discarded == (r.zone_status == CardZoneStatus::Burned))
    );
    assert_conserved(
        &g,
        &[
            (db::BT_753, 2),
            (db::SC_010, 1),
            (db::SW_041, 1),
            (db::VAC_933, 1),
            (db::SW_039, 1),
            (db::VAC_933t, 1),
        ],
    );
}

#[test]
fn a_card_taken_by_the_other_side_is_burned() {
    let mut st = theirs(&[(db::BT_753, 1)]);
    put(&mut st, 10, db::BT_753, Zone::Hand, ME, (Zone::Deck, OPP));
    put(&mut st, 11, db::SW_039, Zone::Hand, ME, (Zone::Hand, OPP));
    let g = their_groups(&st);
    assert_eq!(rows(&g.played, db::BT_753), [(BURNED, 1)]);
    assert_eq!(rows(&g.played, db::SW_039), [(BURNED_GIFT, 1)]);
    assert!(g.hand.is_empty());
}

/// 对手没公开的牌哪里都不许出现。
#[test]
fn unrevealed_opponent_cards_are_in_no_section() {
    let mut st = theirs(&[(db::SW_041, 1)]);
    let mut secret = Entity::new(10);
    secret.set_tag(GameTag::Controller, OPP);
    secret.info.original_zone = Some(Zone::Hand);
    secret.info.original_controller = OPP;
    move_to(&mut secret, Zone::Secret);
    st.entities.insert(secret);
    st.opponent.spells_played.push(10);
    put(&mut st, 11, db::BT_753, Zone::Deck, OPP, (Zone::Deck, OPP))
        .info
        .hidden = true;
    let g = their_groups(&st);
    assert_conserved(&g, &[(db::SW_041, 1)]);
    // 我方牌库里标了隐藏的牌是自己的，照样算。
    let mut st = ours(&[]);
    put(&mut st, 11, db::BT_753, Zone::Deck, ME, (Zone::Deck, ME))
        .info
        .hidden = true;
    assert_eq!(rows(&our_groups(&st).deck, db::BT_753), [(PLAIN, 1)]);
}

#[test]
fn gifts_that_left_the_hand_without_being_played() {
    // 被肮脏的鼠辈拉上场的，和弹回手又被拉上场的衍生物。
    let mut st = theirs(&[(db::SW_041, 1)]);
    put(&mut st, 10, db::VAC_933, Zone::Play, OPP, (Zone::Hand, OPP));
    put(
        &mut st,
        11,
        db::VAC_933t,
        Zone::Play,
        OPP,
        (Zone::Play, OPP),
    )
    .info
    .returned = true;
    let g = their_groups(&st);
    assert_eq!(rows(&g.played, db::VAC_933), [(GIFT, 1)]);
    assert_eq!(rows(&g.played, db::VAC_933t), [(GIFT, 1)]);
    // 洗回牌库的礼物是牌库区的礼物行，再被摧毁就是烧掉。
    let e = st.entities.get_mut(10).unwrap();
    move_to(e, Zone::Deck);
    let g = their_groups(&st);
    assert_eq!(rows(&g.deck, db::VAC_933), [(GIFT, 1)]);
    let e = st.entities.get_mut(10).unwrap();
    move_to(e, Zone::Graveyard);
    e.info.discarded = true;
    assert_eq!(
        rows(&their_groups(&st).played, db::VAC_933),
        [(BURNED_GIFT, 1)]
    );
}

#[test]
fn heroes_powers_and_enchantments_are_never_gifts() {
    let mut st = ours(&[(db::BT_753, 1)]);
    for (id, card, t) in [
        (10, db::HERO_01, CardType::Hero),
        (11, db::HERO_01bp, CardType::HeroPower),
        (12, db::CS2_182, CardType::Enchantment),
    ] {
        let e = put(&mut st, id, card, Zone::Play, ME, (Zone::Hand, ME));
        set_type(e, t);
    }
    assert_conserved(&our_groups(&st), &[(db::BT_753, 1)]);
}

/// 打出、弹回、再弃掉是烧掉；放到一边又拿回来再打出的不是。
#[test]
fn the_last_thing_that_happened_decides_the_status() {
    let mut st = theirs(&[(db::BT_753, 1)]);
    let e = put(
        &mut st,
        10,
        db::BT_753,
        Zone::Graveyard,
        OPP,
        (Zone::Deck, OPP),
    );
    e.info.returned = true;
    e.info.discarded = true;
    put(&mut st, 11, db::VAC_933, Zone::Play, OPP, (Zone::Hand, OPP))
        .info
        .discarded = true;
    st.opponent.cards_played_this_match.extend([10, 11]);
    die(&mut st, 11);
    let g = their_groups(&st);
    assert_eq!(rows(&g.played, db::BT_753), [(BURNED, 1)]);
    assert_eq!(rows(&g.played, db::VAC_933), [(DEAD_GIFT, 1)]);
}

/// 在手里被变形替换、留在 SETASIDE 的：礼物就此消失，套牌的牌没有下场标记。
#[test]
fn a_card_replaced_in_hand_is_not_burned() {
    let mut st = theirs(&[(db::BT_753, 1)]);
    for (id, card, zone) in [(10, db::BT_753, Zone::Deck), (11, db::VAC_933, Zone::Hand)] {
        put(&mut st, id, card, Zone::Setaside, OPP, (zone, OPP))
            .info
            .discarded = true;
        st.opponent.discarded_from_hand.push(id);
    }
    let g = their_groups(&st);
    assert_eq!(rows(&g.played, db::BT_753), [(PLAIN, 1)]);
    assert_conserved(&g, &[(db::BT_753, 1)]);
}

// ---- 2.9：骷髅只给死掉的随从 ----

#[test]
fn only_a_minion_that_died_carries_the_skull() {
    let list = [
        (db::BT_753, 1),
        (db::SC_010, 1),
        (db::SW_041, 1),
        (db::VAC_933, 1),
        (db::SW_039, 1),
    ];
    let mut st = theirs(&list);
    let types = [
        (10, db::BT_753, CardType::Spell),
        (11, db::SC_010, CardType::Weapon),
        (12, db::SW_041, CardType::Location),
        (13, db::VAC_933, CardType::Minion),
    ];
    for (id, card, t) in types {
        let e = put(&mut st, id, card, Zone::Play, OPP, (Zone::Deck, OPP));
        set_type(e, t);
        st.opponent.cards_played_this_match.push(id);
        die(&mut st, id);
    }
    // 进了坟场区但没有死过（比如发现时没选的）。
    put(
        &mut st,
        14,
        db::SW_039,
        Zone::Graveyard,
        OPP,
        (Zone::Deck, OPP),
    );
    let g = their_groups(&st);
    for card in [db::BT_753, db::SC_010, db::SW_041, db::SW_039] {
        assert_eq!(rows(&g.played, card), [(PLAIN, 1)]);
    }
    assert_eq!(rows(&g.played, db::VAC_933), [(DEAD, 1)]);
    assert_conserved(&g, &list.map(|(c, _)| (c, 1)));
}

#[test]
fn a_token_joins_the_played_section_when_it_dies() {
    let mut st = theirs(&[(db::BT_753, 1)]);
    put(
        &mut st,
        10,
        db::VAC_933t,
        Zone::Play,
        OPP,
        (Zone::Play, OPP),
    );
    put(&mut st, 11, db::BT_753, Zone::Play, OPP, (Zone::Play, OPP));
    assert!(their_groups(&st).played.is_empty());
    die(&mut st, 10);
    die(&mut st, 11);
    let g = their_groups(&st);
    assert_eq!(rows(&g.played, db::VAC_933t), [(DEAD_GIFT, 1)]);
    assert_eq!(rows(&g.played, db::BT_753), [(DEAD_GIFT, 1)]);
    assert_eq!(rows(&g.deck, db::BT_753), [(PLAIN, 1)]);
    // 又被拉出坟场的不再算。
    move_to(st.entities.get_mut(10).unwrap(), Zone::Removedfromgame);
    assert_eq!(rows(&their_groups(&st).played, db::VAC_933t), []);
}

/// 在场上变形后死去：原来那张留一行不带骷髅，死时那张另起一行；没死之前不多出行。
#[test]
fn a_minion_transformed_in_play_dies_as_what_it_became() {
    let mut st = theirs(&[(db::BT_753, 1)]);
    for (id, card, zone) in [(10, db::BT_753, Zone::Deck), (11, db::VAC_933, Zone::Hand)] {
        let e = put(&mut st, id, card, Zone::Play, OPP, (zone, OPP));
        e.card_on_entering_play = Some(card.into());
        e.set_latest_card(db::TSC_955.into());
        st.opponent.cards_played_this_match.push(id);
    }
    assert_eq!(rows(&their_groups(&st).played, db::TSC_955), []);
    die(&mut st, 10);
    die(&mut st, 11);
    let g = their_groups(&st);
    assert_eq!(rows(&g.played, db::BT_753), [(PLAIN, 1)]);
    assert_eq!(rows(&g.played, db::VAC_933), [(GIFT, 1)]);
    assert_eq!(rows(&g.played, db::TSC_955), [(DEAD_GIFT, 2)]);
    assert_conserved(&g, &[(db::BT_753, 1), (db::VAC_933, 1), (db::TSC_955, 2)]);
}

/// 在手里变过再打出的只有一行；没记到进场时是什么的也一样。
#[test]
fn a_minion_that_changed_in_hand_dies_on_its_own_row() {
    let mut st = theirs(&[(db::BT_753, 1), (db::SC_010, 1)]);
    let entered = [(10, db::BT_753, Some(db::TSC_955)), (11, db::SC_010, None)];
    for (id, card, entering) in entered {
        let e = put(&mut st, id, card, Zone::Play, OPP, (Zone::Deck, OPP));
        e.set_latest_card(db::TSC_955.into());
        e.card_on_entering_play = entering.map(Into::into);
        st.opponent.cards_played_this_match.push(id);
        die(&mut st, id);
    }
    let g = their_groups(&st);
    assert_eq!(rows(&g.played, db::BT_753), [(DEAD, 1)]);
    assert_eq!(rows(&g.played, db::SC_010), [(DEAD, 1)]);
    assert_conserved(&g, &[(db::BT_753, 1), (db::SC_010, 1)]);
}

/// 死在谁那边就进谁的坟场。
#[test]
fn a_minion_dies_in_the_graveyard_of_whoever_controlled_it() {
    let mut st = ours(&[(db::BT_753, 1)]);
    st.known_opponent_deck = Some(deck_cards(&[(db::SC_010, 1)]));
    put(&mut st, 10, db::BT_753, Zone::Play, OPP, (Zone::Deck, ME));
    st.player.cards_played_this_match.push(10);
    die(&mut st, 10);
    assert_eq!(rows(&our_groups(&st).played, db::BT_753), [(PLAIN, 1)]);
    assert_eq!(
        rows(&their_groups(&st).played, db::BT_753),
        [(DEAD_GIFT, 1)]
    );
}

// ---- 奇利亚斯豪华版 3000 型 ----

fn functional_modules() -> Vec<CardIdx> {
    let all = hs_carddb::db().iter();
    all.filter(|c| c.zilliax_functional_module())
        .map(|c| c.idx())
        .take(2)
        .collect()
}

fn with_zilliax(mut st: GameState) -> GameState {
    let mut modules = vec![(COSMETIC, 1)];
    modules.extend(functional_modules().into_iter().map(|m| (m, 1)));
    st.bound_deck.as_mut().unwrap().sideboards = vec![DeckSideboard {
        owner: ZILLIAX.into(),
        cards: deck_cards(&modules),
    }];
    st
}

#[track_caller]
fn assert_assembled(r: &CardRow) {
    let sum = |f: fn(&hs_carddb::Card) -> i32| {
        let modules = functional_modules().into_iter();
        modules.map(|m| f(&hs_carddb::db().card(m))).sum::<i32>()
    };
    assert!(r.card.is(COSMETIC));
    assert_eq!(
        (r.cost, r.attack, r.health),
        (sum(|c| c.cost()), sum(|c| c.attack()), sum(|c| c.health()))
    );
}

/// 换上拼好的样子后，张数、高亮、下场都还在（旧版会丢）。
#[test]
fn an_assembled_zilliax_keeps_its_own_row_state() {
    let mut st = with_zilliax(ours(&[(ZILLIAX, 1), (db::BT_753, 1)]));
    // 模块开局就放在一边，不算打出。
    put(&mut st, 34, COSMETIC, Zone::Setaside, ME, (Zone::Deck, ME)).was_set_aside_at_setup = true;
    let g = our_groups(&st);
    assert!(g.played.is_empty());
    assert_eq!(rows(&g.deck, COSMETIC), [(PLAIN, 1)]);
    let row = |list: &[CardRow]| list.iter().find(|r| r.card.is(COSMETIC)).unwrap().clone();
    assert_assembled(&row(&g.deck));

    // 抽出来的实体带外观模块的卡 id。
    put(&mut st, 10, COSMETIC, Zone::Hand, ME, (Zone::Deck, ME));
    let g = our_groups(&st);
    assert_eq!(totals(&g.deck), [(db::BT_753, 1)]);
    let held = row(&g.hand);
    assert_assembled(&held);
    assert!(held.highlight_in_hand && held.count == 1);

    move_to(st.entities.get_mut(10).unwrap(), Zone::Play);
    st.player.cards_played_this_match.push(10);
    die(&mut st, 10);
    let g = our_groups(&st);
    assert_eq!(rows(&g.played, COSMETIC), [(DEAD, 1)]);
    assert_assembled(&row(&g.played));
    assert_eq!(row(&g.played).count, -1);
}

/// 不分区的列表也认得它：抽到手里就从牌库行变成高亮的一行。
#[test]
fn a_flat_list_recognises_the_drawn_zilliax() {
    let mut st = with_zilliax(ours(&[(ZILLIAX, 1)]));
    st.settings = flat_settings();
    put(&mut st, 10, COSMETIC, Zone::Hand, ME, (Zone::Deck, ME));
    let list = player_tracker(&st).cards;
    assert_eq!(list.len(), 1);
    assert_assembled(&list[0]);
    assert!(list[0].count == 0 && list[0].highlight_in_hand);
}

/// 没有模块资料（对手的、或备牌没读到）就按本体显示。
#[test]
fn a_zilliax_without_modules_stays_the_base_card() {
    let mut st = theirs(&[(ZILLIAX, 1)]);
    put(&mut st, 10, COSMETIC, Zone::Play, OPP, (Zone::Deck, OPP));
    let g = their_groups(&st);
    assert!(g.deck.is_empty());
    assert_eq!(rows(&g.played, ZILLIAX), [(PLAIN, 1)]);
}

// ---- 同名卡按附加信息分行、排序 ----

fn eruption(counter: u16) -> ExtraInfo {
    ExtraInfo::Incindius {
        turn_played: 5,
        counter,
    }
}

fn halves(first: u32, second: u32) -> ExtraInfo {
    ExtraInfo::Assembled {
        first_half_dbf_id: DbfId(first),
        second_half_dbf_id: DbfId(second),
    }
}

#[test]
fn copies_with_different_extra_info_never_share_a_row() {
    for (a, b) in [(eruption(1), eruption(2)), (halves(7, 8), halves(7, 9))] {
        for zone in [Zone::Deck, Zone::Hand, Zone::Graveyard] {
            for flip in [false, true] {
                let mut st = ours(&[(db::BT_753, 1)]);
                let infos = if flip { [b, a, a] } else { [a, a, b] };
                for (id, info) in (10..).zip(infos) {
                    let origin = if zone == Zone::Deck {
                        Zone::Deck
                    } else {
                        Zone::Hand
                    };
                    let e = put(&mut st, id, db::VAC_321t, zone, ME, (origin, ME));
                    e.was_shuffled_into_deck = zone == Zone::Deck;
                    e.info.stored_extra_info = info;
                }
                let g = our_groups(&st);
                let list = match zone {
                    Zone::Deck => &g.deck,
                    Zone::Hand => &g.hand,
                    _ => &g.played,
                };
                let got: Vec<_> = list
                    .iter()
                    .filter(|r| r.card.is(db::VAC_321t))
                    .map(|r| (r.extra_info, r.count.abs()))
                    .collect();
                assert_eq!(got, [(a, 2), (b, 1)], "{zone:?}");
            }
        }
    }
}

/// 行的先后只取决于内容，与实体 id 的顺序无关。
#[test]
fn rows_are_sorted_by_cost_name_and_then_every_visible_field() {
    let cards = [db::BT_753, db::SC_010, db::SW_041, db::VAC_933, db::CS2_182];
    let build = |reverse: bool| {
        let mut st = ours(&[]);
        let mut list: Vec<_> = cards
            .iter()
            .flat_map(|&c| [(c, true), (c, false)])
            .collect();
        if reverse {
            list.reverse();
        }
        for (id, (card, gift)) in (10..).zip(list) {
            let origin = if gift { Zone::Hand } else { Zone::Deck };
            put(&mut st, id, card, Zone::Hand, ME, (origin, ME));
        }
        our_groups(&st).hand
    };
    let rows = build(false);
    assert_eq!(rows, build(true));
    assert_eq!(rows.len(), 10);
    let key = |r: &CardRow| {
        let name = r.card.card().unwrap().name_zh();
        (r.cost, name, r.is_created)
    };
    assert!(rows.windows(2).all(|w| key(&w[0]) < key(&w[1])));
}

// ---- 不分区的列表 ----

/// 不分区、离开牌库的去掉、手里的保留高亮。
fn flat_settings() -> TrackerSettings {
    TrackerSettings {
        group_cards_by_zone: false,
        remove_cards_from_deck: true,
        highlight_cards_in_hand: true,
        ..TrackerSettings::default()
    }
}

fn flat(list: &[CardRow]) -> Vec<(CardIdx, i32, bool, bool)> {
    let mut v: Vec<_> = list
        .iter()
        .map(|r| {
            let card = r.card.known().unwrap();
            (card, r.count, r.highlight_in_hand, r.is_created)
        })
        .collect();
    v.sort();
    v
}

fn flat_game() -> GameState {
    let mut st = ours(&[(db::BT_753, 2), (db::SC_010, 1), (db::SW_041, 1)]);
    let deck = (Zone::Deck, ME);
    put(&mut st, 10, db::BT_753, Zone::Hand, ME, deck);
    put(&mut st, 11, db::SC_010, Zone::Hand, ME, deck);
    put(&mut st, 12, db::SW_041, Zone::Play, ME, deck);
    put(&mut st, 13, db::VAC_933, Zone::Hand, ME, (Zone::Hand, ME))
        .info
        .created = true;
    put(&mut st, 14, db::VAC_933t, Zone::Deck, ME, deck)
        .info
        .created = true;
    st
}

#[test]
fn the_flat_list_follows_the_settings() {
    let mut st = flat_game();
    let mut expect = |settings: TrackerSettings, mut rows: Vec<(CardIdx, i32, bool, bool)>| {
        st.settings = settings;
        let v = player_tracker(&st);
        assert!(v.groups.is_none());
        rows.sort();
        assert_eq!(flat(&v.cards), rows, "{settings:?}");
    };
    let deck = [(db::BT_753, 1, true, false), (db::VAC_933t, 1, false, true)];
    let with = |more: &[(CardIdx, i32, bool, bool)]| [&deck[..], more].concat();

    expect(flat_settings(), with(&[(db::SC_010, 0, true, false)]));
    expect(
        TrackerSettings {
            highlight_cards_in_hand: false,
            ..flat_settings()
        },
        with(&[]),
    );
    expect(
        TrackerSettings {
            remove_cards_from_deck: false,
            show_player_get: true,
            ..flat_settings()
        },
        with(&[
            (db::SC_010, 0, true, false),
            (db::SW_041, 0, false, false),
            (db::VAC_933, 1, true, true),
        ]),
    );
}

/// 开着传送门的牌库（`DEMON_PORTAL_DECK`）不列衍生牌。
#[test]
fn a_demon_portal_deck_hides_created_cards() {
    let mut st = flat_game();
    st.settings = flat_settings();
    let hero = put(&mut st, 4, db::HERO_01, Zone::Play, ME, (Zone::Play, ME));
    set_type(hero, CardType::Hero);
    hero.set_tag(GameTag::DemonPortalDeck, 1);
    let list = player_tracker(&st).cards;
    assert!(list.iter().all(|r| !r.card.is(db::VAC_933t)), "{list:?}");
}

#[test]
fn without_a_deck_the_list_is_what_was_seen() {
    let mut st = flat_game();
    st.bound_deck = None;
    let v = player_tracker(&st);
    assert!(v.groups.is_none() && v.sideboards.is_empty());
    assert_eq!(flat(&v.cards), {
        let mut e = vec![
            (db::BT_753, 1, false, false),
            (db::SC_010, 1, false, false),
            (db::SW_041, 1, false, false),
            (db::VAC_933t, 1, false, true),
        ];
        e.sort();
        e
    });
    let token = v.cards.iter().find(|r| r.card.is(db::VAC_933t)).unwrap();
    assert!(token.jousted, "还在牌库里");
}

// ---- 对手 ----

#[test]
fn the_opponent_is_only_grouped_once_a_deck_is_linked() {
    let mut st = game();
    put(&mut st, 10, db::BT_753, Zone::Play, OPP, (Zone::Deck, OPP));
    let v = opponent_tracker(&st);
    assert!(v.groups.is_none());
    assert_eq!(flat(&v.cards), [(db::BT_753, 1, false, false)]);

    st.known_opponent_deck = Some(deck_cards(&[(db::BT_753, 2)]));
    st.settings = flat_settings();
    let v = opponent_tracker(&st);
    assert!(v.groups.is_none());
    assert_eq!(flat(&v.cards), [(db::BT_753, 1, false, false)]);
    st.settings.group_cards_by_zone = true;
    let g = their_groups(&st);
    assert_conserved(&g, &[(db::BT_753, 2)]);
}

/// 链接的套牌里已经抽光、还在手里的牌，按对手自己的套牌找，不看我方的。
#[test]
fn the_linked_flat_list_highlights_the_opponents_own_cards() {
    let mut st = theirs(&[(db::BT_753, 1), (db::SW_041, 1)]);
    st.bound_deck = ours(&[(db::SC_010, 1)]).bound_deck;
    st.settings = flat_settings();
    put(&mut st, 10, db::BT_753, Zone::Hand, OPP, (Zone::Deck, OPP));
    put(&mut st, 11, db::SC_010, Zone::Hand, OPP, (Zone::Hand, OPP))
        .info
        .created = true;
    let mut want = vec![(db::BT_753, 0, true, false), (db::SW_041, 1, false, false)];
    want.sort();
    assert_eq!(flat(&opponent_tracker(&st).cards), want);
}

#[test]
fn the_revealed_list_hides_what_should_not_be_shown() {
    let mut st = game();
    let deck = (Zone::Deck, OPP);
    // 打出过的、还在手里的、猜的、被弃掉的。
    put(&mut st, 10, db::BT_753, Zone::Play, OPP, deck);
    put(&mut st, 11, db::SC_010, Zone::Hand, OPP, deck);
    put(&mut st, 12, db::SW_041, Zone::Graveyard, OPP, deck)
        .info
        .discarded = true;
    // 变形过的按原来那张列。
    put(&mut st, 13, db::CS2_182, Zone::Play, OPP, deck)
        .info
        .original_card = db::VAC_933.into();
    // 不该列的：对我方隐藏、直接召唤的衍生物、抽到后移走的爆裂。
    put(&mut st, 20, db::SW_039, Zone::Hand, OPP, deck)
        .info
        .hidden = true;
    put(
        &mut st,
        21,
        db::VAC_933t,
        Zone::Play,
        OPP,
        (Zone::Play, OPP),
    )
    .info
    .created = true;
    let e = put(&mut st, 22, db::VAC_321t, Zone::Setaside, OPP, deck);
    e.info.created = true;
    e.info.guessed_card_state = GuessedCardState::Guessed;
    // 猜出来的、放在一边的衍生牌要列。
    let e = put(&mut st, 23, db::TOY_644, Zone::Setaside, OPP, deck);
    e.info.created = true;
    e.info.guessed_card_state = GuessedCardState::Guessed;

    let rows = |st: &GameState| -> BTreeMap<CardIdx, (bool, bool, bool)> {
        let list = opponent_tracker(st).cards;
        list.iter()
            .map(|r| {
                let flags = (r.jousted, r.is_created, r.was_discarded);
                (r.card.known().unwrap(), flags)
            })
            .collect()
    };
    let mut want = BTreeMap::from([
        (db::BT_753, (false, false, false)),
        (db::SC_010, (true, false, false)),
        (db::SW_041, (false, false, false)),
        (db::VAC_933, (false, false, false)),
        (db::TOY_644, (true, true, false)),
    ]);
    assert_eq!(rows(&st), want);

    st.settings.highlight_discarded = true;
    want.insert(db::SW_041, (false, false, true));
    assert_eq!(rows(&st), want);

    st.settings.show_opponent_created = false;
    want.remove(&db::TOY_644);
    assert_eq!(rows(&st), want);

    // 局末清空：列表没了，计数还在。
    st.settings.clear_trackers_end = true;
    assert!(st.game_ended);
    let v = opponent_tracker(&st);
    assert!(v.cards.is_empty());
    assert_eq!(v.counts.deck, 28);
    st.game_ended = false;
    assert_eq!(rows(&st), want);
}

// ---- 备牌、牌库顶 / 底、高弗雷、计数 ----

#[test]
fn sideboards_are_sorted_and_highlight_the_hand() {
    let mut st = with_zilliax(ours(&[(db::ETC_080, 1), (ZILLIAX, 1)]));
    let deck = st.bound_deck.as_mut().unwrap();
    deck.sideboards.push(DeckSideboard {
        owner: db::ETC_080.into(),
        cards: deck_cards(&[(db::TOY_644, 1), (db::JAIL_205, 1), (db::BT_753, 0)]),
    });
    put(&mut st, 186, db::TOY_644, Zone::Hand, ME, (Zone::Hand, ME));
    let v = player_tracker(&st).sideboards;
    let owners: Vec<_> = v.iter().map(|s| s.owner.known()).collect();
    assert_eq!(owners, [Some(db::ETC_080), Some(ZILLIAX)]);
    let mut etc = vec![
        (db::TOY_644, 1, true, false),
        (db::JAIL_205, 1, false, false),
    ];
    etc.sort();
    assert_eq!(flat(&v[0].cards), etc);
    assert_eq!(v[1].cards.len(), 3);
}

/// 从 E.T.C. 备牌里拿走的牌留在列表里，张数变 0；拿到手之后去了哪、变成什么都一样。
#[test]
fn a_card_taken_from_the_sideboard_is_deducted() {
    let mut st = ours(&[(db::ETC_080, 1)]);
    let deck = st.bound_deck.as_mut().unwrap();
    deck.sideboards.push(DeckSideboard {
        owner: db::ETC_080.into(),
        cards: deck_cards(&[(db::TOY_644, 1), (db::JAIL_205, 1), (db::BT_753, 1)]),
    });
    for (id, card) in [(34, db::TOY_644), (35, db::JAIL_205), (36, db::BT_753)] {
        put(&mut st, id, card, Zone::Setaside, ME, (Zone::Deck, ME)).was_set_aside_at_setup = true;
    }
    let left = |st: &GameState| -> Vec<(CardIdx, i32, bool)> {
        let mut v: Vec<_> = player_tracker(st).sideboards[0]
            .cards
            .iter()
            .map(|r| (r.card.known().unwrap(), r.count, r.highlight_in_hand))
            .collect();
        v.sort();
        v
    };
    let expect = |toy: i32, held: bool| {
        let mut v = vec![
            (db::TOY_644, toy, held),
            (db::JAIL_205, 1, false),
            (db::BT_753, 1, false),
        ];
        v.sort();
        v
    };
    assert_eq!(left(&st), expect(1, false));

    // 发现时摆出来的选项不算拿走，选中的那张进手才算。
    put(
        &mut st,
        185,
        db::JAIL_205,
        Zone::Setaside,
        ME,
        (Zone::Setaside, ME),
    )
    .set_tag(GameTag::CopiedFromEntityId, 35);
    put(&mut st, 186, db::TOY_644, Zone::Hand, ME, (Zone::Hand, ME))
        .set_tag(GameTag::CopiedFromEntityId, 34);
    assert_eq!(left(&st), expect(0, true));

    // 复制手里那张得到的不是从备牌拿的；拿第二次也不会变成负数。
    put(&mut st, 187, db::BT_753, Zone::Hand, ME, (Zone::Hand, ME))
        .set_tag(GameTag::CopiedFromEntityId, 186);
    move_to(st.entities.get_mut(187).unwrap(), Zone::Graveyard);
    put(&mut st, 188, db::TOY_644, Zone::Play, ME, (Zone::Hand, ME))
        .set_tag(GameTag::CopiedFromEntityId, 34);
    let e = st.entities.get_mut(186).unwrap();
    e.card = db::CS2_182.into();
    move_to(e, Zone::Play);
    assert_eq!(left(&st), expect(0, false));
}

#[test]
fn known_positions_are_listed_from_top_to_bottom() {
    let mut st = ours(&[]);
    for (id, card, index) in [
        (10, db::BT_753, -3),
        (11, db::SC_010, 5),
        (12, db::SW_041, 9),
        (13, db::VAC_933, -8),
        (14, db::CS2_182, 0),
    ] {
        put(&mut st, id, card, Zone::Deck, ME, (Zone::Deck, ME))
            .info
            .deck_index = index;
    }
    // 位置已知、牌未知，也占一行。
    let mut unknown = Entity::new(15);
    unknown.set_tag(GameTag::Controller, ME);
    move_to(&mut unknown, Zone::Deck);
    unknown.info.deck_index = -5;
    st.entities.insert(unknown);
    // 离开牌库的不算。
    put(&mut st, 16, db::EX1_610, Zone::Hand, ME, (Zone::Deck, ME))
        .info
        .deck_index = 7;

    let v = player_tracker(&st);
    let list = |rows: &[CardRow]| -> Vec<(Option<CardIdx>, i64)> {
        assert!(rows.iter().all(|r| r.count == 1));
        rows.iter()
            .map(|r| (r.card.known(), r.deck_list_index.unwrap()))
            .collect()
    };
    assert_eq!(list(&v.top), [(Some(db::SW_041), 9), (Some(db::SC_010), 5)]);
    assert_eq!(
        list(&v.bottom),
        [(Some(db::BT_753), -3), (None, -5), (Some(db::VAC_933), -8)]
    );
}

#[test]
fn godfrey_rows_count_copies_and_skip_unknown_cards() {
    let mut st = game();
    for (id, card) in [(10, db::BT_753), (11, db::BT_753), (12, db::SC_010)] {
        put(&mut st, id, card, Zone::Setaside, OPP, (Zone::Deck, OPP));
    }
    st.entities.insert(Entity::new(13));
    st.opponent.godfrey_cards = [Some(10), Some(11), Some(12), Some(13), Some(99), None]
        .map(|copied_entity_id| GodfreyCard {
            copied_entity_id,
            ..GodfreyCard::default()
        })
        .to_vec();
    let v = opponent_tracker(&st);
    assert_eq!(
        totals(&v.godfrey_cards),
        sorted(&[(db::BT_753, 2), (db::SC_010, 1)])
    );
    assert!(player_tracker(&st).godfrey_cards.is_empty());
}

#[test]
fn counts_use_a_thirty_card_deck_until_the_game_is_ready() {
    let mut st = game();
    for id in 100..120 {
        put(&mut st, id, db::BT_753, Zone::Deck, ME, (Zone::Deck, ME));
        put(
            &mut st,
            id + 50,
            db::BT_753,
            Zone::Deck,
            OPP,
            (Zone::Deck, OPP),
        );
    }
    for id in 10..14 {
        put(&mut st, id, db::BT_753, Zone::Hand, OPP, (Zone::Deck, OPP));
    }
    put(&mut st, 20, db::GAME_005, Zone::Hand, ME, (Zone::Hand, ME));
    let both = |st: &GameState| {
        let (p, o) = (player_tracker(st).counts, opponent_tracker(st).counts);
        assert_eq!(p.game_started, o.game_started);
        assert!(p.has_coin && !o.has_coin);
        (p.game_started, (p.deck, p.hand), (o.deck, o.hand))
    };
    // 实体没建齐、在菜单里：按一副套牌算。
    assert_eq!(both(&st), (false, (30, 0), (26, 0)));
    for id in 200..230 {
        st.entities.insert(Entity::new(id));
    }
    assert_eq!(both(&st), (false, (30, 0), (26, 0)));
    st.is_in_menu = false;
    assert_eq!(both(&st), (true, (20, 1), (26, 4)), "对手换牌没结束");
    for (id, player) in [(2, ME), (3, OPP)] {
        let mut e = Entity::new(id);
        e.set_tag(GameTag::PlayerId, player);
        e.set_tag(GameTag::MulliganState, i64::from(Mulligan::Done.to_u32()));
        st.entities.insert(e);
    }
    assert_eq!(both(&st), (true, (20, 1), (20, 4)));
}

// ---- 排队态 ----

#[test]
fn the_queue_shows_only_the_queued_deck() {
    let mut st = ours(&[(db::SW_041, 2)]);
    put(&mut st, 10, db::BT_753, Zone::Hand, ME, (Zone::Deck, ME))
        .info
        .deck_index = 3;
    let before = st.clone();
    st.session = SessionState::InQueue {
        find_game_state: FindGameState("CLIENT_QUEUED".into()),
        deck: with_zilliax(ours(&[(db::BT_753, 2), (ZILLIAX, 1)])).bound_deck,
    };
    let v = player_tracker(&st);
    let g = v.groups.expect("排队卡组");
    assert_eq!(totals(&g.deck), sorted(&[(db::BT_753, 2), (COSMETIC, 1)]));
    assert!(g.hand.is_empty() && g.played.is_empty() && v.top.is_empty());
    assert_eq!((v.counts.deck, v.counts.hand), (30, 0));
    assert!(!v.counts.game_started && !v.counts.has_coin);
    // 只是看，不动对局状态。
    st.session = before.session.clone();
    assert_eq!(st, before);

    st.session = SessionState::InQueue {
        find_game_state: FindGameState("CLIENT_QUEUED".into()),
        deck: None,
    };
    let v = player_tracker(&st);
    assert!(v.groups.is_none() && v.cards.is_empty());
}

/// 同一条路，从引擎入口走：排队 → 设置 → 链接对手卡组。
#[test]
fn inputs_reach_the_views() {
    let deck = ours(&[(db::BT_753, 2)]).bound_deck.unwrap();
    let mut engine = Engine::new();
    engine.step(InputEvent::QueueState {
        find_game_state: "CLIENT_QUEUED",
        deck: Some(&deck),
    });
    assert!(player_tracker(engine.state()).groups.is_some());
    engine.step(InputEvent::SettingsChanged(flat_settings()));
    let v = player_tracker(engine.state());
    assert!(v.groups.is_none());
    assert_eq!(flat(&v.cards), [(db::BT_753, 2, false, false)]);

    engine.step(InputEvent::LinkOpponentDeck(Some(&deck.cards)));
    assert_eq!(
        totals(&opponent_tracker(engine.state()).cards),
        [(db::BT_753, 2)]
    );
    engine.step(InputEvent::LinkOpponentDeck(None));
    assert!(opponent_tracker(engine.state()).cards.is_empty());
}

/// 卡库里没有的牌、英雄技能、英雄皮肤不占行。
#[test]
fn unlistable_cards_have_no_row() {
    let mut st = ours(&[(db::BT_753, 1)]);
    let deck = st.bound_deck.as_mut().unwrap();
    deck.cards.push(DeckCard::new("NOT_A_CARD", 1));
    deck.cards.push(DeckCard::new("HERO_01bp", 1));
    let e = put(&mut st, 10, db::BT_753, Zone::Hand, ME, (Zone::Hand, ME));
    e.card = EntityCardRef::from_log("PET_15_4");
    assert_conserved(&our_groups(&st), &[(db::BT_753, 1)]);
}
