//! 记牌器的行模型（T2-07）：一行卡条、三个分区、整块面板与影响行内容的设置项。
//!
//! 纯数据，算法在 `hs-engine::views`。

use crate::{EntityCardRef, ExtraInfo};

/// 已打出区里一张牌的下场（旧版 `CardZoneStatus`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum CardZoneStatus {
    /// 打出去了，而且不是死掉的随从（场上的随从、施放过的法术、用掉的武器、奥秘、地标）。
    #[default]
    None,
    /// 在这一方死掉的随从（只有随从）。
    Graveyard,
    /// 没打出就没了：弃牌、爆牌、在牌库里被摧毁，或被对方拿走。
    Burned,
}

/// 一行卡条（旧版 `Card` 上参与显示的字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRow {
    /// 卡。只有牌库顶 / 底的行可能是 [`EntityCardRef::None`]（位置已知、牌未知）。
    pub card: EntityCardRef,
    /// 张数。已打出区是负数；0 表示这张牌已经不在牌库里了。
    pub count: i32,
    /// 费用（奇利亚斯豪华版 3000 型是各功能模块之和）。
    pub cost: i32,
    /// 攻击力（同上）。
    pub attack: i32,
    /// 生命值（同上）。
    pub health: i32,
    /// 礼物：不是套牌里原有的牌。
    pub is_created: bool,
    /// 已打出区里的下场。
    pub zone_status: CardZoneStatus,
    /// 被弃掉 / 烧掉。
    pub was_discarded: bool,
    /// 手里有这张牌。
    pub highlight_in_hand: bool,
    /// 已知在对方手里或牌库里，但还没打出来。
    pub jousted: bool,
    /// 同名卡分行用的附加信息。
    pub extra_info: ExtraInfo,
    /// 牌库位置标记，只有牌库顶 / 底的行有值。
    pub deck_list_index: Option<i64>,
}

impl CardRow {
    /// 张数为 0、没有任何标记的一行；费用与身材取卡库。
    pub fn new(card: EntityCardRef) -> Self {
        let stats = card.card();
        Self {
            cost: stats.map_or(0, |c| c.cost()),
            attack: stats.map_or(0, |c| c.attack()),
            health: stats.map_or(0, |c| c.health()),
            card,
            count: 0,
            is_created: false,
            zone_status: CardZoneStatus::None,
            was_discarded: false,
            highlight_in_hand: false,
            jousted: false,
            extra_info: ExtraInfo::None,
            deck_list_index: None,
        }
    }

    /// 卡名后缀（伊辛迪奥斯的 `(+N)`）。
    pub fn suffix(&self) -> Option<String> {
        self.extra_info.card_name_suffix()
    }
}

/// 主列表的三个分区。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardZoneGroups {
    /// 牌库。
    pub deck: Vec<CardRow>,
    /// 手牌。
    pub hand: Vec<CardRow>,
    /// 已打出。
    pub played: Vec<CardRow>,
}

/// 一组备牌。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideboardView {
    /// 带备牌的那张牌。
    pub owner: EntityCardRef,
    /// 备牌。
    pub cards: Vec<CardRow>,
}

/// 记牌器底部的计数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrackerCounts {
    /// 牌库张数。
    pub deck: i64,
    /// 手牌张数。
    pub hand: i64,
    /// 手里有幸运币。
    pub has_coin: bool,
    /// 对局已经开始（实体建齐）。
    pub game_started: bool,
}

/// 我方记牌器。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerTrackerView {
    /// 分区列表；没有卡组或关掉分区时为 `None`，改用 [`Self::cards`]。
    pub groups: Option<CardZoneGroups>,
    /// 不分区的列表（有分区时为空）。
    pub cards: Vec<CardRow>,
    /// 牌库顶的已知牌，越靠顶越前。
    pub top: Vec<CardRow>,
    /// 牌库底的已知牌，越靠底越后。
    pub bottom: Vec<CardRow>,
    /// 备牌，按主人的卡 id 升序。
    pub sideboards: Vec<SideboardView>,
    /// 高弗雷虚空里的牌。
    pub godfrey_cards: Vec<CardRow>,
    /// 计数。
    pub counts: TrackerCounts,
}

/// 对手记牌器。竞技场套餐（`package_*`）构筑下恒空，不建模；「可能持有」归阶段 3。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpponentTrackerView {
    /// 不分区的列表。
    pub cards: Vec<CardRow>,
    /// 分区列表；只有链接了对手卡组才有。
    pub groups: Option<CardZoneGroups>,
    /// 高弗雷虚空里的牌。
    pub godfrey_cards: Vec<CardRow>,
    /// 计数。
    pub counts: TrackerCounts,
}

/// 影响行内容的设置项。默认值同旧版设置的默认值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackerSettings {
    /// 主列表按牌库 / 手牌 / 已打出分区（`group_cards_by_zone`）。
    pub group_cards_by_zone: bool,
    /// 不分区时也列出我方得到的牌（`show_player_get`）。
    pub show_player_get: bool,
    /// 列出对手的衍生牌（`show_opponent_created`）。
    pub show_opponent_created: bool,
    /// 标出被弃掉的牌（`highlight_discarded`）。
    pub highlight_discarded: bool,
    /// 不分区时，离开牌库的牌从列表里去掉（`remove_cards_from_deck`）。
    pub remove_cards_from_deck: bool,
    /// 不分区且去掉离开牌库的牌时，仍保留手里的牌并高亮（`highlight_cards_in_hand`）。
    pub highlight_cards_in_hand: bool,
    /// 对局结束后清空对手列表（`clear_trackers_end`）。
    pub clear_trackers_end: bool,
}

impl Default for TrackerSettings {
    fn default() -> Self {
        Self {
            group_cards_by_zone: true,
            show_player_get: false,
            show_opponent_created: true,
            highlight_discarded: false,
            remove_cards_from_deck: false,
            highlight_cards_in_hand: false,
            clear_trackers_end: false,
        }
    }
}
