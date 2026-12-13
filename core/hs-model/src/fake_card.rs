//! 实体的卡引用：卡库里的牌用 [`CardIdx`]，旧版 `CREATED_BY_<base64 JSON>` 用强类型 [`FakeCardSpec`]
//! （T2-06 §3.1）。运行期不做 JSON / base64 编解码，也没有字符串比较。

use hs_carddb::{Card, CardIdx, CardType, GameTag, Rarity};

/// 「由某张牌生成、具体是什么未知」的占位牌（旧版 `FakeCard`，`Card.swift:540-600`）。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FakeCardSpec {
    /// 生成它的牌。
    pub original_card_id: CardIdx,
    /// 已知的卡牌类型。
    pub card_type: Option<CardType>,
    /// 已知的稀有度。
    pub rarity: Option<Rarity>,
    /// 已知的费用。
    pub cost: Option<i32>,
    /// 已知标签，按 `GameTag` 数值升序。
    tags: Vec<(GameTag, i64)>,
}

impl FakeCardSpec {
    /// 只知道来源。
    pub fn new(original_card_id: CardIdx) -> Self {
        Self {
            original_card_id,
            card_type: None,
            rarity: None,
            cost: None,
            tags: Vec::new(),
        }
    }

    /// 设置标签（保持按数值升序）。
    pub fn set_tag(&mut self, tag: GameTag, value: i64) {
        match self
            .tags
            .binary_search_by_key(&tag.to_u32(), |(t, _)| t.to_u32())
        {
            Ok(i) => self.tags[i].1 = value,
            Err(i) => self.tags.insert(i, (tag, value)),
        }
    }

    /// 已知标签（按数值升序）。
    pub fn tags(&self) -> &[(GameTag, i64)] {
        &self.tags
    }
}

/// 实体上的卡引用（旧版 `cardId: String`）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum EntityCardRef {
    /// 未知（旧版空串）。
    #[default]
    None,
    /// 卡库里的牌。
    Known(CardIdx),
    /// 占位牌（旧版 `CREATED_BY_…`）。
    Fake(Box<FakeCardSpec>),
    /// 日志里有、卡库里没有的 `cardId`（如宠物 `PET_15_4`），原文保留。
    RawUnknown(Box<str>),
}

impl EntityCardRef {
    /// 由日志里的 `cardId` 建立；空串为 [`EntityCardRef::None`]。
    pub fn from_log(card_id: &str) -> Self {
        if card_id.trim().is_empty() {
            return Self::None;
        }
        match hs_carddb::db().by_card_id(card_id) {
            Some(idx) => Self::Known(idx),
            None => Self::RawUnknown(Box::from(card_id)),
        }
    }

    /// 是否未知（旧版 `cardId.isBlank`）。
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// 是不是这张牌。
    pub fn is(&self, card: CardIdx) -> bool {
        self.known() == Some(card)
    }

    /// 是不是其中一张。
    pub fn is_any(&self, cards: &[CardIdx]) -> bool {
        self.known().is_some_and(|c| cards.contains(&c))
    }

    /// 卡库下标。
    pub fn known(&self) -> Option<CardIdx> {
        match self {
            Self::Known(idx) => Some(*idx),
            _ => None,
        }
    }

    /// 卡库里的牌（旧版 `Cards.any(byId:)`）。
    pub fn card(&self) -> Option<Card> {
        self.known().map(|idx| hs_carddb::db().card(idx))
    }

    /// 日志里的 `cardId` 原文；未知为空串，占位牌没有日志写法，返回 `None`。
    pub fn log_id(&self) -> Option<&str> {
        match self {
            Self::None => Some(""),
            Self::Known(idx) => Some(hs_carddb::db().card(*idx).card_id().as_str()),
            Self::RawUnknown(s) => Some(s),
            Self::Fake(_) => None,
        }
    }

    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        match self {
            Self::None | Self::Known(_) => 0,
            Self::Fake(spec) => {
                size_of::<FakeCardSpec>() + spec.tags.capacity() * size_of::<(GameTag, i64)>()
            }
            Self::RawUnknown(s) => s.len(),
        }
    }
}

impl From<CardIdx> for EntityCardRef {
    fn from(idx: CardIdx) -> Self {
        Self::Known(idx)
    }
}

impl From<FakeCardSpec> for EntityCardRef {
    fn from(spec: FakeCardSpec) -> Self {
        Self::Fake(Box::new(spec))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_carddb::cards;

    #[test]
    fn log_ids_round_trip() {
        assert_eq!(EntityCardRef::from_log(""), EntityCardRef::None);
        let known = EntityCardRef::from_log("CS2_231");
        assert_eq!(known, EntityCardRef::Known(cards::CS2_231));
        assert_eq!(known.log_id(), Some("CS2_231"));
        let raw = EntityCardRef::from_log("PET_15_4");
        assert!(!raw.is_none());
        assert_eq!(raw.known(), None);
        assert_eq!(raw.log_id(), Some("PET_15_4"));
    }

    #[test]
    fn fake_tags_stay_sorted_and_take_part_in_equality() {
        let mut a = FakeCardSpec::new(cards::CATA_136);
        a.set_tag(GameTag::Cardrace, 24);
        a.set_tag(GameTag::Elite, 1);
        assert!(a.tags().is_sorted_by_key(|(t, _)| t.to_u32()));
        let mut b = FakeCardSpec::new(cards::CATA_136);
        b.set_tag(GameTag::Elite, 1);
        assert_ne!(
            EntityCardRef::from(a.clone()),
            EntityCardRef::from(b.clone())
        );
        b.set_tag(GameTag::Cardrace, 24);
        assert_eq!(EntityCardRef::from(a), EntityCardRef::from(b));
    }
}
