//! 手牌标记（`CardMark.swift` 与 `EntityInfo.cardMark`，`EntityInfo.swift:66-101`）。

/// 手牌标记。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CardMark {
    /// 无
    #[default]
    None,
    /// 幸运币
    Coin,
    /// 回手
    Returned,
    /// 换牌换到
    Mulliganed,
    /// 衍生
    Created,
    /// 被某张牌抽上来
    DrawnByEntity,
    /// 留牌
    Kept,
    /// 已锻造
    Forged,
    /// 碎片
    Shattered,
    /// 碎片已合成
    ShatterCombined,
    /// 已准备
    Prepared,
}

impl CardMark {
    /// 旧版枚举名大写（Oracle 写法）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Coin => "COIN",
            Self::Returned => "RETURNED",
            Self::Mulliganed => "MULLIGANED",
            Self::Created => "CREATED",
            Self::DrawnByEntity => "DRAWNBYENTITY",
            Self::Kept => "KEPT",
            Self::Forged => "FORGED",
            Self::Shattered => "SHATTERED",
            Self::ShatterCombined => "SHATTERCOMBINED",
            Self::Prepared => "PREPARED",
        }
    }
}

/// 决定标记的全部输入。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CardMarkInputs {
    /// 对我方隐藏。
    pub hidden: bool,
    /// 有抽牌来源。
    pub drawn_by_entity: bool,
    /// 换牌换到。
    pub mulliganed: bool,
    /// 已锻造。
    pub forged: bool,
    /// 已准备。
    pub prepared: bool,
    /// 碎片已合成。
    pub shatter_combined: bool,
    /// 碎片。
    pub shattered: bool,
    /// 幸运币。
    pub is_coin: bool,
    /// 回手。
    pub returned: bool,
    /// 衍生或偷来的。
    pub created_or_stolen: bool,
}

impl CardMarkInputs {
    /// 逐级照抄旧版 `if` 顺序。
    pub const fn mark(self) -> CardMark {
        if self.hidden {
            return if self.drawn_by_entity {
                CardMark::DrawnByEntity
            } else if self.mulliganed {
                CardMark::Mulliganed
            } else {
                CardMark::None
            };
        }
        if self.forged {
            CardMark::Forged
        } else if self.prepared {
            CardMark::Prepared
        } else if self.shatter_combined {
            CardMark::ShatterCombined
        } else if self.shattered {
            CardMark::Shattered
        } else if self.drawn_by_entity {
            CardMark::DrawnByEntity
        } else if self.is_coin {
            CardMark::Coin
        } else if self.returned {
            CardMark::Returned
        } else if self.created_or_stolen {
            CardMark::Created
        } else if self.mulliganed {
            CardMark::Mulliganed
        } else {
            CardMark::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 从全真开始逐个关掉最高优先级，标记必须依次降级。
    #[test]
    fn marks_fall_through_in_order() {
        let mut i = CardMarkInputs {
            hidden: true,
            drawn_by_entity: true,
            mulliganed: true,
            forged: true,
            prepared: true,
            shatter_combined: true,
            shattered: true,
            is_coin: true,
            returned: true,
            created_or_stolen: true,
        };
        assert_eq!(i.mark(), CardMark::DrawnByEntity);
        i.drawn_by_entity = false;
        assert_eq!(i.mark(), CardMark::Mulliganed);
        i.mulliganed = false;
        assert_eq!(i.mark(), CardMark::None);
        i.hidden = false;
        i.mulliganed = true;
        i.drawn_by_entity = true;
        assert_eq!(i.mark(), CardMark::Forged);
        i.forged = false;
        assert_eq!(i.mark(), CardMark::Prepared);
        i.prepared = false;
        assert_eq!(i.mark(), CardMark::ShatterCombined);
        i.shatter_combined = false;
        assert_eq!(i.mark(), CardMark::Shattered);
        i.shattered = false;
        assert_eq!(i.mark(), CardMark::DrawnByEntity);
        i.drawn_by_entity = false;
        assert_eq!(i.mark(), CardMark::Coin);
        i.is_coin = false;
        assert_eq!(i.mark(), CardMark::Returned);
        i.returned = false;
        assert_eq!(i.mark(), CardMark::Created);
        i.created_or_stolen = false;
        assert_eq!(i.mark(), CardMark::Mulliganed);
        i.mulliganed = false;
        assert_eq!(i.mark(), CardMark::None);
    }
}
