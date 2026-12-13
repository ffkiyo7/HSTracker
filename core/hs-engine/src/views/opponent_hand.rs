//! 对手手牌逐张标记（旧版手牌标记浮层的数据）。

use hs_model::{CardMark, EntityCardRef, Zone};

use crate::state::{GameState, Side};

/// 对手的一张手牌。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpponentHandCard {
    /// 实体 id。
    pub id: u32,
    /// 手牌位置。
    pub zone_pos: i64,
    /// 卡（未知为 [`EntityCardRef::None`]）。
    pub card: EntityCardRef,
    /// 标记。
    pub mark: CardMark,
    /// 入手回合。
    pub turn: i64,
    /// 是否衍生。
    pub created: bool,
    /// 来源的卡；没有来源或来源实体不存在为 `None`。
    pub creator_card: Option<EntityCardRef>,
    /// 已知减费。
    pub cost_reduction: i64,
}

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
