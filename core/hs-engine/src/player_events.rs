//! 牌的去向事件：`Player.swift:871-1280` 的各个方法，加上 `Game.swift` 同名事件里的特例
//! （猜幸运币、可交易、神话组、变装大师、芬利爵士……）。面板与统计不在这里，奥秘推导只调 `secrets`。
//!
//! `turn` 一律是事件发生时的 `turnNumber()`。

use hs_model::{CardType, EntityCardRef, GameTag, Mulligan, Zone};

use crate::cards;
use crate::state::{Entity, GameState, GuessedCardState, PredictedCard, Side};
use crate::{lifecycle, secrets, turn_hooks};

/// 回牌库 / 打出时仍保留 `storedCardIds` 的牌。
fn keeps_stored_cards(card: &EntityCardRef) -> bool {
    card.known().is_some_and(|c| {
        c == cards::FIZZLES_SNAPSHOT || c == cards::REPACKAGED_BOX || cards::is_starship(c)
    })
}

/// 改实体附加信息并记下回合。
fn touch(st: &mut GameState, id: u32, turn: i64, f: impl FnOnce(&mut Entity)) {
    if let Some(e) = st.entities.get_mut(id) {
        e.info.turn = turn;
        f(e);
    }
}

fn card_of(st: &GameState, id: u32) -> EntityCardRef {
    st.entities
        .get(id)
        .map_or(EntityCardRef::None, |e| e.card.clone())
}

// ---- 推测牌库 ----

/// `predictUniqueCardInDeck`。
pub(crate) fn predict_unique(st: &mut GameState, side: Side, card: EntityCardRef, created: bool) {
    let list = &mut st.side_mut(side).predicted_cards;
    if list.iter().all(|p| p.card != card) {
        list.push(PredictedCard {
            card,
            turn: 0,
            is_created: created,
        });
    }
}

/// `updateKnownEntitesInDeck`：推测中的这张牌已经离开牌库。
fn update_known_in_deck(st: &mut GameState, side: Side, id: u32, turn: i64) {
    let card = card_of(st, id);
    let list = &mut st.side_mut(side).predicted_cards;
    if let Some(i) = list.iter().position(|p| p.card == card && turn >= p.turn) {
        list.remove(i);
    }
}

/// `removePredictedCardsInDeckCosting`。
pub(crate) fn remove_predictions_costing(st: &mut GameState, side: Side, max_cost: i32) {
    st.side_mut(side)
        .predicted_cards
        .retain(|p| p.card.card().is_none_or(|c| c.cost() > max_cost));
}

fn own_fabled_group(st: &GameState, id: u32) -> Option<&'static [hs_model::CardIdx]> {
    let e = st.entities.get(id)?;
    if e.info.created {
        return None;
    }
    cards::fabled_group(e.card.known()?)
}

/// `Game.predictFabled`：对手露出神话组的一张，推测其余还没露过的也在牌库里。
fn predict_fabled(st: &mut GameState, id: u32) {
    let Some(group) = own_fabled_group(st, id) else {
        return;
    };
    let own = card_of(st, id);
    for &c in group {
        if !own.is(c) && !st.revealed_entities(Side::Opponent).any(|e| e.card.is(c)) {
            predict_unique(st, Side::Opponent, c.into(), false);
        }
    }
}

/// 整组都推测（开局效果揭示、洗入牌库）。
pub(crate) fn predict_whole_fabled_group(st: &mut GameState, id: u32) {
    for &c in own_fabled_group(st, id).unwrap_or_default() {
        predict_unique(st, Side::Opponent, c.into(), false);
    }
}

// ---- 从别处来 ----

/// `playerGet` / `opponentGet` → `createInHand`。
pub(crate) fn get(st: &mut GameState, side: Side, id: u32, turn: i64) {
    if side == Side::Opponent && !st.is_mulligan_done() {
        // 换牌前后手的第 5 张就是幸运币。
        if let Some(e) = st.entities.get_mut(id)
            && e.tag(GameTag::ZonePosition) == 5
        {
            e.card = cards::THE_COIN.into();
        }
    }
    touch(st, id, turn, |e| e.info.created = true);
}

/// `playerGetToDeck` / `opponentGetToDeck` → `createInDeck`。
pub(crate) fn get_to_deck(st: &mut GameState, side: Side, id: u32, turn: i64) {
    touch(st, id, turn, |e| {
        if e.info.discarded {
            e.info.discarded = false;
            e.info.created = false;
        } else {
            e.info.created |= turn > 1;
        }
    });
    if side == Side::Opponent {
        predict_whole_fabled_group(st, id);
    }
}

/// `playerCreateInPlay` / `opponentCreateInPlay` → `createInPlay`。
pub(crate) fn create_in_play(st: &mut GameState, side: Side, id: u32, turn: i64) {
    if side == Side::Opponent {
        let disguised = st.entities.get(id).is_some_and(|e| {
            e.is_hero()
                && e.tag(GameTag::CreatorDbid)
                    == i64::from(hs_carddb::db().card(cards::MAESTRA_DISGUISE).dbf_id().0)
        });
        if disguised {
            // `OpponentIsDisguisedRogue`。
            lifecycle::set_hero(&mut st.opponent, &cards::VALEERA_SANGUINAR.into());
            let maestra = cards::MAESTRA_OF_THE_MASQUERADE.into();
            predict_unique(st, Side::Opponent, maestra, false);
        }
    }
    touch(st, id, turn, |e| e.info.created = true);
    if side == Side::Player
        && let Some(e) = st.entities.get(id)
        && e.is_hero_power()
        && !e.latest_card().is_none()
    {
        // `heroPowerChanged`。
        let card = e.latest_card().clone();
        if !st.player.past_hero_powers.contains(&card) {
            st.player.past_hero_powers.push(card);
        }
    }
}

/// `createInSetAside` / `removeFromPlay` / `stolenByOpponent` / `stolenFromOpponent`：只记回合。
pub(crate) fn moved(st: &mut GameState, id: u32, turn: i64) {
    touch(st, id, turn, |_| {});
}

/// `boardToHand` / `boardToDeck`。
pub(crate) fn returned(st: &mut GameState, id: u32, turn: i64) {
    touch(st, id, turn, |e| e.info.returned = true);
}

// ---- 离开手牌 ----

/// `playerPlay` / `opponentPlay` → `play`。
pub(crate) fn play(st: &mut GameState, side: Side, id: u32, turn: i64) {
    if side == Side::Opponent {
        update_known_in_deck(st, side, id, turn);
    }
    let Some(e) = st.entities.get(id) else {
        return;
    };
    let has_card = e.has_card_id();
    let mut token = false;
    if e.is_spell() {
        if has_card {
            play_spell(st, side, id);
        }
        record_spell_school(st, side, id);
    } else if e.is_minion() {
        if e.card.is(cards::POGO_HOPPER) {
            st.side_mut(side).pogo_hopper_played += 1;
        }
    } else if e.tag(GameTag::Cardtype) == i64::from(CardType::Token.to_u32()) {
        token = true;
    }
    let game_turn = st.game_entity().map(|g| g.tag(GameTag::Turn));
    touch(st, id, turn, |e| {
        e.info.created |= token;
        e.info.hidden = false;
        e.info.turn_played = game_turn;
        e.info.cost_reduction = 0;
        if !keeps_stored_cards(&e.card) {
            e.info.stored_cards.clear();
        }
    });
    if has_card {
        let p = st.side_mut(side);
        p.cards_played_this_turn.push(id);
        p.cards_played_this_match.push(id);
    }
    if side == Side::Opponent {
        turn_hooks::mother(st, id);
        predict_fabled(st, id);
    }
}

fn play_spell(st: &mut GameState, side: Side, id: u32) {
    let Some(e) = st.entities.get(id) else {
        return;
    };
    let card = e.card.clone();
    let target = e
        .has(GameTag::CardTarget)
        .then(|| st.entities.get_i64(e.tag(GameTag::CardTarget)))
        .flatten();
    let on_friendly = target.is_some_and(|t| st.is_controlled_by_side(t, side));
    // 照抄旧版：两边都拿 `opponent.id` 判“对方角色”，对手施法时这一列恒为空。
    let on_enemy =
        !on_friendly && target.is_some_and(|t| st.is_controlled_by_side(t, Side::Opponent));
    // 美丽远景：在场（或奥秘区）时记下之后施放的法术。
    let vistas: Vec<u32> = st
        .entities
        .iter()
        .filter(|e| {
            e.card.is(cards::SCENIC_VISTA)
                && !e.info.has_outstanding_tag_changes
                && st.is_controlled_by_side(e, side)
                && (e.is_in_zone(Zone::Play) || e.is_in_zone(Zone::Secret))
        })
        .map(|e| e.id)
        .collect();
    for v in vistas {
        if let Some(e) = st.entities.get_mut(v) {
            e.info
                .stored_cards
                .push(crate::state::StoredCard::Card(card.clone()));
        }
    }
    let p = st.side_mut(side);
    p.spells_played.push(id);
    if on_friendly {
        p.spells_played_on_friendly.push(id);
    } else if on_enemy {
        p.spells_played_on_enemy.push(id);
    }
}

fn record_spell_school(st: &mut GameState, side: Side, id: u32) {
    let school = st
        .entities
        .get(id)
        .map_or(0, |e| e.tag(GameTag::SpellSchool));
    if let Ok(v) = u32::try_from(school)
        && v > 0
        && !matches!(
            hs_carddb::SpellSchool::from_u32(v),
            hs_carddb::SpellSchool::Other(_)
        )
    {
        st.side_mut(side).played_spell_schools.insert(v);
    }
}

/// 不经打出直接进场：`handToPlay` / `deckToPlay`（两个方法体相同）。
pub(crate) fn put_into_play(st: &mut GameState, side: Side, id: u32, turn: i64) {
    update_known_in_deck(st, side, id, i64::MAX);
    touch(st, id, turn, |e| {
        e.info.hidden = false;
        e.info.cost_reduction = 0;
    });
    if side == Side::Opponent {
        predict_fabled(st, id);
    }
}

/// `playerHandDiscard` / `opponentHandDiscard` → `handDiscard`。
pub(crate) fn hand_discard(st: &mut GameState, side: Side, id: u32, turn: i64) {
    if side == Side::Opponent {
        let drawn_on = st.entities.get(id).map_or(0, |e| e.info.turn);
        update_known_in_deck(st, side, id, drawn_on);
    }
    touch(st, id, turn, |e| e.info.discarded = true);
    st.side_mut(side).discarded_from_hand.push(id);
    if side == Side::Opponent {
        predict_fabled(st, id);
    }
}

/// `handlePlayerHandToDeck`：只有芬利爵士会把整手牌放到牌库底。
pub(crate) fn player_hand_to_deck(st: &mut GameState, id: u32) {
    if st
        .parser
        .blocks
        .current()
        .is_some_and(|b| b.card_is(cards::SIR_FINLEY_SEA_GUIDE))
    {
        st.hooks.dredge_counter += 1;
        let index = st.hooks.dredge_counter;
        if let Some(e) = st.entities.get_mut(id) {
            e.info.deck_index = -index;
        }
    }
}

/// `opponentHandToDeck` → `handToDeck`。
pub(crate) fn opponent_hand_to_deck(st: &mut GameState, id: u32, turn: i64) {
    let Some(e) = st.entities.get_mut(id) else {
        return;
    };
    if e.has(GameTag::IsUsingTradeOption) {
        let (card, created) = (e.latest_card().clone(), e.info.created);
        e.info.guessed_card_state = GuessedCardState::None;
        e.info.hidden = true;
        predict_unique(st, Side::Opponent, card, created);
        if let Some(b) = st.parser.blocks.current_mut() {
            b.is_tradeable_action = true;
        }
        predict_fabled(st, id);
    }
    touch(st, id, turn, |e| {
        e.info.returned = true;
        e.info.drawer_id = None;
        e.info.hidden = true;
        if !keeps_stored_cards(&e.card) {
            e.info.stored_cards.clear();
        }
    });
}

/// `playerMulligan` / `opponentMulligan` → `mulligan`。
pub(crate) fn mulligan(st: &mut GameState, side: Side, id: u32) {
    remove_first(&mut st.side_mut(side).starting_hand, id);
}

/// `Array.remove(_:)`：只移除第一个。
pub(crate) fn remove_first(list: &mut Vec<u32>, id: u32) {
    if let Some(i) = list.iter().position(|&x| x == id) {
        list.remove(i);
    }
}

// ---- 离开牌库 ----

/// `playerDraw` / `opponentDraw`。
pub(crate) fn draw(st: &mut GameState, side: Side, id: u32, turn: i64, drawer: Option<u32>) {
    record_draw(st, side, id, turn, drawer);
    if side == Side::Player {
        secrets::card_drawn(st);
    }
}

/// `Player.draw`（`drawer` 是哪张牌抽的，只记对手）。
fn record_draw(st: &mut GameState, side: Side, id: u32, turn: i64, drawer: Option<u32>) {
    if side == Side::Player {
        if st
            .entities
            .get(id)
            .is_some_and(|e| e.latest_card().is(cards::THE_COIN))
        {
            get(st, side, id, turn);
            return;
        }
        update_known_in_deck(st, side, id, i64::MAX);
        moved(st, id, turn);
    } else {
        let dealing = st.opponent_entity().is_some_and(|o| {
            o.tag(GameTag::MulliganState) == i64::from(Mulligan::Dealing.to_u32())
        });
        // 抽滤这类常规抽牌在黑名单里，不值得标；已有的来源保留。
        let drawer = drawer.filter(|&d| {
            let dbf = card_of(st, d).card().map(|c| c.dbf_id());
            dbf.is_none_or(|d| !hs_carddb::is_routine_draw_source(d))
        });
        touch(st, id, turn, |e| {
            if drawer.is_some() {
                e.info.drawer_id = drawer;
            }
            e.info.mulliganed |= dealing;
            e.info.hidden = true;
        });
    }
    let card = card_of(st, id);
    let p = st.side_mut(side);
    p.last_drawn_card = Some(card);
    if turn == 0 {
        p.starting_hand.push(id);
    }
}

/// `playerRemoveFromDeck` / `opponentRemoveFromDeck` → `removeFromDeck`。
pub(crate) fn remove_from_deck(st: &mut GameState, side: Side, id: u32, turn: i64) {
    touch(st, id, turn, |e| e.info.discarded = true);
    if side == Side::Opponent {
        predict_fabled(st, id);
    }
}

/// `playerDeckDiscard` / `opponentDeckDiscard` → `deckDiscard`。
pub(crate) fn deck_discard(st: &mut GameState, side: Side, id: u32, turn: i64) {
    update_known_in_deck(st, side, id, i64::MAX);
    remove_from_deck(st, side, id, turn);
}

// ---- 奥秘区 ----

/// `playerSecretPlayed` / `opponentSecretPlayed`。
pub(crate) fn secret_played(st: &mut GameState, side: Side, id: u32, from: Zone, turn: i64) {
    let Some(e) = st.entities.get(id) else {
        return;
    };
    if !e.is_secret() {
        let questline = e.has(GameTag::Questline);
        let questline_part = questline && e.tag(GameTag::QuestlinePart) > 1;
        let quest = (e.has(GameTag::Quest) || questline) && !questline_part;
        if quest || e.has(GameTag::Sidequest) {
            spell_from_hand(st, side, id, turn);
        } else if e.has(GameTag::Sigil) || e.has(GameTag::Objective) {
            spell_from_hand(st, side, id, turn);
            record_spell_school(st, side, id);
        }
        return;
    }
    match from {
        Zone::Deck => {
            update_known_in_deck(st, side, id, i64::MAX);
            moved(st, id, turn);
        }
        Zone::Hand => {
            spell_from_hand(st, side, id, turn);
            record_spell_school(st, side, id);
            if side == Side::Player {
                secrets::card_played(st, id);
            }
        }
        // 旧版还会按 `creatorId` 给无面谜题记下可能的奥秘（Player.swift:1174），但走到这里的调用
        // `creatorId` 都是 nil，从不生效。
        _ => touch(st, id, turn, |e| e.info.created = true),
    }
    if side == Side::Opponent {
        secrets::opponent_secret_played(st, id);
    }
}

fn spell_from_hand(st: &mut GameState, side: Side, id: u32, turn: i64) {
    moved(st, id, turn);
    if st.entities.get(id).is_some_and(Entity::has_card_id) {
        st.side_mut(side).spells_played.push(id);
    }
}

/// `playerSecretTrigger` / `opponentSecretTrigger`。
pub(crate) fn secret_triggered(st: &mut GameState, side: Side, id: u32) {
    let Some(e) = st.entities.get(id) else {
        return;
    };
    if !e.is_secret() {
        return;
    }
    if e.has_card_id() {
        st.side_mut(side).secrets_triggered.push(id);
    }
    if side == Side::Opponent {
        let turn = st.turn_number();
        moved(st, id, turn);
        secrets::triggered(st, id);
    }
}

/// `handleOpponentSecretRemove`。
pub(crate) fn opponent_secret_removed(st: &mut GameState, id: u32, turn: i64) {
    if st.entities.get(id).is_some_and(Entity::is_secret) {
        moved(st, id, turn);
        secrets::remove(st, id);
    }
}

// ---- 战场与拼点 ----

/// `playToGraveyard`。
pub(crate) fn play_to_graveyard(st: &mut GameState, side: Side, id: u32, turn: i64) {
    moved(st, id, turn);
    let Some(e) = st.entities.get(id) else {
        return;
    };
    if e.is_minion() {
        let deathrattle = e.has(GameTag::Deathrattle);
        let p = st.side_mut(side);
        p.deathrattles_played += u32::from(deathrattle);
        p.dead_minions.push(id);
    }
    secrets::died(st, side, id);
}

/// `playerJoust` / `opponentJoust` → `joustReveal`。
pub(crate) fn joust(st: &mut GameState, side: Side, id: u32) {
    let turn = st.turn_number();
    moved(st, id, turn);
    let card = card_of(st, id);
    let list = &mut st.side_mut(side).predicted_cards;
    if let Some(p) = list.iter_mut().find(|p| p.card == card) {
        p.turn = turn;
    } else if !card.is_any(&[
        cards::PRO_GAMER_ROCK,
        cards::PRO_GAMER_PAPER,
        cards::PRO_GAMER_SCISSORS,
    ]) {
        list.push(PredictedCard {
            card,
            turn,
            is_created: false,
        });
    }
    if side == Side::Opponent {
        predict_fabled(st, id);
    }
}
