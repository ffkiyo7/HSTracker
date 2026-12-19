//! 计数器视图（T3-03）：从 [`crate::GameState`] 凑出 `hs_rules::counters` 要的上下文。

use std::collections::BTreeSet;

use hs_carddb::{CardClass, CardIdx};
use hs_model::{EntityCardRef, Side, Zone};
use hs_rules::counters::{CounterView, ViewInput};

use crate::GameState;

/// 双方各 66 个计数器的视图（`[我方, 对手]`），各按 id 升序。不可见的也在内，由调用方按 `visible` 筛。
///
/// `legal` 是当前赛制的合法卡；`None` 时照抄旧版离线的结果（全当不合法），见 [`ViewInput`]。
pub fn counters(st: &GameState, legal: Option<&BTreeSet<CardIdx>>) -> [Vec<CounterView>; 2] {
    let input = counter_input(st, legal);
    [Side::Player, Side::Opponent].map(|side| st.rules.counters.views(side, &input))
}

/// 计数器视图的上下文。单独取某一个计数器时配 `Counters::view` 用。
///
/// 每个采样点都要算，所以实体表只走一遍，先看便宜的条件（有没有卡、在哪个区）再判归属。
pub fn counter_input<'a>(st: &'a GameState, legal: Option<&'a BTreeSet<CardIdx>>) -> ViewInput<'a> {
    let mut known: Vec<CardIdx> = st
        .bound_deck
        .iter()
        .flat_map(|d| {
            d.cards
                .iter()
                .chain(d.sideboards.iter().flat_map(|s| &s.cards))
        })
        .filter_map(|c| c.card.known())
        .collect();
    let mut heroes = [None, None];
    let mut opponent_generated = Vec::new();
    for e in st.entities.iter() {
        // `playerEntities` 不含还有排队标签的实体；没有卡、不是造出来的、也不是英雄，下面三项都用不上
        if e.info.has_outstanding_tag_changes
            || (e.card.is_none() && !e.info.created && !e.is_hero())
        {
            continue;
        }
        let zone = e.current_zone();
        // `inDeckOrKnown`（`BaseCounter.swift:223-249`）：我方见过原始区域且不在除外区 / 坟场的实体、
        // 最近给我方的选项；套牌与备牌在上面
        if let Some(card) = e.card.known()
            && ((e.info.original_zone.is_some()
                && !matches!(zone, Zone::Setaside | Zone::Graveyard))
                || st.hooks.offered_entity_ids.contains(&e.id))
            && st.is_controlled_by_side(e, Side::Player)
        {
            known.push(card);
        }
        if zone == Zone::Play && e.is_hero() {
            for (slot, side) in heroes.iter_mut().zip([Side::Player, Side::Opponent]) {
                if slot.is_none() && st.is_controlled_by_side(e, side) {
                    *slot = Some(e.card.clone());
                }
            }
        }
        if e.info.created
            && matches!(zone, Zone::Hand | Zone::Play | Zone::Deck)
            && st.is_controlled_by_side(e, Side::Opponent)
            && let Some(creator) = st.entities.get_i64(e.creator_id())
            && let Some(creator) = creator.card.known()
        {
            opponent_generated.push((&e.card, creator));
        }
    }
    ViewInput {
        is_traditional: st.is_traditional_match(),
        known: known.into_iter().collect(),
        legal,
        classes: [&st.player, &st.opponent].map(|p| p.original_class.as_deref().and_then(class)),
        heroes: heroes.map(|h| h.unwrap_or(EntityCardRef::None)),
        opponent_deck_copied: st.opponent.id > 0
            && st
                .hooks
                .controllers_with_deck_copied_from_enemy
                .contains(&st.opponent.id),
        opponent_generated,
    }
}

/// `CardClass(rawValue:)`：`original_class` 存的是小写的 Swift 枚举名。
fn class(name: &str) -> Option<CardClass> {
    (0..=14)
        .map(CardClass::from_u32)
        .find(|c| c.swift_name() == Some(name))
}
