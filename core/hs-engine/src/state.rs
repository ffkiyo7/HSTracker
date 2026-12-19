//! `GameState` 总装与解析器内部机件（T2-05 §3.1）。
//!
//! 实体、玩家等对局数据类型在 `hs-model`（12-12 拍板方案 C），这里重导出。全部类型都是纯值：`Clone`
//! 即完整深拷贝，`PartialEq` 逐字段比较；没有 `Rc` / `RefCell` / 侧挂可变缓存，检查点回滚直接 `clone()`
//! 整个 [`GameState`]。

use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub use hs_model::{
    Entity, EntityArena, EntityInfo, GameResult, GodfreyCard, GuessedCardState, Mode, PlayerState,
    PredictedCard, Side, StoredCard,
};
use hs_model::{EntityCardRef, GameTag, LogTime, TrackerSettings, Zone};

use crate::block::BlockStack;
use crate::tag_actions::QueuedTagAction;

/// 旧版 `UNKNOWN HUMAN PLAYER`（匿名对手的名字）。
pub const UNKNOWN_HUMAN_PLAYER: &str = "UNKNOWN HUMAN PLAYER";

/// 牌库里的位置（`DeckLocation`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeckLocation {
    /// 随机洗入
    #[default]
    Unknown,
    /// 顶部
    Top,
    /// 底部
    Bottom,
}

/// 当前块预计会生成的一张牌（`knownCardIds` 的元组）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownCard {
    /// 卡；[`EntityCardRef::None`] 表示只知道是某实体的复制品。
    pub card: EntityCardRef,
    /// 位置。
    pub location: DeckLocation,
    /// 复制自哪个实体（旧版 `copyOfCardId`，-1 表示当时对手没有手牌）。
    pub copy_of: Option<i64>,
    /// 附加信息取自哪个实体（旧版存 `EntityInfo` 引用，用到时才读）。
    pub info_of: Option<u32>,
}

/// 选择面板的一次选择（`ChoicesHandler.OfferedChoice` / `CompletedChoice`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfferedChoice {
    /// 选择 id。
    pub id: u32,
    /// `TaskList=`（可能没有）。
    pub task_list: Option<u32>,
    /// 选择方 `PlayerID`。
    pub player_id: i64,
    /// `ChoiceType=GENERAL`（发现 / 感知宝珠等；换牌不看）。
    pub is_general: bool,
    /// 来源实体（没有则 1，照抄旧版）。
    pub source_entity_id: u32,
    /// 给出的选项。
    pub offered: Vec<u32>,
    /// 选中的。
    pub chosen: Vec<u32>,
}

/// 正在读的选择段落（`ChoicesHandler._tmpChoice`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingChoice {
    /// 正在读给出的选项。
    Offering(OfferedChoice),
    /// 正在读选中的结果。
    Choosing(OfferedChoice),
}

/// 等任务表结束才给出的一组选项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedOffer {
    /// `TaskList=`。
    pub task_list: u32,
    /// 选择方 `PlayerID`。
    pub player_id: i64,
    /// 选项实体。
    pub offered: Vec<u32>,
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
    /// 奥秘的三处延迟检查（`secrets_avenge_…`、`secrets_reckoning_deferred_to_top_block_end`，
    /// 以及变形奥秘的移除）。
    Secret(hs_rules::secrets::SecretCheck),
}

/// 套牌里的一种牌。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckCard {
    /// 卡。
    pub card: EntityCardRef,
    /// 张数。
    pub count: u32,
}

impl DeckCard {
    /// 由卡 id 与张数建立。
    pub fn new(card_id: &str, count: u32) -> Self {
        Self {
            card: EntityCardRef::from_log(card_id),
            count,
        }
    }
}

/// 一组备牌（E.T.C. 或奇利亚斯豪华版 3000 型）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckSideboard {
    /// 带备牌的那张牌。
    pub owner: EntityCardRef,
    /// 备牌。
    pub cards: Vec<DeckCard>,
}

/// 绑定的卡组。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeckSpec {
    /// 职业（小写原文，`reset()` 时写进 `player.originalClass`）。
    pub player_class: Box<str>,
    /// 主卡表。
    pub cards: Vec<DeckCard>,
    /// 备牌。
    pub sideboards: Vec<DeckSideboard>,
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

/// 卡牌特例的跨块状态（`Game` 上的零散字段，全部随 `Game.reset()` 清零）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardHookState {
    /// 每个块预计生成的牌（`knownCardIds`，键为块 id，先进先出）。
    pub known_cards: BTreeMap<u32, Vec<KnownCard>>,
    /// 牌库位置计数（`dredgeCounter`，越大越新）。
    pub dredge_counter: i64,
    /// 进场次序计数。
    pub board_order_counter: u32,
    /// 上一张从手牌打出的实体（`lastCardPlayed`）。
    pub last_card_played: u32,
    /// 对手最近一次发现选中的实体（`lastEntityChosenOnDiscover`）。
    pub last_discover_choice: i64,
    /// 变色龙卡米洛斯变形揭示的手牌（实体, 卡）。
    pub chameleos_reveal: Option<(u32, EntityCardRef)>,
    /// 对手打出了三角测量。
    pub triangulate_played: bool,
    /// 灵质处决消灭的随从（键为 `PlayerID`）。
    pub slimed_minions: BTreeMap<i64, Vec<EntityCardRef>>,
    /// 本局进过场的随从（卡, 控制者），按进场顺序。
    pub minions_in_play: Vec<(EntityCardRef, i64)>,
    /// 抽到的疫病（栈）。
    pub last_plague_drawn: Vec<EntityCardRef>,
    /// 已处理过发射的块。
    pub starship_launch_block_ids: Vec<u32>,
    /// 牌组里混进对方牌的一方（阿扎莉娜，存原始控制者）。
    pub controllers_with_deck_copied_from_enemy: BTreeSet<i64>,
    /// 我方本回合用过英雄技能。
    pub player_used_hero_power: bool,
    /// 对手本回合用过英雄技能。
    pub opponent_used_hero_power: bool,
    /// 日志玩家名 → `PlayerID`。
    pub player_ids_by_name: Vec<(Box<str>, i64)>,
    /// 已读到的选择（`choicesById`）。
    pub choices: BTreeMap<u32, OfferedChoice>,
    /// 正在读的选择。
    pub pending_choice: Option<PendingChoice>,
    /// 带 `TaskList=` 的选项，等那个任务表结束才算给出（`choicesByTaskList`）。
    pub choices_by_task_list: Vec<QueuedOffer>,
    /// 正在攻击的实体（`attackingEntity`）。
    pub attacker: Option<u32>,
    /// 正在被攻击的实体（`defendingEntity`）。
    pub defender: Option<u32>,
    /// 最近一次给我方的选项（`player.offeredEntityIds`，含换牌；下一次选择才覆盖）。
    pub offered_entity_ids: Vec<u32>,
}

impl CardHookState {
    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        self.known_cards
            .values()
            .map(|v| v.capacity() * size_of::<KnownCard>() + size_of::<(u32, Vec<KnownCard>)>())
            .sum::<usize>()
            + self.minions_in_play.capacity() * size_of::<(EntityCardRef, i64)>()
            + self.choices.len() * size_of::<(u32, OfferedChoice)>()
            + self
                .choices
                .values()
                .map(|c| (c.offered.capacity() + c.chosen.capacity()) * 4)
                .sum::<usize>()
            + self.choices_by_task_list.capacity() * size_of::<QueuedOffer>()
            + self
                .choices_by_task_list
                .iter()
                .map(|q| q.offered.capacity() * 4)
                .sum::<usize>()
            + self.offered_entity_ids.capacity() * 4
    }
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
    /// 卡牌特例状态。
    pub hooks: CardHookState,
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
    /// 链接的对手卡组（`Player.knownOpponentDeck`，构筑局末清掉，`reset()` 不清）。
    pub known_opponent_deck: Option<Vec<DeckCard>>,
    /// 记牌器设置。
    pub settings: TrackerSettings,
    /// 会话态。
    pub session: SessionState,
    /// 阶段 3 规则状态（`hs-rules`，方案 C：作为 `GameState` 字段随 PLAY 检查点一起克隆）。
    pub rules: hs_rules::RulesState,
    /// 本局内见到的 GameState `CREATE_GAME` 次数（分段号 = 次数 - 1）；上一局已结束时的 `CREATE_GAME`
    /// 重新从 1 数。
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
            hooks: CardHookState::default(),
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
            known_opponent_deck: None,
            settings: TrackerSettings::default(),
            session: SessionState::Idle,
            rules: hs_rules::RulesState::default(),
            create_game_count: 0,
            rewind_requested: false,
            game_complete_signal: false,
        }
    }
}

impl GameState {
    /// 一方。
    pub fn side(&self, side: Side) -> &PlayerState {
        match side {
            Side::Player => &self.player,
            Side::Opponent => &self.opponent,
        }
    }

    /// 一方（可变）。
    pub fn side_mut(&mut self, side: Side) -> &mut PlayerState {
        match side {
            Side::Player => &mut self.player,
            Side::Opponent => &mut self.opponent,
        }
    }

    /// 旧版常见写法 `entity.isControlled(by: player.id) ? player : opponent`。
    pub fn side_of(&self, e: &Entity) -> Side {
        if e.is_controlled_by(self.player.id) {
            Side::Player
        } else {
            Side::Opponent
        }
    }

    /// 实体是否由这一方控制。
    pub fn is_controlled_by_side(&self, e: &Entity, side: Side) -> bool {
        e.is_controlled_by(self.side(side).id)
    }

    /// `player.playerEntities`（该方控制、且没有排队中的创建期标签），按 id 升序。
    pub fn side_entities(&self, side: Side) -> impl Iterator<Item = &Entity> + '_ {
        let id = self.side(side).id;
        self.entities
            .iter()
            .filter(move |e| !e.info.has_outstanding_tag_changes && e.is_controlled_by(id))
    }

    /// `player.hand` / `board` / `deck` / `graveyard`…，按 id 升序。
    pub fn side_in_zone(&self, side: Side, zone: Zone) -> impl Iterator<Item = &Entity> + '_ {
        self.side_entities(side).filter(move |e| e.is_in_zone(zone))
    }

    /// `player.revealedEntities`。
    pub fn revealed_entities(&self, side: Side) -> impl Iterator<Item = &Entity> + '_ {
        let id = self.side(side).id;
        // 食魂者之镰把实体直接建在坟场：对手的不算公开，我方的等换牌结束。
        let show_start_graveyard = side == Side::Player && self.is_mulligan_done();
        self.entities.iter().filter(move |e| {
            !e.info.has_outstanding_tag_changes
                && (e.is_controlled_by(id) || e.info.original_controller == id)
                && e.has_card_id()
                && (show_start_graveyard
                    || !(e.info.in_graveyard_at_start_of_game && e.is_in_zone(Zone::Graveyard)))
        })
    }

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
            + self.hooks.heap_bytes()
            + self.player.heap_bytes()
            + self.opponent.heap_bytes()
            + self.turn_queue.capacity() * size_of::<PlayerTurn>()
            + (self.deferred_checks.capacity() + self.postponed_checks.capacity())
                * size_of::<DeferredCheck>()
            + self.rules.heap_bytes()
    }
}
