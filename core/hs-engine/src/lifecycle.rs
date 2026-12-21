//! 对局生命周期：重置、开局 / 重连（真实 `LoadingScreen` 与合成）、MatchInfo、双方身份、
//! 延迟排空、局末（`Game.swift`、`LoadingScreenHandler.swift`、`GameInfoHandler.swift`、
//! `GoldenOracleExportTests.swift:413-630`）。

use hs_log::LoadingScreenEvent;
use hs_log::power::GameInfo;
use hs_model::{CardType, EntityCardRef, GameTag, LogTime, Zone};
use hs_rules::counters::Counters;

use crate::state::{
    CardHookState, DeferredCheck, GameResult, GameState, InGameInfo, Mode, PlayerState,
    SessionState, UNKNOWN_HUMAN_PLAYER,
};
use crate::{godfrey, secrets, turn_hooks};

/// 开局 MatchInfo（离线由日志玩家名补齐，`match_info_from_log_player_names`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchInfo {
    /// 我方 PlayerID。
    pub local_id: i64,
    /// 我方名字。
    pub local_name: String,
    /// 对手 PlayerID。
    pub opponent_id: i64,
    /// 对手名字（匿名为空串）。
    pub opponent_name: String,
}

/// `Game.reset()`：只清 `Game` 自己的字段；解析器状态（区块栈、创建队列、tmpEntities）、
/// `isInMenu` / `gameEnded` / 场景、日志 `GameType`、绑定卡组与离线延迟检查都不清。
pub(crate) fn reset(st: &mut GameState) {
    st.game_result = GameResult::Unknown;
    st.was_conceded = false;
    st.last_id = 0;
    st.game_trigger_count = 0;
    st.entities.clear();
    st.joust_reveals = 0;
    st.last_play_block_time = None;
    st.setup_done = false;
    st.last_turn_start = [0, 0];
    st.parsed_build_number = false;
    st.player = PlayerState::default();
    st.players_determined_from_log = false;
    st.resolved_player_ids = None;
    st.hand_inferred_player_id = None;
    if let Some(deck) = &st.bound_deck {
        st.player.original_class = Some(deck.player_class.clone());
    }
    st.opponent = PlayerState::default();
    // 正在读的选择段落属于 `ChoicesHandler`，`reset()` 不清。
    st.hooks = CardHookState {
        pending_choice: st.hooks.pending_choice.take(),
        ..CardHookState::default()
    };
    // 计数器不在这里清：旧版 `Game.reset()` 不动 `CounterManager`，它只在开局与局末重建。奥秘则要清。
    st.rules.secrets.reset();
}

/// `Game.inMenu()`。
pub(crate) fn in_menu(st: &mut GameState) {
    if st.is_in_menu {
        return;
    }
    st.is_in_menu = true;
    st.session = SessionState::Idle;
}

/// `Game.gameStart(at:)`。
pub(crate) fn game_start(st: &mut GameState, time: LogTime) {
    let practice = st.current_game_type() == "GT_VS_AI";
    if practice
        && !st.is_in_menu
        && !st.handled_game_end
        && st.last_game_start_time.is_some_and(|last| time > last)
    {
        // adventureRestart：模拟一次投降结束。
        st.was_conceded = true;
        st.game_result = GameResult::Loss;
        game_end(st);
        in_menu(st);
    }
    st.last_game_start_time = Some(time);
    st.game_ended = false;
    st.is_in_menu = false;
    st.handled_game_end = false;
    st.rules.counters = Counters::default();
    st.session = SessionState::InGame(InGameInfo {
        mode: st.previous_mode.clone().unwrap_or_default(),
        game_type: Box::from(st.current_game_type()),
        format_type: Box::from(st.current_format_type()),
    });
}

/// `Game.gameEnd()`（`handleEndGame` 只记一次）。
pub(crate) fn game_end(st: &mut GameState) {
    // 旧版在 `handleEndGame` 之外，每次 `gameEnd()` 都清（Game.swift:2421）。
    st.rules.secrets.reset();
    if st.handled_game_end {
        return;
    }
    st.handled_game_end = true;
    // `handleEndGame` 末尾（Game.swift:2759）：不分对局类型都清。局末那条 `STATE=COMPLETE` 之后还会送给
    // 清零后的计数器，同旧版。
    st.rules.counters = Counters::default();
    if st.is_traditional_match() {
        st.opponent.is_playing_whizbang = false;
        st.known_opponent_deck = None;
    }
}

/// 合成开局（`GoldenOracleExportTests.swift:560-563`）。
pub(crate) fn synthetic_game_start(st: &mut GameState, baseline: Mode, time: LogTime) {
    st.previous_mode = Some(baseline);
    st.current_mode = Some(Mode::Gameplay);
    game_start(st, time);
}

/// `handleGameReconnect`：离线只有战棋 / 竞技场分支有动作，构筑什么都不改。
pub(crate) fn game_reconnect(_st: &mut GameState) {}

/// MatchInfo 替身（`OracleReplayer.applyMatchInfo`）。
pub(crate) fn apply_match_info(st: &mut GameState, info: &MatchInfo) {
    st.player.name = Box::from(info.local_name.as_str());
    st.opponent.name = Box::from(info.opponent_name.as_str());
    st.player.id = info.local_id;
    st.opponent.id = info.opponent_id;
    st.resolved_player_ids = Some((info.local_id, info.opponent_id));
}

/// `LoadingScreenHandler.handle`。
pub(crate) fn handle_loading_screen(
    st: &mut GameState,
    ev: &LoadingScreenEvent<'_>,
    time: LogTime,
) {
    match *ev {
        LoadingScreenEvent::SceneLoaded {
            prev_mode,
            curr_mode,
        } => {
            st.current_mode = Some(Mode::from_log_name(curr_mode));
            st.previous_mode = Some(Mode::from_log_name(prev_mode));
            let prev_gameplay = st.previous_mode == Some(Mode::Gameplay);
            let curr_gameplay = st.current_mode == Some(Mode::Gameplay);
            if prev_gameplay && !curr_gameplay {
                in_menu(st);
            }
            if !prev_gameplay && curr_gameplay {
                game_start(st, time);
            }
        }
        LoadingScreenEvent::Gameplay { method, .. } if method.starts_with("Start") => {
            // `line.contains("Gameplay.Start")`
            reset(st);
        }
        LoadingScreenEvent::MulliganGameStart { key, value }
            if key.contains("IsPastBeginPhase()") && value.starts_with("True") =>
        {
            game_reconnect(st);
        }
        _ => {}
    }
}

/// `GameInfoHandler.handle`（`GameState.DebugPrintGame` 行）。
pub(crate) fn handle_game_info(st: &mut GameState, info: &GameInfo<'_>) {
    match *info {
        GameInfo::BuildNumber(b) => {
            if !st.parsed_build_number {
                st.build_number = i64::from(b);
                st.parsed_build_number = true;
            }
        }
        GameInfo::GameType(t) => {
            if t.starts_with("GT_") {
                st.log_game_type = Some(Box::from(t));
            }
        }
        GameInfo::FormatType(t) => {
            if t.starts_with("FT_") {
                st.log_format_type = Some(Box::from(t));
            }
        }
        GameInfo::PlayerName { player_id, name } => {
            if name != UNKNOWN_HUMAN_PLAYER {
                let ids = &mut st.hooks.player_ids_by_name;
                let id = i64::from(player_id.0);
                match ids.iter_mut().find(|(n, _)| **n == *name) {
                    Some(entry) => entry.1 = id,
                    None => ids.push((Box::from(name), id)),
                }
            }
        }
        GameInfo::ScenarioId(_) => {}
    }
}

/// GameState `CREATE_GAME`（`GameInfoHandler` → `clearLogGameInfo`）。
pub(crate) fn clear_log_game_info(st: &mut GameState) {
    st.log_game_type = None;
    st.log_format_type = None;
}

/// 手牌推断：手里唯一带卡 id 的控制者是我方；两边都有可见牌时按唯一有隐藏牌的一方取另一侧
/// （`Game.determinePlayersFromLog`，`Game.swift:253-279`）。
pub(crate) fn infer_local_from_hand(st: &GameState) -> Option<i64> {
    let mut known = [false; 3];
    let mut hidden = [false; 3];
    for e in st.entities.iter() {
        if !e.is_in_zone(Zone::Hand) {
            continue;
        }
        let c = e.tag(GameTag::Controller);
        if c != 1 && c != 2 {
            continue;
        }
        if e.has_card_id() {
            known[c as usize] = true;
        } else {
            hidden[c as usize] = true;
        }
    }
    let only = |s: [bool; 3]| match (s[1], s[2]) {
        (true, false) => Some(1),
        (false, true) => Some(2),
        _ => None,
    };
    if let Some(id) = only(known) {
        Some(id)
    } else {
        only(hidden).map(|id: i64| id % 2 + 1)
    }
}

/// `Game.determinePlayersFromLog()`（没有 MatchInfo 时才生效）。
pub(crate) fn determine_players_from_log(st: &mut GameState) {
    if st.determined_players() || !st.is_traditional_match() {
        return;
    }
    let Some(local) = infer_local_from_hand(st) else {
        return;
    };
    st.player.id = local;
    st.opponent.id = local % 2 + 1;
    st.players_determined_from_log = true;
    st.resolved_player_ids = Some((st.player.id, st.opponent.id));
}

/// 记录首次手牌推断结果（不改双方 id，只供身份硬断言）。
pub(crate) fn record_hand_inference(st: &mut GameState) {
    if st.hand_inferred_player_id.is_some() {
        return;
    }
    if let Some(id) = infer_local_from_hand(st) {
        st.hand_inferred_player_id = u8::try_from(id).ok();
    }
}

/// `OfflineReplay.drainDeferredChecks()`：先把顺延的检查放回队首，再一批批跑空。
pub(crate) fn drain_deferred(st: &mut GameState) {
    if !st.postponed_checks.is_empty() {
        let mut checks = std::mem::take(&mut st.postponed_checks);
        checks.append(&mut st.deferred_checks);
        st.deferred_checks = checks;
    }
    while !st.deferred_checks.is_empty() {
        let batch = std::mem::take(&mut st.deferred_checks);
        for check in batch {
            run_deferred(st, check);
        }
    }
    // 旧版在每次刷新面板时清理；引擎以采样 / 快照之前的这个点为准。
    godfrey::settle(st);
}

fn run_deferred(st: &mut GameState, check: DeferredCheck) {
    match check {
        DeferredCheck::DrainTurnQueue => {
            // drainTurnQueueOffline：换牌没完成就顺延到下一次排空。
            if !st.is_mulligan_done() {
                st.postponed_checks.push(DeferredCheck::DrainTurnQueue);
                return;
            }
            for turn in std::mem::take(&mut st.turn_queue) {
                turn_hooks::handle_turn_start(st, turn);
            }
        }
        DeferredCheck::SetHero(id) => set_hero_offline(st, id),
        DeferredCheck::Secret(check) => secrets::run_check(st, check),
    }
}

/// `setHeroOffline`：玩家实体没就绪就顺延（hero_assignment_deferred_to_top_block_end）。
fn set_hero_offline(st: &mut GameState, id: u32) {
    let Some(player_entity) = st.player_entity() else {
        st.postponed_checks.push(DeferredCheck::SetHero(id));
        return;
    };
    if st.player.original_class.is_none() && i64::from(id) == player_entity.tag(GameTag::HeroEntity)
    {
        if let Some(card) = st.entities.get(id).map(|e| e.card.clone()) {
            set_hero(&mut st.player, &card);
        }
        return;
    }
    let Some(opponent_entity) = st.opponent_entity() else {
        st.postponed_checks.push(DeferredCheck::SetHero(id));
        return;
    };
    if st.opponent.original_class.is_none()
        && i64::from(id) == opponent_entity.tag(GameTag::HeroEntity)
        && let Some(card) = st.entities.get(id).map(|e| e.card.clone())
    {
        set_hero(&mut st.opponent, &card);
    }
}

/// `set(playerHero:)` / `set(opponentHero:)`：卡库里是英雄才记职业。
pub(crate) fn set_hero(p: &mut PlayerState, card: &EntityCardRef) {
    if let Some(c) = card.card()
        && c.card_type() == CardType::Hero
    {
        p.original_class = Some(Box::from(format!("{:?}", c.class()).to_lowercase()));
        p.hero_card = card.clone();
    }
}

/// `MatchInfoStandIn` 的选择规则（`GoldenOracleExportTests.swift:348-364`），供不经 `hs-oracle`
/// 的调用方（测试、实机）按日志 `PlayerID / PlayerName` 补齐 MatchInfo。
pub fn match_info_from_players(
    players: &[(i64, String)],
    preferred_local_name: Option<&str>,
) -> Option<MatchInfo> {
    let [(a_id, a_name), (b_id, b_name)] = players else {
        return None;
    };
    let ((l_id, l_name), (o_id, o_name)) =
        if a_name == UNKNOWN_HUMAN_PLAYER && b_name != UNKNOWN_HUMAN_PLAYER {
            ((b_id, b_name), (a_id, a_name))
        } else if b_name == UNKNOWN_HUMAN_PLAYER && a_name != UNKNOWN_HUMAN_PLAYER {
            ((a_id, a_name), (b_id, b_name))
        } else if let Some(p) = preferred_local_name
            && (a_name == p || b_name == p)
        {
            if a_name == p {
                ((a_id, a_name), (b_id, b_name))
            } else {
                ((b_id, b_name), (a_id, a_name))
            }
        } else {
            return None;
        };
    Some(MatchInfo {
        local_id: *l_id,
        local_name: l_name.clone(),
        opponent_id: *o_id,
        opponent_name: if o_name == UNKNOWN_HUMAN_PLAYER {
            String::new()
        } else {
            o_name.clone()
        },
    })
}
