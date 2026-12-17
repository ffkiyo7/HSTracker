//! 快照面板的纯数据视图（T2-08）：对手手牌逐张标记、会话态。
//!
//! 算法在 `hs-engine::views`；`hs-proto` 只依赖 `hs-model`，靠这里的类型把引擎视图转成协议类型
//! （对局数据下沉 `hs-model`，同 12-12 方案 C）。

use crate::{CardMark, EntityCardRef, Mode};

/// 对手的一张手牌（旧版手牌标记浮层的数据）。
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

/// 会话态的只读视图（引擎内部的 `SessionState` 是解析器机件，留在 `hs-engine`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SessionView {
    /// 菜单 / 空闲。
    #[default]
    Idle,
    /// 排队中。
    InQueue {
        /// 排队阶段原文（`FindGameState`）。
        find_game_state: String,
        /// 排队时是否选了卡组。
        deck_bound: bool,
    },
    /// 对局中。
    InGame {
        /// 进入对局前的场景。
        mode: Mode,
        /// 日志 `GameType=`。
        game_type: String,
        /// 日志 `FormatType=`。
        format_type: String,
    },
}
