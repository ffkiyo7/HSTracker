//! 我方记牌器（`Game.computePlayerTrackerModel`、`Player.playerTrackerSnapshot`）。

use hs_model::{CardRow, PlayerTrackerView, Zone};

use super::deck_list::{gifts_in_hand, known_deck_rows, sideboards};
use super::player_zones::zone_groups;
use super::rows::{
    RowGroupKey, counts, godfrey_rows, group_rows, listable, predicted_rows, sort_rows,
};
use super::zilliax;
use crate::state::{DeckSpec, Entity, GameState, SessionState, Side};

/// 我方记牌器。排队时只显示排队用的卡组，不看上一局留下的实体。
pub fn player_tracker(st: &GameState) -> PlayerTrackerView {
    if let SessionState::InQueue { deck, .. } = &st.session {
        let waiting = GameState {
            bound_deck: deck.clone(),
            settings: st.settings,
            ..GameState::default()
        };
        return in_game(&waiting);
    }
    in_game(st)
}

fn in_game(st: &GameState) -> PlayerTrackerView {
    let (top, bottom) = known_positions(st);
    let mut view = PlayerTrackerView {
        top,
        bottom,
        godfrey_cards: godfrey_rows(st, Side::Player),
        counts: counts(st, Side::Player),
        ..PlayerTrackerView::default()
    };
    match &st.bound_deck {
        None => view.cards = rows_without_deck(st),
        Some(deck) => {
            view.sideboards = sideboards(st, &deck.sideboards);
            if st.settings.group_cards_by_zone {
                view.groups = Some(grouped(st, deck));
            } else {
                view.cards = known_deck_rows(st, Side::Player, &deck.cards, &deck.sideboards);
            }
        }
    }
    view
}

fn grouped(st: &GameState, deck: &DeckSpec) -> hs_model::CardZoneGroups {
    let mut groups = zone_groups(st, Side::Player, &deck.cards);
    for rows in [&mut groups.deck, &mut groups.hand, &mut groups.played] {
        zilliax::assemble(rows, &deck.sideboards);
        sort_rows(rows);
    }
    groups
}

/// 牌库顶与牌库底的已知牌，按位置从上到下。
fn known_positions(st: &GameState) -> (Vec<CardRow>, Vec<CardRow>) {
    let mut placed: Vec<&Entity> = st
        .side_in_zone(Side::Player, Zone::Deck)
        .filter(|e| e.info.deck_index != 0)
        .collect();
    placed.sort_by_key(|e| std::cmp::Reverse(e.info.deck_index));
    placed
        .into_iter()
        .map(|e| CardRow {
            count: 1,
            deck_list_index: Some(e.info.deck_index),
            // 卡库里没有的牌旧版给一张空卡。
            ..CardRow::new(e.card.known().map_or_else(Default::default, Into::into))
        })
        .partition(|r| r.deck_list_index > Some(0))
}

/// 没有卡组时的列表（`playerCardListWithoutDeck`）：只列见过的牌。
fn rows_without_deck(st: &GameState) -> Vec<CardRow> {
    let id = st.player.id;
    let seen = st.revealed_entities(Side::Player).filter(|e| {
        let stolen = e.is_stolen();
        let ours = e.info.original_controller == id;
        (!e.info.created || e.info.original_entity_was_created == Some(false))
            && (e.is_minion() || e.is_spell() || e.is_weapon() || e.is_hero())
            && ((!e.is_in_zone(Zone::Deck) && (!stolen || ours)) || (stolen && ours))
    });
    let mut rows = group_rows(seen.filter_map(|e| {
        let key = RowGroupKey {
            created: e.is_stolen() && e.info.original_controller != id,
            ..RowGroupKey::new(listable(&e.card)?)
        };
        // 旧版读的是一个从没赋过值的字段，恒不高亮（12-13 拍板：修）。
        Some((key, e.is_in_zone(Zone::Hand) && e.is_controlled_by(id)))
    }));
    rows.extend(gifts_in_hand(st, Side::Player));
    rows.extend(group_rows(
        st.side_in_zone(Side::Player, Zone::Deck).filter_map(|e| {
            let key = RowGroupKey {
                created: e.info.created || e.is_stolen(),
                hidden: true,
                extra_info: e.extra_info(),
                ..RowGroupKey::new(listable(&e.card)?)
            };
            Some((key, false))
        }),
    ));
    rows.extend(predicted_rows(st, Side::Player, true));
    sort_rows(&mut rows);
    rows
}
