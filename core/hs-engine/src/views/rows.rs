//! 各个列表共用的部分：哪些牌能占一行、按什么合并、怎么排序。

use std::cmp::Ordering;
use std::collections::BTreeMap;

use hs_carddb::{CardIdx, CardSet, db};
use hs_model::{CardRow, CardType, EntityCardRef, ExtraInfo, TrackerCounts, Zone};

use crate::state::{Entity, GameState, Side};

/// 实体建齐、可以显示真实张数的门槛（旧版 `entities.count >= 67`）。
const ENTITIES_AT_GAME_START: usize = 67;

/// 能占一行的牌（`Cards.by(cardId:)`）：卡库里有，不是英雄技能，也不是英雄皮肤。
pub(super) fn listable(card: &EntityCardRef) -> Option<CardIdx> {
    let idx = card.known()?;
    let c = db().card(idx);
    let hidden = match c.card_type() {
        CardType::HeroPower => true,
        CardType::Hero => c.set() == Some(CardSet::HeroSkins),
        _ => false,
    };
    (!hidden).then_some(idx)
}

/// 合并成同一行的条件（旧版 `DynamicEntity`）。附加信息不同的同名卡必须分行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct RowGroupKey {
    /// 卡。
    pub card: CardIdx,
    /// 礼物。
    pub created: bool,
    /// 已知但还没打出来。
    pub hidden: bool,
    /// 被弃掉。
    pub discarded: bool,
    /// 附加信息。
    pub extra_info: ExtraInfo,
}

impl RowGroupKey {
    /// 没有任何标记。
    pub(super) fn new(card: CardIdx) -> Self {
        Self {
            card,
            created: false,
            hidden: false,
            discarded: false,
            extra_info: ExtraInfo::None,
        }
    }
}

/// 按 [`RowGroupKey`] 合并计数；每项第二个值表示这一张在不在手里，有一张在就高亮整行。
pub(super) fn group_rows(items: impl Iterator<Item = (RowGroupKey, bool)>) -> Vec<CardRow> {
    let mut groups: BTreeMap<RowGroupKey, (i32, bool)> = BTreeMap::new();
    for (key, in_hand) in items {
        let g = groups.entry(key).or_default();
        g.0 += 1;
        g.1 |= in_hand;
    }
    groups
        .into_iter()
        .map(|(key, (count, highlight_in_hand))| CardRow {
            count,
            is_created: key.created,
            jousted: key.hidden,
            was_discarded: key.discarded,
            highlight_in_hand,
            extra_info: key.extra_info,
            ..CardRow::new(key.card.into())
        })
        .collect()
}

/// 推测在牌库里的牌（`getPredictedCardsInDeck`）。旧版只有衍生的那些带张数，其余为 0。
pub(super) fn predicted_rows(st: &GameState, side: Side, hidden: bool) -> Vec<CardRow> {
    let predicted = st.side(side).predicted_cards.iter();
    predicted
        .filter_map(|p| {
            Some(CardRow {
                count: i32::from(p.is_created),
                is_created: p.is_created,
                jousted: hidden,
                ..CardRow::new(listable(&p.card)?.into())
            })
        })
        .collect()
}

/// 高弗雷虚空里的牌（`getCardsFromEntityIds`）。
pub(super) fn godfrey_rows(st: &GameState, side: Side) -> Vec<CardRow> {
    let cards = st.side(side).godfrey_cards.iter();
    let mut rows = group_rows(
        cards
            .filter_map(|c| st.entities.get(c.copied_entity_id?)?.card.known())
            .map(|card| (RowGroupKey::new(card), false)),
    );
    sort_rows(&mut rows);
    rows
}

/// 计数。开局前以及对手换牌结束前，牌库张数按一副 30 张的套牌算。
pub(super) fn counts(st: &GameState, side: Side) -> TrackerCounts {
    let in_zone = |zone| st.side_in_zone(side, zone).count() as i64;
    let game_started = !st.is_in_menu && st.entities.len() >= ENTITIES_AT_GAME_START;
    let hand = in_zone(Zone::Hand);
    let deck = match side {
        Side::Player if !game_started => 30,
        Side::Opponent if !game_started || !st.is_mulligan_done() => 30 - hand,
        _ => in_zone(Zone::Deck),
    };
    TrackerCounts {
        deck,
        hand: if game_started { hand } else { 0 },
        has_coin: st.side_in_zone(side, Zone::Hand).any(Entity::is_the_coin),
        game_started,
    }
}

/// 排序：费用、中文卡名、后缀、拼装牌的两半（旧版 `sortCardList`），都相同再比其余字段。
/// 旧版同名行的先后取决于字典顺序，每次运行都可能不同；这里补足次级键，结果完全确定。
pub(super) fn sort_rows(rows: &mut [CardRow]) {
    rows.sort_by(compare_rows);
}

fn compare_rows(a: &CardRow, b: &CardRow) -> Ordering {
    let name = |r: &CardRow| r.card.card().map_or("", |c| c.name_zh());
    let suffix = |r: &CardRow| r.suffix().unwrap_or_default();
    let halves = |r: &CardRow| match r.extra_info {
        ExtraInfo::Assembled {
            first_half_dbf_id: first,
            second_half_dbf_id: second,
        } => (i64::from(first.0), i64::from(second.0)),
        _ => (-1, -1),
    };
    let id = |r: &CardRow| r.card.card().map_or("", |c| c.card_id().as_str());
    let state = |r: &CardRow| (r.is_created, r.zone_status, r.was_discarded, r.jousted);
    let rest = |r: &CardRow| (r.count, r.highlight_in_hand, r.extra_info);
    a.cost
        .cmp(&b.cost)
        .then_with(|| name(a).cmp(name(b)))
        .then_with(|| suffix(a).cmp(&suffix(b)))
        .then_with(|| halves(a).cmp(&halves(b)))
        .then_with(|| id(a).cmp(id(b)))
        .then_with(|| state(a).cmp(&state(b)))
        .then_with(|| rest(a).cmp(&rest(b)))
}
