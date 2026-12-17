//! 阶段 2 用到的领域类型（T2-03、T2-06），不含状态机逻辑。
//!
//! - 实体与玩家：[`EntityId`]、[`PlayerId`]；
//! - 日志枚举：[`Zone`]、[`Step`]、[`PlayState`]、[`Mulligan`]、[`State`]、[`TagClass`] 由
//!   `xtask sync-cards` 从旧版 Swift 枚举生成（`generated/log_enums.rs`），`GameTag` / `CardType`
//!   等卡库枚举与 [`CardIdx`] / [`DbfId`] 从 `hs-carddb` 重导出；
//! - 时间轴：[`LogTime`]；行定位：[`LineRef`] / [`SourceFile`]；同名卡分行：[`ExtraInfo`]；
//! - 实体的卡引用：[`EntityCardRef`] / [`FakeCardSpec`]；手牌标记：[`CardMark`]（T2-06）；
//! - 对局数据：[`Entity`] / [`EntityInfo`] / [`EntityArena`] / [`PlayerState`]（12-12 拍板方案 C），只带
//!   简单读写方法；总装的 `GameState` 与解析器内部机件留在 `hs-engine`；
//! - 记牌器行模型：[`CardRow`] / [`PlayerTrackerView`] / [`OpponentTrackerView`] / [`TrackerSettings`]（T2-07）；
//! - 其余快照面板的纯数据：[`OpponentHandCard`] / [`SessionView`]（T2-08）。
//!
//! 零 serde、零 `unsafe`。

mod card_mark;
mod entity;
mod extra_info;
mod fake_card;
mod line;
mod panels;
mod player;
#[rustfmt::skip]
#[path = "generated/log_enums.rs"]
mod log_enums;
mod time;
mod tracker;

pub use card_mark::{CardMark, CardMarkInputs};
pub use entity::{Entity, EntityArena, EntityInfo, GuessedCardState, StoredCard};
pub use extra_info::ExtraInfo;
pub use fake_card::{EntityCardRef, FakeCardSpec};
pub use hs_carddb::{CardIdx, CardType, DbfId, GameTag, Rarity};
pub use line::{LineRef, SourceFile};
pub use log_enums::{Mulligan, PlayState, State, Step, TagClass, Zone};
pub use panels::{OpponentHandCard, SessionView};
pub use player::{GameResult, GodfreyCard, Mode, PlayerState, PredictedCard, Side};
pub use time::LogTime;
pub use tracker::{
    CardRow, CardZoneGroups, CardZoneStatus, OpponentTrackerView, PlayerTrackerView, SideboardView,
    TrackerCounts, TrackerSettings,
};

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-model";

/// 实体 id（日志里的 `id=` / `EntityID=`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(pub u32);

/// 玩家 id（日志里的 `PlayerID=` / `player=`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerId(pub u8);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(CRATE_NAME, "hs-model");
        assert_eq!(hs_carddb::CRATE_NAME, "hs-carddb");
    }

    #[test]
    fn log_enum_names_follow_swift_raw_string() {
        assert_eq!(Zone::from_log_name("HAND"), Some(Zone::Hand));
        assert_eq!(Zone::from_log_name("hand"), Some(Zone::Hand));
        assert_eq!(
            Zone::from_log_name("REMOVEDFROMGAME"),
            Some(Zone::Removedfromgame)
        );
        assert_eq!(Zone::from_log_name("HANDS"), None);
        assert_eq!(Zone::from_log_name(""), None);
        assert_eq!(Step::from_log_name("MAIN_ACTION"), Some(Step::MainAction));
        assert_eq!(Step::MainAction.to_u32(), 10);
        assert_eq!(
            PlayState::from_log_name("CONCEDED"),
            Some(PlayState::Conceded)
        );
        assert_eq!(
            Mulligan::from_log_name("DONE").map(Mulligan::to_u32),
            Some(4)
        );
        assert_eq!(State::from_log_name("RUNNING"), Some(State::Running));
        assert_eq!(
            TagClass::from_log_name("DEMONHUNTER").map(TagClass::to_u32),
            Some(13)
        );
        assert_eq!(
            GameTag::from_log_name("ZONE_POSITION"),
            Some(GameTag::ZonePosition)
        );
        assert_eq!(GameTag::from_log_name("CLASS"), Some(GameTag::Class));
        assert_eq!(GameTag::from_log_name("NOT_A_TAG"), None);
        assert_eq!(
            CardType::from_log_name("HERO_POWER"),
            Some(CardType::HeroPower)
        );
    }

    /// 每个全小写的 Swift case 名都能按大写原样查回自己（哈希表无漏项）。
    #[test]
    fn every_game_tag_name_round_trips() {
        let mut n = 0;
        for v in 0..20_000 {
            let tag = GameTag::from_u32(v);
            if let Some(name) = tag.swift_name()
                && !name.bytes().any(|b| b.is_ascii_uppercase())
            {
                assert_eq!(
                    GameTag::from_log_name(&name.to_ascii_uppercase()),
                    Some(tag)
                );
                n += 1;
            }
        }
        assert!(n > 400, "只查到 {n} 个 GameTag 名");
    }
}
