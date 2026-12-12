//! 标签变化里的卡牌特例（`TagChangeActions.swift:285-557,774-916,1581-1588`）。

use hs_model::{EntityCardRef, GameTag, Mulligan, Step, Zone};

use crate::cards;
use crate::player_events::{predict_unique, predict_whole_fabled_group, remove_first};
use crate::state::{Entity, GameState, GuessedCardState, Side, StoredCard};

fn block_card_is(st: &GameState, card: hs_model::CardIdx) -> bool {
    st.parser.blocks.current().is_some_and(|b| b.card_is(card))
}

fn parent_card_is(st: &GameState, card: hs_model::CardIdx) -> bool {
    st.parser.blocks.parent().is_some_and(|b| b.card_is(card))
}

/// `COPIED_FROM_ENTITY_ID`：我方拿到的复制品反过来说明原件是什么（`onCardCopy`）。
pub(crate) fn card_copy(st: &mut GameState, id: u32, value: i64) {
    let (Some(entity), Some(block)) = (st.entities.get(id), st.parser.blocks.current()) else {
        return;
    };
    let block_card = block.card.clone();
    let Some(target_id) = st.entities.get_i64(value).map(|t| t.id) else {
        return;
    };
    let latest = entity.latest_card().clone();
    let creator_dbid = entity.tag(GameTag::CreatorDbid);
    let opponents = st.is_controlled_by_side(entity, Side::Opponent);
    let ours = st.is_controlled_by_side(entity, Side::Player);
    dredge(st, id, target_id);
    if opponents {
        return;
    }
    if creator_dbid == cards::SUSPICIOUS_MYSTERY_DBF_ID {
        // 来源是“可疑”类悬念（`SUSPICIOUS_MYSTERY_DBF_ID`）：不能泄露是哪张。
        return;
    }
    // 梦魇供能 / 似曾相识：原件在对手手里，只说明“对手牌组里有”，不能认到具体那张手牌上。
    let leaks = block_card.is(cards::NIGHTMARE_FUEL)
        || (parent_card_is(st, cards::NIGHTMARE_FUEL) && block_card.is(cards::DARK_GIFT))
        || block_card.is(cards::DEJA_VU);
    let Some(target) = st.entities.get_mut(target_id) else {
        return;
    };
    if leaks && ours {
        target.card = EntityCardRef::None;
        if !latest.is_none() {
            predict_unique(st, Side::Opponent, latest, false);
        }
        return;
    }
    if target.card.is_none() {
        target.card = latest;
        target.info.guessed_card_state = GuessedCardState::Guessed;
        if creator_dbid == cards::KEYMASTER_ALABASTER_DBF_ID {
            target.info.hidden = false;
        }
    }
}

/// `LINKED_ENTITY`（`linkedEntity`）。
pub(crate) fn linked_entity(st: &mut GameState, id: u32, value: i64) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let Some(target_id) = st.entities.get_i64(value).map(|t| t.id) else {
        return;
    };
    let card = entity.card.clone();
    let dark_gift = card.is(cards::DARK_GIFT);
    let ours = st.is_controlled_by_side(entity, Side::Player);
    let opponents = st.is_controlled_by_side(entity, Side::Opponent);
    // 高空眼线：源卡已知、目标未知时回填。旧版条件写反了恒不成立，12-12 拍板修正。
    let eyes_in_the_sky = st.parser.blocks.current().is_some_and(|b| {
        b.is_type("POWER")
            && st
                .entities
                .get(b.source_entity_id)
                .is_some_and(|e| e.card.is(cards::EYES_IN_THE_SKY))
    });
    let hides_dark_gift =
        parent_card_is(st, cards::NIGHTMARE_LORD_XAVIUS) && dark_gift && opponents;
    let hides_fuel = (block_card_is(st, cards::NIGHTMARE_FUEL)
        || parent_card_is(st, cards::NIGHTMARE_FUEL) && dark_gift)
        && ours;
    let Some(target) = st.entities.get_mut(target_id) else {
        return;
    };
    if eyes_in_the_sky && !card.is_none() && target.card.is_none() {
        target.card = card;
        target.info.guessed_card_state = GuessedCardState::Guessed;
    }
    if hides_dark_gift {
        target.info.revealed_on_history = false;
        target.info.hidden = true;
        return;
    }
    if hides_fuel {
        target.card = EntityCardRef::None;
        return;
    }
    dredge(st, id, target_id);
}

/// 探底（`onDredge`）：我方看到的三张从牌库底往上数。
fn dredge(st: &mut GameState, id: u32, target_id: u32) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let target = i64::from(target_id);
    if entity.tag(GameTag::LinkedEntity) != target
        || entity.tag(GameTag::CopiedFromEntityId) != target
        || !st.is_controlled_by_side(entity, Side::Player)
        || !(entity.is_in_zone(Zone::Setaside) || entity.is_in_zone(Zone::Deck))
    {
        return;
    }
    let source = entity.tag(GameTag::Creator);
    if source == 0 || !st.entities.get_i64(source).is_some_and(Entity::has_dredge) {
        return;
    }
    // 别的牌自动施放的探底不给我方看。
    let hidden_cast = st.parser.blocks.parent().is_some_and(|b| {
        b.card
            .is_any(&[cards::CONVOKE_THE_SPIRITS, cards::PUZZLE_BOX])
    });
    let Some(block) = st.parser.blocks.current_mut() else {
        return;
    };
    if block.dredge_counter == 0 {
        st.hooks.dredge_counter += 3;
    }
    if hidden_cast {
        return;
    }
    let index = st.hooks.dredge_counter - block.dredge_counter;
    block.dredge_counter += 1;
    if let Some(t) = st.entities.get_mut(target_id) {
        t.info.deck_index = -index;
    }
}

/// `MULLIGAN_STATE`：双方换牌都结束后，公开之前压着的对手开局效果。
pub(crate) fn mulligan_state(st: &mut GameState, id: u32, value: i64) {
    if value != i64::from(Mulligan::Done.to_u32())
        || !st.entities.contains(id)
        || !st.is_mulligan_done()
    {
        return;
    }
    let pending: Vec<u32> = st
        .entities
        .iter()
        .filter(|e| e.info.pending_start_of_game_reveal)
        .map(|e| e.id)
        .collect();
    for id in pending {
        reveal_start_of_game(st, id);
    }
}

fn reveal_start_of_game(st: &mut GameState, id: u32) {
    let Some(e) = st.entities.get_mut(id) else {
        return;
    };
    e.info.pending_start_of_game_reveal = false;
    e.info.guessed_card_state = GuessedCardState::Revealed;
    if st
        .entities
        .get(id)
        .is_some_and(|e| st.is_controlled_by_side(e, Side::Opponent))
    {
        predict_whole_fabled_group(st, id);
    }
}

/// `WHIZBANG_DECK_ID`。
pub(crate) fn whizbang_deck_id(st: &mut GameState, id: u32, value: i64) {
    if value == 0 {
        return;
    }
    let Some(e) = st.entities.get(id) else {
        return;
    };
    if e.is_controlled_by(st.player.id) {
        st.player.is_playing_whizbang = true;
    } else if e.is_controlled_by(st.opponent.id) {
        st.opponent.is_playing_whizbang = true;
    }
}

/// 裂魂者阿扎莉娜：开局把对方的牌复制进自己牌组。此时双方 id 可能还没定，存原始控制者。
pub(crate) fn azalina_copy(st: &mut GameState, id: u32, creator: i64) {
    if !st
        .entities
        .get_i64(creator)
        .is_some_and(|c| c.card.is(cards::AZALINA_SOULSEVER))
    {
        return;
    }
    let controller = st
        .entities
        .get(id)
        .map_or(0, |e| e.tag(GameTag::Controller));
    if controller > 0 {
        st.hooks
            .controllers_with_deck_copied_from_enemy
            .insert(controller);
    }
}

/// 灵质处决的灵质：隐藏地建在 SETASIDE，只有 `DISPLAYED_CREATOR` 能认出它。
pub(crate) fn ectoplasm(st: &mut GameState, id: u32, creator: i64) {
    if creator == 0
        || !st
            .entities
            .get_i64(creator)
            .is_some_and(|c| c.card.is(cards::SLIME_EM))
    {
        return;
    }
    let Some(e) = st.entities.get_mut(id) else {
        return;
    };
    if e.card.is_none() {
        e.card = cards::ECTOPLASM.into();
        e.info.guessed_card_state = GuessedCardState::Guessed;
    } else if !e.card.is(cards::ECTOPLASM) {
        return;
    }
    if e.info.stored_cards.is_empty()
        && let Some(minions) = st.hooks.slimed_minions.get(&e.tag(GameTag::Controller))
    {
        e.info
            .stored_cards
            .extend(minions.iter().cloned().map(StoredCard::Card));
    }
}

/// `FORGE_REVEALED`：对手锻造了这张手牌。
pub(crate) fn forge_revealed(st: &mut GameState, id: u32) {
    let opponent_id = st.opponent.id;
    if let Some(e) = st.entities.get_mut(id)
        && e.is_controlled_by(opponent_id)
        && e.is_in_zone(Zone::Hand)
    {
        e.info.forged = true;
        e.info.hidden = false;
    }
}

/// `PREPARE_REVEALED`：对手准备了这张手牌，每次减费递增。
pub(crate) fn prepare_revealed(st: &mut GameState, id: u32, value: i64, prev: i64) {
    let opponent_id = st.opponent.id;
    if prev <= value
        && let Some(e) = st.entities.get_mut(id)
        && e.is_controlled_by(opponent_id)
        && e.is_in_zone(Zone::Hand)
    {
        e.info.prepared = value + 1;
        e.info.cost_reduction += e.info.prepared;
        e.info.hidden = false;
    }
}

/// `REVEALED`（`onRevealed`）。
pub(crate) fn revealed(st: &mut GameState, id: u32) {
    let Some(e) = st.entities.get(id) else {
        return;
    };
    let opponents = st.is_controlled_by_side(e, Side::Opponent);
    let block = st.parser.blocks.current();
    let hide = block.is_some_and(|b| b.hide_show_entities) && opponents;
    // 照抄旧版：`trigger_keyword` 实际存的是 `EffectCardId=`，前半句从不成立，只靠步骤判断。
    let start_of_game = block
        .is_some_and(|b| b.trigger_keyword.as_deref() == Some("START_OF_GAME_KEYWORD"))
        || st
            .game_entity()
            .is_some_and(|g| g.tag(GameTag::Step) <= i64::from(Step::BeginMulligan.to_u32()));
    let known_bulb =
        block_card_is(st, cards::CULTIVATING_SPRITE) && e.card.is(cards::BLOOMING_BULB);
    let mulligan_done = st.is_mulligan_done();
    let Some(e) = st.entities.get_mut(id) else {
        return;
    };
    e.info.hidden = !known_bulb && (hide || (start_of_game && opponents));
    if !start_of_game {
        return;
    }
    if opponents && !mulligan_done {
        e.info.pending_start_of_game_reveal = true;
    } else {
        reveal_start_of_game(st, id);
    }
}

/// `PARENT_CARD`：星舰部件装上（值为星舰实体）或发射（值清零）。
pub(crate) fn parent_card(st: &mut GameState, id: u32, value: i64, prev: i64) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    let card = entity.card.clone();
    let side = st.side_of(entity);
    if let Some(parent) = st.entities.get_i64_mut(value) {
        if !card.is_none() {
            parent.info.stored_cards.push(StoredCard::Card(card));
        }
        return;
    }
    // 每个部件都会清一次，一个块只记一次发射。
    let Some(block) = st.parser.blocks.current() else {
        return;
    };
    let launches = block.is_type("POWER")
        && block
            .card
            .known()
            .is_some_and(|c| cards::is_starship(c) || c == cards::THE_EXODAR);
    if st.hooks.starship_launch_block_ids.contains(&block.id) || !launches {
        return;
    }
    let Some(starship) = st.entities.get_i64(prev) else {
        return;
    };
    let mut launched = vec![starship.card.clone()];
    launched.extend(starship.info.stored_cards.iter().filter_map(|c| match c {
        StoredCard::Card(c) if !c.is_any(&[cards::LAUNCH_STARSHIP, cards::ABORT_LAUNCH]) => {
            Some(c.clone())
        }
        _ => None,
    }));
    st.hooks.starship_launch_block_ids.push(block.id);
    st.side_mut(side).launched_starships.append(&mut launched);
}

/// `CANT_PLAY`：被反制，从打出记录里去掉。
pub(crate) fn cant_play(st: &mut GameState, id: u32) {
    let Some(side) = st.entities.get(id).map(|e| st.side_of(e)) else {
        return;
    };
    let p = st.side_mut(side);
    for list in [
        &mut p.cards_played_this_match,
        &mut p.cards_played_this_turn,
        &mut p.spells_played,
        &mut p.spells_played_on_friendly,
        &mut p.spells_played_on_enemy,
    ] {
        remove_first(list, id);
    }
}

/// `IMMOLATESTAGE`：燃尽的手牌被换成别的牌，旧卡不再可信。
pub(crate) fn immolate_stage(st: &mut GameState, id: u32, value: i64) {
    if value == 4
        && let Some(e) = st.entities.get_mut(id)
        && !e.card.is(cards::THE_COIN)
    {
        e.clear_card();
    }
}

/// `TURN`：轮到谁，谁的英雄技能就恢复可用。
pub(crate) fn turn(st: &mut GameState) {
    if !st.setup_done {
        return;
    }
    let Some(ours) = st.player_entity().map(|p| p.has(GameTag::CurrentPlayer)) else {
        return;
    };
    if ours {
        st.hooks.player_used_hero_power = false;
    } else {
        st.hooks.opponent_used_hero_power = false;
    }
}
