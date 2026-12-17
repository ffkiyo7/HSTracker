//! 对手记牌器（`Game.computeOpponentTrackerModel`、`Player.opponentCardList`）。

use hs_model::{CardRow, GameTag, GuessedCardState, OpponentTrackerView, Zone};

use super::deck_list::known_deck_rows;
use super::player_zones::zone_groups;
use super::rows::{
    RowGroupKey, counts, godfrey_rows, group_rows, listable, predicted_rows, sort_rows,
};
use crate::cards;
use crate::state::{Entity, GameState, Side};

/// `CardIds.hiddenCardidPrefixes`：对决模式的测试牌。
const HIDDEN_CARD_ID_PREFIX: &str = "PVPDR_TEST_";

/// 对手记牌器。
pub fn opponent_tracker(st: &GameState) -> OpponentTrackerView {
    let mut view = OpponentTrackerView {
        godfrey_cards: godfrey_rows(st, Side::Opponent),
        counts: counts(st, Side::Opponent),
        ..OpponentTrackerView::default()
    };
    if st.game_ended && st.settings.clear_trackers_end {
        return view;
    }
    match &st.known_opponent_deck {
        None => view.cards = revealed_rows(st),
        Some(deck) => {
            view.cards = known_deck_rows(st, Side::Opponent, deck, &[]);
            if st.settings.group_cards_by_zone {
                let mut groups = zone_groups(st, Side::Opponent, deck);
                for rows in [&mut groups.deck, &mut groups.hand, &mut groups.played] {
                    sort_rows(rows);
                }
                view.groups = Some(groups);
            }
        }
    }
    view
}

/// 没有链接对手卡组时的列表：见过的牌加上推测的牌。
fn revealed_rows(st: &GameState) -> Vec<CardRow> {
    let id = st.opponent.id;
    let shown = st
        .revealed_entities(Side::Opponent)
        .filter(|e| is_listed(st, e));
    let mut rows = group_rows(shown.filter_map(|e| {
        let transformed = !e.info.original_card.is_none();
        let card = if transformed {
            &e.info.original_card
        } else {
            &e.card
        };
        let not_played_yet = e.is_in_zone(Zone::Hand)
            || e.is_in_zone(Zone::Deck)
            || (e.is_in_zone(Zone::Setaside) && is_guessed(e));
        let key = RowGroupKey {
            card: listable(card)?,
            created: e.info.created || (e.is_stolen() && e.info.original_controller != id),
            hidden: not_played_yet && e.is_controlled_by(id),
            discarded: e.info.discarded && st.settings.highlight_discarded,
            extra_info: e.extra_info(),
        };
        Some((key, false))
    }));
    rows.extend(predicted_rows(st, Side::Opponent, true));
    sort_rows(&mut rows);
    rows
}

fn is_guessed(e: &Entity) -> bool {
    e.info.guessed_card_state == GuessedCardState::Guessed
}

fn is_listed(st: &GameState, e: &Entity) -> bool {
    let info = &e.info;
    let in_hand_or_deck = e.is_in_zone(Zone::Hand) || e.is_in_zone(Zone::Deck);
    let made_in_hand_or_deck = matches!(info.original_zone, Some(Zone::Hand | Zone::Deck));
    let from_opponent = info.original_controller == st.opponent.id
        && (!info.created || (st.settings.show_opponent_created && made_in_hand_or_deck));
    let secret_to_us = info.guessed_card_state == GuessedCardState::None && info.hidden;
    let hidden_test_card = e
        .card
        .log_id()
        .is_some_and(|id| id.starts_with(HIDDEN_CARD_ID_PREFIX));
    let dungeon_passive =
        e.has(GameTag::DungeonPassiveBuff) && e.tag(GameTag::Zone) == removed_from_game();
    // 疫病之类抽到就移进 SETASIDE，列表只留还在牌库里的。
    let set_aside = info.created
        && e.is_in_zone(Zone::Setaside)
        && (!is_guessed(e) || e.card.is_any(cards::CAST_WHEN_DRAWN));
    !secret_to_us
        && (e.is_playable_card() || !e.has(GameTag::Cardtype))
        && !e.is_in_zone(Zone::Cosmetic)
        && (e.tag(GameTag::Creator) == 1 || from_opponent || in_hand_or_deck)
        && !hidden_test_card
        && !dungeon_passive
        && !set_aside
}

fn removed_from_game() -> i64 {
    i64::from(Zone::Removedfromgame.to_u32())
}
