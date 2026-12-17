//! 对手手牌逐张标记（旧版手牌标记浮层的数据）。

pub use hs_model::OpponentHandCard;
use hs_model::Zone;

use crate::state::{GameState, Side};

/// 对手手牌，按（位置, 实体 id）升序。
pub fn opponent_hand(st: &GameState) -> Vec<OpponentHandCard> {
    let mut hand: Vec<_> = st
        .side_in_zone(Side::Opponent, Zone::Hand)
        .map(|e| OpponentHandCard {
            id: e.id,
            zone_pos: e.zone_position(),
            card: e.card.clone(),
            mark: e.card_mark(),
            turn: e.info.turn,
            created: e.info.created,
            creator_card: Some(e.creator_id())
                .filter(|&id| id > 0)
                .and_then(|id| st.entities.get_i64(id))
                .map(|c| c.card.clone()),
            cost_reduction: e.info.cost_reduction,
        })
        .collect();
    hand.sort_by_key(|c| (c.zone_pos, c.id));
    hand
}
