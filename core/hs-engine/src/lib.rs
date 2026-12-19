//! 确定性实体状态机与对局生命周期（T2-05）。
//!
//! 纯同步、纯值：`(GameState, InputEvent) -> GameState`。状态机内不读时钟、文件系统、随机数，
//! 没有 `Rc` / `RefCell` / 闭包队列；`GameState: Clone` 即完整快照，PLAY 检查点直接克隆。
//! 引擎不承载任何 Oracle 采样语义，只给出结构信号（[`StepOutput`] / [`EngineEvent`]）；
//! 对账适配层在 `hs-oracle/src/adapter.rs`（本 crate 不依赖 `hs-oracle`、零 `serde`）。
//!
//! 卡牌特例：区块产物与猜牌在 `card_hooks`（固定产物表 `card_tables`）、标签变化在 `tag_card_hooks`、
//! 牌的去向在 `player_events`、回合切换在 `turn_hooks`、高弗雷虚空在 `godfrey`、选择行在 `choices`。
//! 记牌器的行模型在 [`views`]，是状态的纯函数；`hs-rules` 归阶段 3。

#![forbid(unsafe_code)]

mod block;
mod card_hooks;
mod card_tables;
mod cards;
mod choices;
mod godfrey;
#[cfg(test)]
mod hook_tests;
#[cfg(test)]
mod legacy_check;
mod lifecycle;
mod player_events;
mod power;
mod rewind;
mod secrets;
mod state;
mod tag_actions;
mod tag_card_hooks;
mod turn_hooks;
pub mod views;
mod zone_latches;

use hs_carddb::CardIdx;
use hs_log::TimelineLine;
use hs_model::{EntityCardRef, GameTag, LogTime, Step, TrackerSettings, Zone};

pub use block::{Block, BlockStack};
pub use lifecycle::{MatchInfo, match_info_from_players};
pub use rewind::{CHECKPOINT_CAPACITY, CheckpointRing, PlayCheckpoint};
pub use state::{
    CardHookState, DeckCard, DeckLocation, DeckSideboard, DeckSpec, DeferredCheck, Entity,
    EntityArena, EntityInfo, FindGameState, GameResult, GameState, GodfreyCard, GuessedCardState,
    InGameInfo, KnownCard, Mode, OfferedChoice, ParserState, PendingChoice, PlayerState,
    PlayerTurn, PredictedCard, SessionState, Side, StoredCard, UNKNOWN_HUMAN_PLAYER,
};
pub use tag_actions::QueuedTagAction;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-engine";

/// 引擎输入。
#[derive(Debug, Clone)]
pub enum InputEvent<'a> {
    /// 归并时间轴上的一行（`Power.log` / `LoadingScreen.log`）。
    Line(&'a TimelineLine<'a>),
    /// `Game.reset()`（`Gameplay.Start` 或合成开局 / 重连前，`synthetic_reconnect_resets`）。
    Reset,
    /// 绑定卡组（`None` 表示不绑定）。
    BindDeck(Option<&'a DeckSpec>),
    /// 链接 / 取消链接对手卡组。
    LinkOpponentDeck(Option<&'a [DeckCard]>),
    /// 记牌器设置变了。
    SettingsChanged(TrackerSettings),
    /// 合成开局（segment 0 且没有真实 `LoadingScreen.log`）。
    SyntheticGameStart {
        /// 进入对局前的场景（练习 `Adventure`，其余 `Tournament`）。
        baseline: Mode,
        /// 本分段第一条块外 `BLOCK_START` 的时间。
        time: LogTime,
    },
    /// 合成重连（segment > 0）。
    SyntheticReconnect {
        /// 本分段第一条块外 `BLOCK_START` 的时间。
        time: LogTime,
    },
    /// MatchInfo（离线由日志玩家名补齐）。
    MatchInfo(&'a MatchInfo),
    /// 排队（`FindGame` 状态变化）；对局中忽略，`INVALID`（不排了）回到 `Idle`。
    QueueState {
        /// 排队阶段原文。
        find_game_state: &'a str,
        /// 排队卡组。
        deck: Option<&'a DeckSpec>,
    },
    /// `OfflineReplay.drainDeferredChecks()`：每次采样前、`COMPLETE` 之后各一次。
    DrainDeferred,
}

/// 引擎发出的结构事件（只有结构信号，不含采样语义）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineEvent {
    /// 命中 `TIME_000tb`，已滚回 PLAY 检查点。
    Rewind {
        /// 分段号。
        segment: u32,
        /// 被回溯的 PLAY 块开始行号。
        play_line_no: u32,
        /// 触发回溯的行号。
        rewind_line_no: u32,
    },
    /// 处理了 `TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE`（可能在块内）。
    GameComplete,
    /// 局末结算（`COMPLETE` 行处理完时的值；采 `game_end_summary` 前驱动仍要再排空一次）。
    GameEndSummary {
        /// 结果。
        result: GameResult,
        /// 是否投降。
        was_conceded: bool,
        /// 回合数（`turnNumber()`）。
        turns: i64,
    },
}

/// 一次 [`Engine::step`] 的输出。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepOutput {
    /// 处理前是否在块内。
    pub in_block_before: bool,
    /// 处理后是否在块内。
    pub in_block_after: bool,
    /// 结构事件。
    pub events: Vec<EngineEvent>,
    /// 本行属于被回溯的 Rewind 触发块尾巴，引擎没有处理（驱动也不得对它采样或计数）。
    pub skipped: bool,
}

/// 引擎：当前状态 + PLAY 检查点环。
#[derive(Debug, Clone, Default)]
pub struct Engine {
    state: GameState,
    checkpoints: CheckpointRing,
    /// 最近一次排空前的状态：仅当排空真的跑了检查、且下一行是 PLAY 块开始时用作检查点
    /// （旧版回溯重放会连同该行的采样与排空一起跳过）。
    pre_drain: Option<Box<GameState>>,
    /// Rewind 回滚后还要跳过的块层数（`TIME_000tb` 的 POWER 块 + 其直接父块，按 `BLOCK_END` 计；
    /// POWER 块在顶层时只有它自己）。`Reset` 与任何 `CREATE_GAME` 行清零。
    rewind_tail_depth: usize,
}

impl Engine {
    /// 干净引擎。
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前状态。
    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// 检查点环。
    pub fn checkpoints(&self) -> &CheckpointRing {
        &self.checkpoints
    }

    /// 检查点环当前堆内存估算（字节）。
    pub fn checkpoint_heap_bytes(&self) -> usize {
        self.checkpoints.heap_bytes()
    }

    /// 是否在块内。
    pub fn in_block(&self) -> bool {
        self.state.in_block()
    }

    /// 是否正处在被回溯的 Rewind 触发块尾巴里。
    pub fn skipping_rewound_tail(&self) -> bool {
        self.rewind_tail_depth > 0
    }

    /// 这一行喂进来时会不会被当作 Rewind 尾巴跳过（驱动据此决定不采样、不计数）。
    /// 尾巴里出现 `CREATE_GAME`（新对局 / 重连）时尾巴作废，该行照常处理。
    pub fn skips_rewound_tail_line(&self, line: &TimelineLine<'_>) -> bool {
        self.rewind_tail_depth > 0
            && matches!(line, TimelineLine::Power(l) if !l.content.contains("CREATE_GAME"))
    }

    /// 喂一个输入。
    pub fn step(&mut self, input: InputEvent<'_>) -> StepOutput {
        let in_block_before = self.state.in_block();
        let mut events = Vec::new();
        let mut skipped = false;
        // 卡组与设置来自外部，回溯时单独带过去，不影响检查点。
        let keeps_pre_drain = matches!(
            input,
            InputEvent::DrainDeferred
                | InputEvent::Line(_)
                | InputEvent::LinkOpponentDeck(_)
                | InputEvent::SettingsChanged(_)
        );
        match input {
            InputEvent::Line(line) => skipped = self.push_line(line, &mut events),
            InputEvent::Reset => {
                // 重连 / 新对局可能恰好落在尾巴里：不能把新分段的开局行当尾巴吞掉。
                self.rewind_tail_depth = 0;
                lifecycle::reset(&mut self.state);
            }
            InputEvent::BindDeck(deck) => self.state.bound_deck = deck.cloned(),
            InputEvent::LinkOpponentDeck(deck) => {
                self.state.known_opponent_deck = deck.map(<[DeckCard]>::to_vec);
            }
            InputEvent::SettingsChanged(settings) => self.state.settings = settings,
            InputEvent::SyntheticGameStart { baseline, time } => {
                lifecycle::synthetic_game_start(&mut self.state, baseline, time);
            }
            InputEvent::SyntheticReconnect { .. } => lifecycle::game_reconnect(&mut self.state),
            InputEvent::MatchInfo(info) => lifecycle::apply_match_info(&mut self.state, info),
            InputEvent::QueueState {
                find_game_state,
                deck,
            } => {
                // `INVALID`：不在排队了（取消、出错）。配上对局时的 `SERVER_GAME_STARTED → INVALID`
                // 由会话层吞掉（`hs_io::SessionFeeder`），排队态保持到开局。
                if self.state.session.in_game().is_none() {
                    self.state.session = if find_game_state == "INVALID" {
                        SessionState::Idle
                    } else {
                        SessionState::InQueue {
                            find_game_state: FindGameState(Box::from(find_game_state)),
                            deck: deck.cloned(),
                        }
                    };
                }
            }
            InputEvent::DrainDeferred => {
                let pending = !self.state.deferred_checks.is_empty()
                    || !self.state.postponed_checks.is_empty();
                self.pre_drain = pending.then(|| Box::new(self.state.clone()));
                lifecycle::drain_deferred(&mut self.state);
            }
        }
        if !keeps_pre_drain {
            self.pre_drain = None;
        }
        StepOutput {
            in_block_before,
            in_block_after: self.state.in_block(),
            events,
            skipped,
        }
    }

    /// 返回本行是否被当作 Rewind 尾巴跳过。
    fn push_line(&mut self, line: &TimelineLine<'_>, events: &mut Vec<EngineEvent>) -> bool {
        let pre_drain = self.pre_drain.take();
        if self.rewind_tail_depth > 0
            && let TimelineLine::Power(l) = line
            && l.content.contains("CREATE_GAME")
        {
            // GameState / PowerTaskList 的 `CREATE_GAME`：新对局或重连开始，尾巴作废，本行照常处理。
            self.rewind_tail_depth = 0;
        }
        if self.skips_rewound_tail_line(line)
            && let TimelineLine::Power(l) = line
        {
            // 旧版按时间闭区间跳行，会连带吞掉 Rewind 行之后同毫秒的触发块收尾；这里按块结构等价跳过：
            // `TIME_000tb` 的 POWER 块与其直接父块各自的 `BLOCK_END` 关闭为止（12-09 用户拍板 A）。
            let c = l.content;
            if !c.starts_with("GameState.") && !c.starts_with("PowerProcessor.EndCurrentTaskList") {
                if c.contains("BLOCK_START") {
                    self.rewind_tail_depth += 1;
                } else if c.contains("BLOCK_END") {
                    self.rewind_tail_depth -= 1;
                }
            }
            return true;
        }
        match line {
            TimelineLine::Power(l) => {
                if power::is_matched_play_block_start(l) {
                    let state = pre_drain.map_or_else(|| self.state.clone(), |b| *b);
                    self.checkpoints.push(PlayCheckpoint {
                        segment: self.state.segment(),
                        play_line_no: l.at.line_no,
                        play_time: l.time,
                        state,
                    });
                }
                power::handle_power_line(&mut self.state, l);
                lifecycle::record_hand_inference(&mut self.state);
            }
            TimelineLine::LoadingScreen(l) => {
                lifecycle::handle_loading_screen(&mut self.state, &l.event, l.time);
            }
        }
        if std::mem::take(&mut self.state.game_complete_signal) {
            events.push(EngineEvent::GameComplete);
            events.push(EngineEvent::GameEndSummary {
                result: self.state.game_result,
                was_conceded: self.state.was_conceded,
                turns: self.state.turn_number(),
            });
        }
        if std::mem::take(&mut self.state.rewind_requested)
            && let Some(cp) = self.checkpoints.pop_latest()
        {
            // 恢复检查点之前取当前块深度：POWER 块在顶层（无父块）时只跳到它自己的 `BLOCK_END`，
            // 不越界吞掉下一个顶层块。
            self.rewind_tail_depth = self.state.parser.blocks.depth().min(2);
            // 卡组与设置是用户给的，不随对局回溯。
            let old = std::mem::replace(&mut self.state, cp.state);
            self.state.bound_deck = old.bound_deck;
            self.state.known_opponent_deck = old.known_opponent_deck;
            self.state.settings = old.settings;
            events.push(EngineEvent::Rewind {
                segment: cp.segment,
                play_line_no: cp.play_line_no,
                rewind_line_no: line.at().line_no,
            });
        }
        false
    }

    /// 首张可见手牌推断出的我方 id。
    pub fn hand_inferred_player_id(&self) -> Option<u8> {
        self.state.hand_inferred_player_id
    }

    /// 当前回合（`turnNumber()`）。
    pub fn turn_number(&self) -> i64 {
        self.state.turn_number()
    }

    /// `GameEntity` 的 `STEP` 原始值。
    pub fn step_raw(&self) -> i64 {
        self.state.game_entity().map_or(0, |g| g.tag(GameTag::Step))
    }

    /// 绑定卡组与观测到的我方初始牌库是否不符（逐条照抄 `GoldenOracleExportTests.swift:645-668`）。
    pub fn deck_mismatch(&self) -> Option<String> {
        let st = &self.state;
        let deck = st.bound_deck.as_ref()?;
        let listed = |id: CardIdx| deck.cards.iter().any(|c| c.card.is(id));
        let side = |id: CardIdx| {
            let mut cards = deck.sideboards.iter().flat_map(|s| &s.cards);
            cards.any(|c| c.card.is(id))
        };
        let collectible = |id: &CardIdx| hs_carddb::db().card(*id).collectible();
        let mut missing: Vec<String> = Vec::new();
        for e in st.entities.iter() {
            if e.info.original_zone != Some(Zone::Deck)
                || e.info.original_controller != st.player.id
                || e.was_shuffled_into_deck
                || !e.has_card_id()
                || e.is_hero()
                || e.is_hero_power()
                || e.is_enchantment()
            {
                continue;
            }
            if e.info.created || e.creator_id() > 0 {
                continue;
            }
            let ids: Vec<CardIdx> = [&e.card, &e.info.original_card, &e.info.card_before_reveal]
                .into_iter()
                .filter_map(EntityCardRef::known)
                .filter(collectible)
                .collect();
            if ids.is_empty() {
                continue;
            }
            let shown = || e.card.log_id().unwrap_or_default();
            if e.was_set_aside_at_setup {
                if !ids.iter().any(|&id| side(id) || listed(id)) {
                    missing.push(format!("setaside:{}", shown()));
                }
            } else if !ids.iter().any(|&id| listed(id)) {
                missing.push(shown().to_owned());
            }
        }
        if missing.is_empty() {
            return None;
        }
        missing.sort();
        missing.dedup();
        Some(format!("not in the bound deck: {}", missing.join(",")))
    }
}

/// `OracleSerializer.zoneName`：枚举名大写，不认识的值 `UNKNOWN_<n>`。
pub fn zone_name(raw: i64) -> String {
    match u32::try_from(raw).ok().map(Zone::from_u32) {
        Some(z) if !matches!(z, Zone::Other(_)) => z
            .swift_name()
            .map_or_else(|| format!("UNKNOWN_{raw}"), str::to_ascii_uppercase),
        _ => format!("UNKNOWN_{raw}"),
    }
}

/// `OracleSerializer.stepName`。
pub fn step_name(raw: i64) -> String {
    match u32::try_from(raw).ok().map(Step::from_u32) {
        Some(s) if !matches!(s, Step::Other(_)) => s
            .swift_name()
            .map_or_else(|| format!("UNKNOWN_{raw}"), str::to_ascii_uppercase),
        _ => format!("UNKNOWN_{raw}"),
    }
}

/// `OracleSerializer.enumName(zone)`。
pub fn zone_enum_name(zone: Zone) -> String {
    zone.swift_name().map_or_else(
        || format!("{zone:?}").to_ascii_uppercase(),
        str::to_ascii_uppercase,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-engine");
        assert_eq!(hs_carddb::CRATE_NAME, "hs-carddb");
        assert_eq!(hs_model::CRATE_NAME, "hs-model");
        assert_eq!(hs_log::CRATE_NAME, "hs-log");
    }

    #[test]
    fn names() {
        assert_eq!(zone_name(1), "PLAY");
        assert_eq!(zone_name(0), "INVALID");
        assert_eq!(zone_name(99), "UNKNOWN_99");
        assert_eq!(step_name(4), "BEGIN_MULLIGAN");
        assert_eq!(zone_enum_name(Zone::Removedfromgame), "REMOVEDFROMGAME");
    }
}
