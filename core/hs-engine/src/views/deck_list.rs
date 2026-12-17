//! 不分区的列表（对着一副已知卡组扣牌）与备牌（`Player.swift:505-542,641-868`）。

use std::collections::{BTreeMap, BTreeSet};

use hs_carddb::CardIdx;
use hs_model::{CardRow, EntityCardRef, GameTag, SideboardView, Zone};

use super::rows::{RowGroupKey, group_rows, listable, predicted_rows, sort_rows};
use super::zilliax;
use crate::state::{DeckCard, DeckSideboard, Entity, GameState, Side};

/// 列表里记哪张牌。我方的奇利亚斯按本体记。
fn list_card(side: Side, card: &EntityCardRef) -> Option<CardIdx> {
    let card = listable(card)?;
    Some(match side {
        Side::Player => zilliax::base_card(card),
        Side::Opponent => card,
    })
}

/// 手里有哪些牌。
fn cards_in_hand(st: &GameState, side: Side) -> BTreeSet<CardIdx> {
    st.side_in_zone(side, Zone::Hand)
        .filter_map(|e| list_card(side, &e.card))
        .collect()
}

/// 手里的礼物（`createdCardsInHand`）。
pub(super) fn gifts_in_hand(st: &GameState, side: Side) -> Vec<CardRow> {
    if !st.settings.show_player_get {
        return Vec::new();
    }
    let gifts = st
        .side_in_zone(side, Zone::Hand)
        .filter(|e| e.info.created || e.is_stolen());
    group_rows(gifts.filter_map(|e| {
        let key = RowGroupKey {
            created: true,
            ..RowGroupKey::new(list_card(side, &e.card)?)
        };
        Some((key, true))
    }))
}

/// 牌库里的衍生牌（`getDeckState` / `getOpponentDeckState` 的 `createdCardsInDeck`）。
fn created_in_deck(st: &GameState, side: Side, hand: &BTreeSet<CardIdx>) -> Vec<CardRow> {
    let id = st.side(side).id;
    let keep = |e: &&Entity| {
        e.is_in_zone(Zone::Deck)
            && e.has_card_id()
            && (e.info.created || e.is_stolen())
            && match side {
                Side::Player => e.is_controlled_by(id),
                Side::Opponent => e.info.original_controller == id && !e.info.hidden,
            }
    };
    let hero = st
        .side_in_zone(side, Zone::Play)
        .find(|e| e.is_hero())
        .filter(|_| side == Side::Player);
    if hero.is_some_and(|h| h.tag(GameTag::DemonPortalDeck) != 0) {
        return Vec::new();
    }
    let entities = match side {
        Side::Player => st.side_in_zone(side, Zone::Deck).filter(keep).collect(),
        Side::Opponent => st.revealed_entities(side).filter(keep).collect::<Vec<_>>(),
    };
    let mut rows = group_rows(entities.into_iter().filter_map(|e| {
        let card = list_card(side, &e.card)?;
        let key = RowGroupKey {
            created: true,
            discarded: e.info.discarded,
            extra_info: e.extra_info(),
            ..RowGroupKey::new(card)
        };
        Some((key, hand.contains(&card)))
    }));
    for row in &mut rows {
        row.was_discarded = false;
    }
    rows
}

/// 已公开、已经离开牌库的套牌牌（`revealedNotInDeck`）。
fn left_the_deck(st: &GameState, side: Side) -> impl Iterator<Item = CardIdx> + '_ {
    let id = st.side(side).id;
    st.revealed_entities(side)
        .filter(move |e| {
            (!e.info.created || e.info.original_entity_was_created == Some(false))
                && e.is_playable_card()
                && !(side == Side::Opponent && e.is_in_zone(Zone::Cosmetic))
                && (!e.is_in_zone(Zone::Deck) || e.is_stolen())
                && e.info.original_controller == id
                && !e.info.hidden
        })
        .filter_map(move |e| list_card(side, &e.card))
}

/// 对着已知卡组的一整条列表。
pub(super) fn known_deck_rows(
    st: &GameState,
    side: Side,
    deck: &[DeckCard],
    sideboards: &[DeckSideboard],
) -> Vec<CardRow> {
    let hand = cards_in_hand(st, side);
    let mut remaining: BTreeMap<CardIdx, u32> = BTreeMap::new();
    for c in deck {
        if let Some(card) = listable(&c.card) {
            *remaining.entry(card).or_default() += c.count;
        }
    }
    let mut removed = BTreeSet::new();
    for card in left_the_deck(st, side) {
        if let Some(n) = remaining.get_mut(&card) {
            *n = n.saturating_sub(1);
        }
        removed.insert(card);
    }
    let row = |card: CardIdx, count: u32| CardRow {
        count: i32::try_from(count).unwrap_or(i32::MAX),
        highlight_in_hand: hand.contains(&card),
        ..CardRow::new(card.into())
    };

    let mut rows = created_in_deck(st, side, &hand);
    rows.extend(
        remaining
            .into_iter()
            .filter(|&(_, n)| n > 0)
            .map(|(card, n)| row(card, n)),
    );
    let in_deck: BTreeSet<CardIdx> = rows.iter().filter_map(|r| r.card.known()).collect();
    let not_listed = |r: &CardRow| r.card.known().is_none_or(|c| !in_deck.contains(&c));
    rows.extend(
        predicted_rows(st, side, false)
            .into_iter()
            .filter(not_listed),
    );
    if !st.settings.remove_cards_from_deck {
        rows.extend(removed.into_iter().map(|c| row(c, 0)).filter(not_listed));
    } else if st.settings.highlight_cards_in_hand {
        // 旧版连对手的列表也拿我方卡组来找「手里还有哪些」，照抄。
        let ours = st.bound_deck.iter().flat_map(|d| &d.cards);
        let held = ours
            .filter_map(|c| listable(&c.card))
            .filter(|c| hand.contains(c));
        rows.extend(held.map(|c| row(c, 0)).filter(not_listed));
    }
    rows.extend(gifts_in_hand(st, side));
    zilliax::assemble(&mut rows, sideboards);
    sort_rows(&mut rows);
    rows
}

/// 备牌（`getPlayerSideboards`）。
///
/// 旧版想扣掉已经从 E.T.C. 备牌里取走的牌，但判断条件要求同一个实体既生在手里又生在牌库里，
/// 永远不成立，所以从来没有扣过；照抄。
pub(super) fn sideboards(st: &GameState, sideboards: &[DeckSideboard]) -> Vec<SideboardView> {
    let hand: BTreeSet<CardIdx> = st
        .side_in_zone(Side::Player, Zone::Hand)
        .filter_map(|e| listable(&e.card))
        .collect();
    let mut views: Vec<SideboardView> = sideboards
        .iter()
        .map(|s| {
            let cards = s.cards.iter().filter(|c| c.count > 0);
            let mut cards: Vec<CardRow> = cards
                .filter_map(|c| {
                    let card = listable(&c.card)?;
                    Some(CardRow {
                        count: i32::try_from(c.count).unwrap_or(i32::MAX),
                        highlight_in_hand: hand.contains(&card),
                        ..CardRow::new(card.into())
                    })
                })
                .collect();
            sort_rows(&mut cards);
            SideboardView {
                owner: s.owner.clone(),
                cards,
            }
        })
        .collect();
    views.sort_by(|a, b| a.owner.log_id().cmp(&b.owner.log_id()));
    views
}
