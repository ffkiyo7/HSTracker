//! `GameState` 与实体值语义（T2-05 §3.1）。
//!
//! 全部类型都是纯值：`Clone` 即完整深拷贝，`PartialEq` 逐字段比较；没有 `Rc` / `RefCell` /
//! 侧挂可变缓存，检查点回滚直接 `clone()` 整个 [`GameState`]。

use std::collections::VecDeque;

use hs_model::{CardType, GameTag, LogTime, Zone};

use crate::block::BlockStack;
use crate::tag_actions::QueuedTagAction;

/// 旧版 `UNKNOWN HUMAN PLAYER`（匿名对手的名字）。
pub const UNKNOWN_HUMAN_PLAYER: &str = "UNKNOWN HUMAN PLAYER";

/// 旧版 `EntityInfo`（`EntityInfo.swift`）里 T2-05 用到的字段；卡牌特例字段归 T2-06。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityInfo {
    /// 首次离开 / 进入的有效区域（`zoneChange` 锁存）。
    pub original_zone: Option<Zone>,
    /// 首次 `CONTROLLER` 赋值（`controllerChange` 里 `prevValue <= 0`）。
    pub original_controller: i64,
    /// 由效果生成。
    pub created: bool,
    /// 被弃掉。T2-05 只在 `zoneChangeFromOther`（DECK → SETASIDE → HAND）里照旧版清零；
    /// 置 `true`（`Player.handDiscard`，`Player.swift:984`）与 `createInDeck` 的清零
    /// （`Player.swift:877-879`）归 T2-06——不在 `2-core` 口径内。
    pub discarded: bool,
    /// 回到牌库。T2-05 不写；置 `true`（`Player.handToDeck` / `boardToDeck`，`Player.swift:907,920`）
    /// 归 T2-06——不在 `2-core` 口径内。
    pub returned: bool,
    /// 对我方隐藏。
    pub hidden: bool,
    /// 换牌换掉。
    pub mulliganed: bool,
    /// 开局前就在坟场（`Souleater's Scythe`）。
    pub in_graveyard_at_start_of_game: bool,
    /// 还有排队中的创建期标签动作。
    pub has_outstanding_tag_changes: bool,
    /// 在历史栏里揭示过（`revealedOnHistory`，T2-06 完整实现）。
    pub revealed_on_history: bool,
    /// 牌库位置标记（dredge 等，T2-06 完整实现）。
    pub deck_index: i64,
    /// `TRANSFORMED_FROM_CARD` 对应的卡（`set(originalCardId:)`）。
    pub original_card_id: Option<Box<str>>,
    /// `SHOW_ENTITY` / `CHANGE_ENTITY` 之前的卡 id。
    pub card_id_before_reveal: Option<Box<str>>,
    /// `CHANGE_ENTITY` 前是否已是 created。
    pub original_entity_was_created: Option<bool>,
    latest_card_id: Option<Box<str>>,
}

/// 一个实体（`Entity.swift`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity {
    /// 实体 id。
    pub id: u32,
    /// 名字（只有 `GameEntity` 与玩家实体会有）。
    pub name: Option<Box<str>>,
    /// 卡 id（可能为空串）。
    pub card_id: Box<str>,
    /// 动态标签表：按 `GameTag` 数值升序，值统一 `i64`（12-07 拍板）。
    tags: Vec<(GameTag, i64)>,
    /// 附加信息。
    pub info: EntityInfo,
    /// Fork 锁存：效果洗入牌库的复制品（`markShuffledIntoDeck`）。
    pub was_shuffled_into_deck: bool,
    /// Fork 锁存：开局阶段直接创建进 SETASIDE（`markSetAsideAtSetup`）。
    pub was_set_aside_at_setup: bool,
    /// Fork 锁存：进入战场时的卡 id（`updateZoneLatches`）。
    pub card_id_on_entering_play: Option<Box<str>>,
}

impl Entity {
    /// 新实体（旧版 `Entity(id:)`）。
    pub fn new(id: u32) -> Self {
        Self {
            id,
            name: None,
            card_id: Box::from(""),
            tags: Vec::new(),
            info: EntityInfo::default(),
            was_shuffled_into_deck: false,
            was_set_aside_at_setup: false,
            card_id_on_entering_play: None,
        }
    }

    fn tag_pos(&self, tag: GameTag) -> Result<usize, usize> {
        let key = tag.to_u32();
        self.tags.binary_search_by_key(&key, |(t, _)| t.to_u32())
    }

    /// `entity[tag]`（没有则 0）。
    pub fn tag(&self, tag: GameTag) -> i64 {
        match self.tag_pos(tag) {
            Ok(i) => self.tags[i].1,
            Err(_) => 0,
        }
    }

    /// `entity[tag] = value`。
    pub fn set_tag(&mut self, tag: GameTag, value: i64) {
        match self.tag_pos(tag) {
            Ok(i) => self.tags[i].1 = value,
            Err(i) => self.tags.insert(i, (tag, value)),
        }
    }

    /// 全部标签（按数值升序）。
    pub fn tags(&self) -> &[(GameTag, i64)] {
        &self.tags
    }

    /// `has(tag:)`：值 > 0。
    pub fn has(&self, tag: GameTag) -> bool {
        self.tag(tag) > 0
    }

    /// `isInZone(zone:)`。
    pub fn is_in_zone(&self, zone: Zone) -> bool {
        self.tag(GameTag::Zone) == i64::from(zone.to_u32())
    }

    /// `isControlled(by:)`。
    pub fn is_controlled_by(&self, controller: i64) -> bool {
        let lettuce = self.tag(GameTag::LettuceController);
        if lettuce > 0 {
            return lettuce == controller;
        }
        if self.has(GameTag::Controller) {
            self.tag(GameTag::Controller) == controller
        } else {
            false
        }
    }

    /// `hasCardId`：卡 id 非空白。
    pub fn has_card_id(&self) -> bool {
        !self.card_id.trim().is_empty()
    }

    /// `info.latestCardId`：没单独记过就是当前卡 id。
    pub fn latest_card_id(&self) -> &str {
        self.info.latest_card_id.as_deref().unwrap_or(&self.card_id)
    }

    /// 设置 `info.latestCardId`。
    pub fn set_latest_card_id(&mut self, card_id: &str) {
        self.info.latest_card_id = Some(Box::from(card_id));
    }

    fn card_type_is(&self, t: CardType) -> bool {
        self.tag(GameTag::Cardtype) == i64::from(t.to_u32())
    }

    /// `isHero`。
    pub fn is_hero(&self) -> bool {
        self.card_type_is(CardType::Hero)
    }

    /// `isHeroPower`。
    pub fn is_hero_power(&self) -> bool {
        self.card_type_is(CardType::HeroPower)
    }

    /// `isEnchantment`。
    pub fn is_enchantment(&self) -> bool {
        self.card_type_is(CardType::Enchantment)
    }

    /// `isMinion`。
    pub fn is_minion(&self) -> bool {
        self.has(GameTag::Cardtype) && self.card_type_is(CardType::Minion)
    }

    /// `info.getCreatorId()`。
    pub fn creator_id(&self) -> i64 {
        if self.info.hidden {
            return 0;
        }
        let mut id = self.tag(GameTag::DisplayedCreator);
        if id == 0 {
            id = self.tag(GameTag::Creator);
        }
        id
    }

    /// 估算堆内存（字节），供检查点环内存摸底；确定性，只看容量与长度。
    pub fn heap_bytes(&self) -> usize {
        let s = |b: &Option<Box<str>>| b.as_ref().map_or(0, |s| s.len());
        self.tags.capacity() * size_of::<(GameTag, i64)>()
            + self.card_id.len()
            + s(&self.name)
            + s(&self.card_id_on_entering_play)
            + s(&self.info.original_card_id)
            + s(&self.info.card_id_before_reveal)
            + s(&self.info.latest_card_id)
    }
}

/// 实体表：按 id 直接寻址的紧凑数组，按 id 升序遍历即 O(N)，`Clone` 为连续内存拷贝。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityArena {
    slots: Vec<Option<Entity>>,
    len: usize,
}

impl EntityArena {
    /// 取实体。
    pub fn get(&self, id: u32) -> Option<&Entity> {
        self.slots.get(id as usize).and_then(Option::as_ref)
    }

    /// 取可变实体。
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Entity> {
        self.slots.get_mut(id as usize).and_then(Option::as_mut)
    }

    /// 按 `i64` id 取（日志里的 tag 值），负数或越界为 `None`。
    pub fn get_i64(&self, id: i64) -> Option<&Entity> {
        u32::try_from(id).ok().and_then(|id| self.get(id))
    }

    /// 是否存在。
    pub fn contains(&self, id: u32) -> bool {
        self.get(id).is_some()
    }

    /// 插入或覆盖。
    pub fn insert(&mut self, entity: Entity) {
        let i = entity.id as usize;
        if i >= self.slots.len() {
            self.slots.resize_with(i + 1, || None);
        }
        if self.slots[i].is_none() {
            self.len += 1;
        }
        self.slots[i] = Some(entity);
    }

    /// 不存在则插入 `Entity::new(id)`，返回可变引用。
    pub fn get_or_insert(&mut self, id: u32) -> &mut Entity {
        if !self.contains(id) {
            self.insert(Entity::new(id));
        }
        self.slots[id as usize].as_mut().expect("刚插入")
    }

    /// 清空。
    pub fn clear(&mut self) {
        self.slots.clear();
        self.len = 0;
    }

    /// 实体数。
    pub fn len(&self) -> usize {
        self.len
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 按 id 升序遍历。
    pub fn iter(&self) -> impl Iterator<Item = &Entity> + '_ {
        self.slots.iter().filter_map(Option::as_ref)
    }

    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        self.slots.capacity() * size_of::<Option<Entity>>()
            + self.iter().map(Entity::heap_bytes).sum::<usize>()
    }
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

/// 一方玩家（`Player.swift` 里 T2-05 用到的部分）。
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
    /// 开局英雄卡 id（`set(playerHero:)`）。
    pub hero_card_id: Option<Box<str>>,
    /// Splendiferous Whizbang。
    pub is_playing_whizbang: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            id: -1,
            name: Box::from(""),
            fatigue: 0,
            original_class: None,
            hero_card_id: None,
            is_playing_whizbang: false,
        }
    }
}

/// 排队中的回合开始（`PlayerTurn`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerTurn {
    /// 是否我方。
    pub is_player: bool,
    /// 回合号。
    pub turn: i64,
}

/// 延迟检查（对齐 `OfflineReplay` 的 deferred / postponed 两个队列；纯值，不放闭包）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeferredCheck {
    /// `drainTurnQueueOffline`（`turn_queue_deferred_to_top_block_end`）。
    DrainTurnQueue,
    /// `setHeroOffline(id)`（`hero_assignment_deferred_to_top_block_end`）。
    SetHero(u32),
}

/// 绑定的卡组（`BoundDeck` 的纯值投影，`deckMismatch` 只用到卡 id）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeckSpec {
    /// 职业（小写原文，`reset()` 时写进 `player.originalClass`）。
    pub player_class: Box<str>,
    /// 主卡表的卡 id。
    pub cards: Vec<Box<str>>,
    /// 全部备牌的卡 id。
    pub sideboard_cards: Vec<Box<str>>,
}

/// 排队阶段（`FindGameState`，原文保留）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindGameState(pub Box<str>);

/// 对局中的模式信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InGameInfo {
    /// 进入对局前的场景。
    pub mode: Mode,
    /// 日志 `GameType=`（未知为 `GT_UNKNOWN`）。
    pub game_type: Box<str>,
    /// 日志 `FormatType=`（未知为 `FT_UNKNOWN`）。
    pub format_type: Box<str>,
}

/// 互斥会话态（blueprint §6.2，取代旧版 `QueueEvents.isInQueue` 布尔）。
///
/// 对局解析路径只通过 [`SessionState::in_game`] 读 `InGame` 态；排队态的字段在类型上无法被对局逻辑拿到。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SessionState {
    /// 菜单 / 空闲。
    #[default]
    Idle,
    /// 排队中。
    InQueue {
        /// 排队阶段。
        find_game_state: FindGameState,
        /// 排队时选的卡组。
        deck: Option<DeckSpec>,
    },
    /// 对局中。
    InGame(InGameInfo),
}

impl SessionState {
    /// 对局中才有值。
    pub fn in_game(&self) -> Option<&InGameInfo> {
        match self {
            Self::InGame(info) => Some(info),
            _ => None,
        }
    }

    /// 是否排队中。
    pub fn is_in_queue(&self) -> bool {
        matches!(self, Self::InQueue { .. })
    }
}

/// `PowerGameStateParser` 自身的状态（`Game.reset()` 不清，只有 PowerTaskList `CREATE_GAME` 清）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParserState {
    /// 区块栈（`currentBlock`）。
    pub blocks: BlockStack,
    /// `maxBlockId`。
    pub max_block_id: u32,
    /// `currentEntityId`。
    pub current_entity_id: u32,
    /// 按名字暂存、还没对上实体的标签（`tmpEntities`）。
    pub tmp_entities: Vec<Entity>,
    /// 创建期标签延迟动作队列（`creationTagActionQueue`，纯值）。
    pub queue: VecDeque<QueuedTagAction>,
    /// `gameStateIsInsideMetaDataHistoryTarget`。
    pub in_meta_history_target: bool,
    /// `gameStateIsInsideMetaDataBurnedCard`。
    pub in_meta_burned_card: bool,
}

/// 引擎的完整状态：`(GameState, InputEvent) -> GameState`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameState {
    /// 实体表（`game.entities`）。
    pub entities: EntityArena,
    /// 我方。
    pub player: PlayerState,
    /// 对手。
    pub opponent: PlayerState,
    /// 解析器状态。
    pub parser: ParserState,
    /// 局末结果。
    pub game_result: GameResult,
    /// 投降。
    pub was_conceded: bool,
    /// `gameEnded`（初值 true，`gameStart` 置 false）。
    pub game_ended: bool,
    /// `isInMenu`（初值 true）。
    pub is_in_menu: bool,
    /// `handledGameEnd`。
    pub handled_game_end: bool,
    /// `setupDone`。
    pub setup_done: bool,
    /// `gameTriggerCount`。
    pub game_trigger_count: i64,
    /// `joustReveals`。
    pub joust_reveals: i64,
    /// `lastId`。
    pub last_id: u32,
    /// `lastPlayBlockTime`。
    pub last_play_block_time: Option<LogTime>,
    /// `lastGameStartTimestamp`。
    pub last_game_start_time: Option<LogTime>,
    /// `currentMode`。
    pub current_mode: Option<Mode>,
    /// `previousMode`。
    pub previous_mode: Option<Mode>,
    /// `GameState.DebugPrintGame` 的 `GameType=`（GameState `CREATE_GAME` 清空，`reset()` 不清）。
    pub log_game_type: Option<Box<str>>,
    /// `FormatType=`。
    pub log_format_type: Option<Box<str>>,
    /// `BuildNumber=`。
    pub build_number: i64,
    /// `parsedBuildNumber`。
    pub parsed_build_number: bool,
    /// `playersDeterminedFromLog`。
    pub players_determined_from_log: bool,
    /// MatchInfo / 日志确定的双方 id（`(我方, 对手)`）。
    pub resolved_player_ids: Option<(i64, i64)>,
    /// 首张可见手牌推断出的我方 id（Q9 硬断言用）。
    pub hand_inferred_player_id: Option<u8>,
    /// `lastTurnStart`。
    pub last_turn_start: [i64; 2],
    /// `turnQueue`。
    pub turn_queue: Vec<PlayerTurn>,
    /// `OfflineReplay.deferredChecks`。
    pub deferred_checks: Vec<DeferredCheck>,
    /// `OfflineReplay.postponedChecks`。
    pub postponed_checks: Vec<DeferredCheck>,
    /// 绑定的卡组（`reset()` 不清）。
    pub bound_deck: Option<DeckSpec>,
    /// 会话态。
    pub session: SessionState,
    /// 本局内见到的 GameState `CREATE_GAME` 次数（分段号 = 次数 - 1）。
    pub create_game_count: u32,
    /// 本行触发了 Rewind（行处理完由引擎取走）。
    pub(crate) rewind_requested: bool,
    /// 本行处理了 `STATE=COMPLETE`（行处理完由引擎取走）。
    pub(crate) game_complete_signal: bool,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            entities: EntityArena::default(),
            player: PlayerState::default(),
            opponent: PlayerState::default(),
            parser: ParserState::default(),
            game_result: GameResult::Unknown,
            was_conceded: false,
            game_ended: true,
            is_in_menu: true,
            handled_game_end: false,
            setup_done: false,
            game_trigger_count: 0,
            joust_reveals: 0,
            last_id: 0,
            last_play_block_time: None,
            last_game_start_time: None,
            current_mode: None,
            previous_mode: None,
            log_game_type: None,
            log_format_type: None,
            build_number: 0,
            parsed_build_number: false,
            players_determined_from_log: false,
            resolved_player_ids: None,
            hand_inferred_player_id: None,
            last_turn_start: [0, 0],
            turn_queue: Vec::new(),
            deferred_checks: Vec::new(),
            postponed_checks: Vec::new(),
            bound_deck: None,
            session: SessionState::Idle,
            create_game_count: 0,
            rewind_requested: false,
            game_complete_signal: false,
        }
    }
}

impl GameState {
    /// 当前分段号。
    pub fn segment(&self) -> u32 {
        self.create_game_count.saturating_sub(1)
    }

    /// 是否在块内（`currentBlock != nil`）。
    pub fn in_block(&self) -> bool {
        !self.parser.blocks.is_empty()
    }

    /// `gameEntity`：名字为 `GameEntity` 的实体。
    pub fn game_entity(&self) -> Option<&Entity> {
        self.entities
            .iter()
            .find(|e| e.name.as_deref() == Some("GameEntity"))
    }

    /// `playerEntity`：`PLAYER_ID == player.id` 的第一个实体。
    pub fn player_entity(&self) -> Option<&Entity> {
        let id = self.player.id;
        self.entities
            .iter()
            .find(|e| e.tag(GameTag::PlayerId) == id)
    }

    /// `opponentEntity`：有 `PLAYER_ID` 且不是我方的第一个实体。
    pub fn opponent_entity(&self) -> Option<&Entity> {
        let id = self.player.id;
        self.entities
            .iter()
            .find(|e| e.has(GameTag::PlayerId) && e.tag(GameTag::PlayerId) != id)
    }

    /// `entity.isPlayer(eventHandler:)`。
    pub fn is_player_entity(&self, e: &Entity) -> bool {
        e.tag(GameTag::PlayerId) == self.player.id
    }

    /// `determinedPlayers()`。
    pub fn determined_players(&self) -> bool {
        self.player.id > 0 && self.opponent.id > 0
    }

    fn log_game_type_name(&self) -> Option<&str> {
        if self.is_in_menu {
            return None;
        }
        self.log_game_type.as_deref().filter(|t| *t != "GT_UNKNOWN")
    }

    /// `isBattlegroundsMatch()`（离线只有日志 `GameType=` 可用）。
    pub fn is_battlegrounds_match(&self) -> bool {
        self.log_game_type_name()
            .is_some_and(|t| t.starts_with("GT_BATTLEGROUNDS"))
    }

    /// `isTraditionalHearthstoneMatch`。
    pub fn is_traditional_match(&self) -> bool {
        match self.log_game_type_name() {
            Some(t) => !t.starts_with("GT_BATTLEGROUNDS") && !t.starts_with("GT_MERCENARIES"),
            None => false,
        }
    }

    /// `currentGameType` 的 Oracle 写法（离线 = 日志兜底值）。
    pub fn current_game_type(&self) -> &str {
        self.log_game_type_name().unwrap_or("GT_UNKNOWN")
    }

    /// `currentFormatType` 的 Oracle 写法。
    pub fn current_format_type(&self) -> &str {
        if self.is_in_menu {
            return "FT_UNKNOWN";
        }
        self.log_format_type.as_deref().unwrap_or("FT_UNKNOWN")
    }

    /// `isMulliganDone()`。
    pub fn is_mulligan_done(&self) -> bool {
        if self.is_battlegrounds_match() {
            return true;
        }
        let done = i64::from(hs_model::Mulligan::Done.to_u32());
        let player = self.entities.iter().find(|e| self.is_player_entity(e));
        let opponent = self
            .entities
            .iter()
            .find(|e| e.has(GameTag::PlayerId) && !self.is_player_entity(e));
        match (player, opponent) {
            (Some(p), Some(o)) => {
                p.tag(GameTag::MulliganState) == done && o.tag(GameTag::MulliganState) == done
            }
            _ => false,
        }
    }

    /// `turnNumber()`。
    pub fn turn_number(&self) -> i64 {
        if !self.is_mulligan_done() {
            return 0;
        }
        match self.game_entity() {
            Some(g) => (g.tag(GameTag::Turn) + 1) / 2,
            None => 0,
        }
    }

    /// 估算堆内存（字节），供检查点环内存摸底。
    pub fn heap_bytes(&self) -> usize {
        self.entities.heap_bytes()
            + self.parser.tmp_entities.capacity() * size_of::<Entity>()
            + self
                .parser
                .tmp_entities
                .iter()
                .map(Entity::heap_bytes)
                .sum::<usize>()
            + self.parser.queue.capacity() * size_of::<QueuedTagAction>()
            + self.parser.blocks.heap_bytes()
            + self.turn_queue.capacity() * size_of::<PlayerTurn>()
            + (self.deferred_checks.capacity() + self.postponed_checks.capacity())
                * size_of::<DeferredCheck>()
    }
}
