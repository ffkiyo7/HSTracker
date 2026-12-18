//! 连续会话重放（T2-09 §3.4，Q10）：用 `hs-io` 把一个 GM7 会话目录的 4 份日志从头读到尾，**一个
//! 引擎**一路喂下去——不按局切分、不在局间 `reset`、不绑局前已知的卡组；开局、卡组、排队态、MatchInfo
//! 全由引擎自己看 `LoadingScreen` 与 [`hs_io::SessionFeeder`] 的实时推断给出。
//!
//! 对局结构（`split_games`）只用来**观察**：决定在哪些行采样（与独立重放同一套 [`PassCursor`]）、
//! 采样交给哪一局的 Oracle 对齐器。每局的快照与该局独立重放的 Golden Oracle 逐条比。
//!
//! 只支持全部对局都走真实 `LoadingScreen` 开局的会话：合成开局 / 合成重连本身就是导出器按局切分后
//! 补的输入（`per_game_independent_replay` / `synthetic_reconnect_resets`），连续喂法里没有对应物。

use std::path::Path;

use hs_engine::SessionState;
use hs_io::{FeedAction, FeedConfig, FoundDeckOwned, SessionFeeder, SessionLine, SessionTailer};
use hs_log::TimelineLine;

use crate::OracleError;
use crate::adapter::EngineAdapter;
use crate::align::{AlignOutcome, Aligner};
use crate::deviation::ApprovedDeviation;
use crate::driver::{NoLifecycle, PassCursor, check_identity, compute_preferred_local_name};
use crate::manifest::{ManifestGame, read_verified};
use crate::project::{AsEngineRef, DiffScope, ReplayEngine};
use crate::record::OracleGame;
use crate::structure::{BoundDeck, GameSpec, MatchInfo, bound_deck_from_deckstring, split_games};

/// 会话态的粗分类（只记种类，排队阶段另记）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    /// 菜单 / 空闲
    Idle,
    /// 排队中
    InQueue,
    /// 对局中
    InGame,
}

impl SessionKind {
    fn of(s: &SessionState) -> Self {
        match s {
            SessionState::Idle => Self::Idle,
            SessionState::InQueue { .. } => Self::InQueue,
            SessionState::InGame(_) => Self::InGame,
        }
    }
}

/// 会话态的一次变化。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTransition {
    /// 变成什么
    pub to: SessionKind,
    /// 触发变化的行（`文件名:行号`）
    pub at: String,
    /// 变成 `InQueue` 时排队卡组名（没有卡组为 `None`）
    pub queue_deck: Option<String>,
}

/// 一局的连续重放结果。
#[derive(Debug)]
pub struct ContinuousGame {
    /// slug
    pub slug: String,
    /// 对账结果（与独立重放同一个对齐器）。
    pub outcome: AlignOutcome,
    /// 入口处实时绑定的卡组名（`None` = 没绑）。
    pub bound_deck: Option<String>,
    /// 引擎 `deck_mismatch()`（首段结束或局末取）。
    pub deck_mismatch: Option<String>,
    /// 入口行（`Gameplay.Start`）喂进去之前的会话态。
    pub session_before_entry: SessionKind,
}

/// 一个会话的连续重放结果。
#[derive(Debug)]
pub struct ContinuousSession {
    /// 会话目录（相对语料根）。
    pub dir: String,
    /// 各局结果（按局号）。
    pub games: Vec<ContinuousGame>,
    /// 整个会话里会话态的全部变化（含首个状态）。
    pub transitions: Vec<SessionTransition>,
    /// 4 份日志归并后的总行数。
    pub merged_lines: usize,
}

fn decode(found: Option<&FoundDeckOwned>) -> Option<BoundDeck> {
    found.and_then(|d| bound_deck_from_deckstring(&d.name, &d.deck_string, hs_carddb::db()))
}

fn apply(adapter: &mut EngineAdapter, actions: Vec<FeedAction>, bound: &mut Option<String>) {
    for a in actions {
        match a {
            FeedAction::QueueState {
                find_game_state,
                deck,
            } => {
                let deck = decode(deck.as_ref());
                adapter.queue_state(&find_game_state, deck.as_ref());
            }
            FeedAction::BindDeck(deck) => {
                let deck = decode(deck.as_ref());
                *bound = deck.as_ref().map(|d| d.name.clone());
                adapter.bind_deck(deck.as_ref());
            }
            FeedAction::MatchInfo(p) => adapter.apply_match_info(&MatchInfo {
                local_id: hs_model::PlayerId(p.local_id),
                local_name: p.local_name,
                opponent_id: hs_model::PlayerId(p.opponent_id),
                opponent_name: p.opponent_name,
            }),
        }
    }
}

struct Active<'o> {
    game: usize,
    cursor: PassCursor<'o>,
    aligner: Aligner<'o>,
    bound_deck: Option<String>,
    session_before_entry: SessionKind,
}

/// 连续重放 `session_dir`（如 `raw/Hearthstone_2026_12_05_19_45_39`）并逐局对账。
///
/// 结构失配（切分与 manifest 不一致、有合成开局的局）返回 `InvalidData`；单局差异记在结果里。
pub fn run_continuous_session(
    oracle_dir: &Path,
    session_dir: &str,
    scope: &DiffScope,
    all_diffs: bool,
) -> Result<ContinuousSession, OracleError> {
    let manifest = crate::manifest::load_manifest(oracle_dir)?;
    let repo_root = crate::manifest::find_repo_root()?;
    let corpus_root = crate::manifest::corpus_root_from_oracle_dir(oracle_dir);
    let inputs = crate::manifest::load_inputs_for(oracle_dir, &repo_root)?;
    let preferred = compute_preferred_local_name(
        &repo_root,
        &corpus_root,
        &inputs,
        &std::collections::BTreeMap::new(),
    )?;

    let mut manifest_games: Vec<&ManifestGame> = manifest
        .games
        .iter()
        .filter(|g| g.source_path == session_dir && g.variant.is_none())
        .collect();
    manifest_games.sort_by_key(|g| g.game_index);
    if manifest_games.is_empty() {
        return Err(OracleError::InvalidData(format!(
            "manifest 里没有会话 {session_dir} 的对局"
        )));
    }
    if let Some(g) = manifest_games
        .iter()
        .find(|g| g.game_start_source != "loading_screen")
    {
        return Err(OracleError::InvalidData(format!(
            "{}：合成开局（{}），连续重放只支持真实 LoadingScreen 开局的会话",
            g.slug, g.game_start_source
        )));
    }

    // 1. 用 hs-io 读整个会话目录（一批读完；分批续读与整读一致已由 hs-io 的测试保证）。
    let mut tailer = SessionTailer::new(corpus_root.join(session_dir));
    let batch = tailer.poll().map_err(|e| OracleError::Io {
        path: corpus_root.join(session_dir),
        source: e,
    })?;
    let (merged, lex_errors) = batch.merged();
    if let Some(e) = lex_errors.first() {
        return Err(OracleError::InvalidData(format!("{session_dir}：{e}")));
    }
    let timeline: Vec<TimelineLine<'_>> =
        merged.iter().filter_map(SessionLine::as_timeline).collect();
    let has_ls = timeline
        .iter()
        .any(|l| matches!(l, TimelineLine::LoadingScreen(_)));
    let specs: Vec<GameSpec> = split_games(&timeline, has_ls);
    if specs.len() != manifest_games.len() {
        return Err(OracleError::InvalidData(format!(
            "{session_dir}：切出 {} 局，manifest 有 {} 局",
            specs.len(),
            manifest_games.len()
        )));
    }
    for (spec, mg) in specs.iter().zip(&manifest_games) {
        if spec.index != mg.game_index
            || spec.segments.len() != mg.segments
            || spec.truncated != mg.truncated
            || spec.game_start_source() != mg.game_start_source
        {
            return Err(OracleError::InvalidData(format!(
                "{}：对局切分与 manifest 不一致",
                mg.slug
            )));
        }
    }

    // 2. 各局 Oracle
    let mut oracles: Vec<OracleGame> = Vec::with_capacity(manifest_games.len());
    for mg in &manifest_games {
        let bytes = read_verified(&oracle_dir.join(&mg.file), Some(&mg.sha256), false)?;
        let mut game = crate::record::parse_oracle_jsonl_with_panels(
            &bytes,
            &mg.slug,
            &scope.unexcluded_panels(),
        )?;
        if let Some(layer) = &scope.related_layer {
            crate::related::filter_oracle_game(&mut game, layer);
        }
        oracles.push(game);
    }
    let deviations: Vec<Vec<&'static ApprovedDeviation>> = manifest_games
        .iter()
        .map(|mg| ApprovedDeviation::for_game(&mg.slug))
        .collect();

    // 3. 一个引擎、一个喂法，从头到尾
    let mut adapter = EngineAdapter::for_scope(scope);
    let mut feeder = SessionFeeder::new(FeedConfig {
        local_player_name: preferred,
    });
    let mut games: Vec<ContinuousGame> = Vec::with_capacity(specs.len());
    let mut transitions: Vec<SessionTransition> = Vec::new();
    let mut last_kind: Option<SessionKind> = None;
    let mut bound_name: Option<String> = None;
    let mut next_game = 0usize;
    let mut active: Option<Active<'_>> = None;
    let mut ti = 0usize;

    for line in &merged {
        let is_timeline = line.as_timeline().is_some();
        if is_timeline {
            let l = &timeline[ti];
            // 进局
            if active.is_none() && next_game < specs.len() && ti == specs[next_game].entry_index {
                let g = next_game;
                next_game += 1;
                active = Some(Active {
                    game: g,
                    cursor: PassCursor::new(&specs[g], true),
                    aligner: Aligner::new(&oracles[g], scope, all_diffs)
                        .with_deviations(&deviations[g]),
                    bound_deck: None,
                    session_before_entry: SessionKind::of(&adapter.engine().state().session),
                });
            }
            match active.as_mut() {
                Some(a) => {
                    let mut er = adapter.engine_ref();
                    a.cursor.step(
                        ti,
                        l,
                        "Power.log",
                        &mut er,
                        &mut a.aligner,
                        &mut NoLifecycle,
                    );
                }
                None => {
                    adapter.push(l);
                }
            }
        }
        let actions = feeder.on_line(line);
        let entry_bind = actions.iter().any(|a| matches!(a, FeedAction::BindDeck(_)));
        apply(&mut adapter, actions, &mut bound_name);
        if entry_bind && let Some(a) = active.as_mut() {
            a.bound_deck.clone_from(&bound_name);
        }

        let st = &adapter.engine().state().session;
        let kind = SessionKind::of(st);
        if last_kind != Some(kind) {
            let at = line.at();
            transitions.push(SessionTransition {
                to: kind,
                at: format!("{}:{}", at.source.file_name(), at.line_no),
                queue_deck: match st {
                    SessionState::InQueue { deck, .. } => {
                        deck.as_ref().map(|_| bound_or_queue_name(&feeder))
                    }
                    _ => None,
                },
            });
            last_kind = Some(kind);
        }

        if is_timeline {
            // 出局：COMPLETE 或走到切分的末行
            let finished = active
                .as_ref()
                .is_some_and(|a| a.cursor.completed() || ti + 1 >= specs[a.game].end_index);
            if finished && let Some(a) = active.take() {
                let mut er = adapter.engine_ref();
                let mut aligner = a.aligner;
                let pass = a
                    .cursor
                    .finish(&timeline, "Power.log", &mut er, &mut aligner);
                let header = er
                    .view()
                    .project_header(&manifest_games[a.game].slug, None)
                    .into_owned();
                aligner.check_header(&header, "Power.log");
                let mut outcome = aligner.finish();
                outcome.identity =
                    check_identity(pass.inferred_player_id, oracles[a.game].header.player_id);
                if let Some(crate::driver::IdentityCheck {
                    inferred,
                    oracle_player_id,
                    ok: false,
                }) = outcome.identity
                    && outcome.structural_error.is_none()
                {
                    outcome.structural_error =
                        Some(crate::align::StructuralMismatch::IdentityMismatch {
                            inferred,
                            oracle_player_id,
                        });
                }
                games.push(ContinuousGame {
                    slug: manifest_games[a.game].slug.clone(),
                    outcome,
                    bound_deck: a.bound_deck,
                    deck_mismatch: pass.mismatch,
                    session_before_entry: a.session_before_entry,
                });
            }
            ti += 1;
        }
    }
    if next_game != specs.len() {
        return Err(OracleError::InvalidData(format!(
            "{session_dir}：只进了 {next_game} / {} 局",
            specs.len()
        )));
    }

    Ok(ContinuousSession {
        dir: session_dir.to_owned(),
        games,
        transitions,
        merged_lines: merged.len(),
    })
}

fn bound_or_queue_name(feeder: &SessionFeeder) -> String {
    feeder
        .candidate_deck()
        .map_or_else(String::new, |d| d.name.clone())
}
