//! 回合切换时的卡牌特例（`Game.swift:2987-3001,3076-3141,3271-3275,3436-3440`）。

use hs_model::{ExtraInfo, GameTag, Zone};

use crate::state::{GameState, PlayerTurn, Side};
use crate::{cards, secrets};

/// `handleTurnStart` 里改状态的部分：新回合开始 = 对方回合结束。
pub(crate) fn handle_turn_start(st: &mut GameState, turn: PlayerTurn) {
    let ended = if turn.is_player {
        Side::Opponent
    } else {
        Side::Player
    };
    if ended == Side::Opponent {
        thaurissan(st);
    }
    incindius(st, ended, turn.turn - 1);
    // `Player.onTurnEnd()`。
    let p = st.side_mut(ended);
    p.cards_played_last_turn = std::mem::take(&mut p.cards_played_this_turn);
    secrets::turn_start(st, turn.is_player);
}

/// `handleOpponentHandCostReduction(value:)`。
pub(crate) fn reduce_opponent_hand_cost(st: &mut GameState, value: i64) {
    for id in hand_ids(st) {
        if let Some(e) = st.entities.get_mut(id) {
            e.info.cost_reduction += value;
        }
    }
}

/// `resetOpponentHandCostReduction()`。
pub(crate) fn reset_opponent_hand_cost(st: &mut GameState) {
    for id in hand_ids(st) {
        if let Some(e) = st.entities.get_mut(id) {
            e.info.cost_reduction = 0;
        }
    }
}

fn hand_ids(st: &GameState) -> Vec<u32> {
    st.side_in_zone(Side::Opponent, Zone::Hand)
        .map(|e| e.id)
        .collect()
}

/// 索瑞森大帝：对手回合结束，每个没被沉默的大帝让对手手牌减 1 费。
fn thaurissan(st: &mut GameState) {
    let n = st
        .side_in_zone(Side::Opponent, Zone::Play)
        .filter(|e| {
            e.card
                .is_any(&[cards::EMPEROR_THAURISSAN, cards::EMPEROR_THAURISSAN_WONDERS])
                && !e.has(GameTag::Silenced)
        })
        .count();
    if n > 0 {
        reduce_opponent_hand_cost(st, n as i64);
    }
}

/// 伊辛迪奥斯：回合结束，场上每个让牌库里的每张爆发 +1。
fn incindius(st: &mut GameState, side: Side, turn: i64) {
    let n = st
        .side_in_zone(side, Zone::Play)
        .filter(|e| e.card.is(cards::INCINDIUS))
        .count();
    if n == 0 {
        return;
    }
    let eruptions: Vec<u32> = st
        .side_in_zone(side, Zone::Deck)
        .filter(|e| e.card.is(cards::INCINDIUS_ERUPTION))
        .map(|e| e.id)
        .collect();
    for id in eruptions {
        let Some(e) = st.entities.get_mut(id) else {
            continue;
        };
        for _ in 0..n {
            e.info.stored_extra_info = match e.info.stored_extra_info {
                ExtraInfo::Incindius {
                    turn_played,
                    counter,
                } => ExtraInfo::Incindius {
                    turn_played,
                    counter: counter.saturating_add(1),
                },
                _ => ExtraInfo::Incindius {
                    turn_played: i32::try_from(turn).unwrap_or(i32::MAX),
                    counter: 1,
                },
            };
        }
    }
}

/// `handleMotherCostReduction`：目标越近减得越多（`5 - 距离`）。
pub(crate) fn mother(st: &mut GameState, id: u32) {
    let Some(entity) = st.entities.get(id) else {
        return;
    };
    if !entity.card.is(cards::MOTHER) || !entity.has(GameTag::CardTarget) {
        return;
    }
    let Some(target_pos) = st
        .entities
        .get_i64(entity.tag(GameTag::CardTarget))
        .map(|t| t.tag(GameTag::ZonePosition))
    else {
        return;
    };
    for hand_id in hand_ids(st) {
        if hand_id == id {
            continue;
        }
        if let Some(e) = st.entities.get_mut(hand_id) {
            let reduction = 5 - (e.tag(GameTag::ZonePosition) - target_pos).abs();
            if reduction > 0 {
                e.info.cost_reduction += reduction;
            }
        }
    }
}
