//! 玩家与对局级数据（12-12 拍板方案 C）。旧版持有 `Entity` 引用的列表在这里存实体 id。

use std::collections::BTreeSet;

use crate::EntityCardRef;

/// 我方 / 对手。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// 我方
    Player,
    /// 对手
    Opponent,
}

impl Side {
    /// 另一方。
    pub const fn other(self) -> Self {
        match self {
            Self::Player => Self::Opponent,
            Self::Opponent => Self::Player,
        }
    }
}

/// 推测在牌库里的牌（`PredictedCard`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PredictedCard {
    /// 卡。
    pub card: EntityCardRef,
    /// 从哪一回合起。
    pub turn: i64,
    /// 是否衍生。
    pub is_created: bool,
}

/// 被高弗雷烧进虚空的一张牌（`GodfreyOverdrawnCard`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GodfreyCard {
    /// 虚空里新建的隐藏实体。
    pub new_entity_id: Option<u32>,
    /// 它复制自哪个实体。
    pub copied_entity_id: Option<u32>,
    /// 已经回手（对手的牌还没公开）。
    pub returned_to_hand: bool,
}

/// 场景（`Mode`，`LoadingScreen` 的 `prevMode` / `currMode`）。只区分对局逻辑用得到的几个。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Mode {
    /// `INVALID` 或未知
    #[default]
    Invalid,
    /// `GAMEPLAY`
    Gameplay,
    /// `HUB`
    Hub,
    /// `TOURNAMENT`
    Tournament,
    /// `ADVENTURE`
    Adventure,
    /// 其余场景（小写原文）
    Other(Box<str>),
}

impl Mode {
    /// 照抄 `Mode(rawValue: name.lowercased()) ?? .invalid`（其余场景保留原文）。
    pub fn from_log_name(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "invalid" | "" => Self::Invalid,
            "gameplay" => Self::Gameplay,
            "hub" => Self::Hub,
            "tournament" => Self::Tournament,
            "adventure" => Self::Adventure,
            _ => Self::Other(lower.into_boxed_str()),
        }
    }
}

/// 局末结果（`GameResult`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameResult {
    /// `unknown`
    #[default]
    Unknown,
    /// `win`
    Win,
    /// `loss`
    Loss,
    /// `draw`
    Draw,
}

impl GameResult {
    /// Oracle 里的写法（`"\(game.gameResult)".uppercased()`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "UNKNOWN",
            Self::Win => "WIN",
            Self::Loss => "LOSS",
            Self::Draw => "DRAW",
        }
    }
}

/// 一方玩家（`Player.swift`）。旧版持有 `Entity` 引用的列表在这里存实体 id，用时再查。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerState {
    /// `PlayerID`（`reset()` 后为 -1）。
    pub id: i64,
    /// 玩家名（`reset()` 后为空串）。
    pub name: Box<str>,
    /// 疲劳值。
    pub fatigue: i64,
    /// `originalClass`（`reset()` 时取绑定卡组职业，`set(playerHero:)` 取英雄职业）。
    pub original_class: Option<Box<str>>,
    /// 开局英雄（`set(playerHero:)`）。
    pub hero_card: EntityCardRef,
    /// Splendiferous Whizbang。
    pub is_playing_whizbang: bool,
    /// 推测在牌库里的牌（`inDeckPredictions`）。
    pub predicted_cards: Vec<PredictedCard>,
    /// 本回合打出的牌。
    pub cards_played_this_turn: Vec<u32>,
    /// 上回合打出的牌。
    pub cards_played_last_turn: Vec<u32>,
    /// 本局打出的牌。
    pub cards_played_this_match: Vec<u32>,
    /// 本局施放的法术。
    pub spells_played: Vec<u32>,
    /// 以己方角色为目标的法术。
    pub spells_played_on_friendly: Vec<u32>,
    /// 以对方角色为目标的法术。
    pub spells_played_on_enemy: Vec<u32>,
    /// 本局死亡的随从（按死亡顺序）。
    pub dead_minions: Vec<u32>,
    /// 触发过的奥秘。
    pub secrets_triggered: Vec<u32>,
    /// 从手牌弃掉的牌。
    pub discarded_from_hand: Vec<u32>,
    /// 起手牌（换牌后）。
    pub starting_hand: Vec<u32>,
    /// 发射过的星舰（星舰后面跟它的部件）。
    pub launched_starships: Vec<EntityCardRef>,
    /// 用过的法术派系（`SPELL_SCHOOL` 原始值）。
    pub played_spell_schools: BTreeSet<u32>,
    /// 触发过的亡语随从数。
    pub deathrattles_played: u32,
    /// 使用英雄技能次数。
    pub hero_power_count: u32,
    /// 打出的波戈跳跳蛙数。
    pub pogo_hopper_played: u32,
    /// 圣契减费。
    pub libram_reduction: i64,
    /// 深渊诅咒层数。
    pub abyssal_curse: i64,
    /// 上一张抽到的牌。
    pub last_drawn_card: Option<EntityCardRef>,
    /// 牌组里有死亡骑士游客。
    pub has_death_knight_tourist: bool,
    /// 用过的英雄技能（只记我方）。
    pub past_hero_powers: Vec<EntityCardRef>,
    /// 指挥官碧阿崔克丝开局建出的实体。
    pub beatrix_entity_ids: BTreeSet<u32>,
    /// 高弗雷虚空里的牌。
    pub godfrey_cards: Vec<GodfreyCard>,
}

impl PlayerState {
    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        let ids = [
            &self.cards_played_this_turn,
            &self.cards_played_last_turn,
            &self.cards_played_this_match,
            &self.spells_played,
            &self.spells_played_on_friendly,
            &self.spells_played_on_enemy,
            &self.dead_minions,
            &self.secrets_triggered,
            &self.discarded_from_hand,
            &self.starting_hand,
        ];
        ids.iter().map(|v| v.capacity() * 4).sum::<usize>()
            + self.predicted_cards.capacity() * size_of::<PredictedCard>()
            + (self.launched_starships.capacity() + self.past_hero_powers.capacity())
                * size_of::<EntityCardRef>()
            + self.godfrey_cards.capacity() * size_of::<GodfreyCard>()
    }
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            id: -1,
            name: Box::from(""),
            fatigue: 0,
            original_class: None,
            hero_card: EntityCardRef::None,
            is_playing_whizbang: false,
            predicted_cards: Vec::new(),
            cards_played_this_turn: Vec::new(),
            cards_played_last_turn: Vec::new(),
            cards_played_this_match: Vec::new(),
            spells_played: Vec::new(),
            spells_played_on_friendly: Vec::new(),
            spells_played_on_enemy: Vec::new(),
            dead_minions: Vec::new(),
            secrets_triggered: Vec::new(),
            discarded_from_hand: Vec::new(),
            starting_hand: Vec::new(),
            launched_starships: Vec::new(),
            played_spell_schools: BTreeSet::new(),
            deathrattles_played: 0,
            hero_power_count: 0,
            pogo_hopper_played: 0,
            libram_reduction: 0,
            abyssal_curse: 0,
            last_drawn_card: None,
            has_death_knight_tourist: false,
            past_hero_powers: Vec::new(),
            beatrix_entity_ids: BTreeSet::new(),
            godfrey_cards: Vec::new(),
        }
    }
}
