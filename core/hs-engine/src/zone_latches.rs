//! Fork 区域锁存（`HSTracker/Fork/TagChangeActions+ZoneLatches.swift:14-76`）。

use hs_model::{GameTag, Zone};

use crate::cards;
use crate::state::{Entity, GameState};

/// `updateZoneLatches`：每次 ZONE 变化在 `zoneChange` 之后调用。
pub(crate) fn update_zone_latches(st: &mut GameState, id: u32, value: i64) {
    let Some(entity) = st.entities.get_mut(id) else {
        return;
    };
    // 开局放进 SETASIDE 的卡后来真的进了牌库，从此就是普通的牌库复制品。
    if value == i64::from(Zone::Deck.to_u32()) {
        entity.was_set_aside_at_setup = false;
    }
    // 2.9：进入战场时是哪张卡。
    if value == i64::from(Zone::Play.to_u32()) {
        let latest: Box<str> = Box::from(entity.latest_card_id());
        entity.card_id_on_entering_play = Some(latest);
    }
    mark_shuffled_into_deck(st, id);
}

fn is_far_sight(entity: Option<&Entity>) -> bool {
    entity.is_some_and(|e| {
        let c = &*e.card_id;
        c == cards::FAR_SIGHT || c == cards::FAR_SIGHT_CORE || c == cards::FAR_SIGHT_VANILLA
    })
}

/// `markShuffledIntoDeck`：在 `zone` / `creator` / `displayed_creator` 三处都要调用。
pub(crate) fn mark_shuffled_into_deck(st: &mut GameState, id: u32) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    if entity.was_shuffled_into_deck {
        return;
    }
    if !entity.is_in_zone(Zone::Deck) || !entity.info.created {
        return;
    }
    let creator = entity.tag(GameTag::Creator);
    let displayed = entity.tag(GameTag::DisplayedCreator);
    if is_far_sight(st.entities.get_i64(creator)) || is_far_sight(st.entities.get_i64(displayed)) {
        return;
    }
    let creator_id = if creator > 0 { creator } else { displayed };
    if creator_id <= 0 || creator_id == i64::from(entity.id) {
        return;
    }
    if !st
        .entities
        .get_i64(creator_id)
        .is_some_and(Entity::has_card_id)
    {
        return;
    }
    if let Some(e) = st.entities.get_mut(id) {
        e.was_shuffled_into_deck = true;
    }
}

/// `markSetAsideAtSetup`：开局阶段直接创建进 SETASIDE。
pub(crate) fn mark_set_aside_at_setup(entity: &mut Entity, value: i64) {
    if value != i64::from(Zone::Setaside.to_u32()) {
        return;
    }
    entity.was_set_aside_at_setup = true;
}
