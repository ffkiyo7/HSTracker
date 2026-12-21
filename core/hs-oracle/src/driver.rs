//! `runPass` 重放驱动移植（`GoldenOracleExportTests.swift:499-631`）与无引擎结构自洽校验。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

use hs_carddb::CardDb;
use hs_log::{
    FoundDeck, Line, LoadingScreenEvent, PowerEvent, SessionClock, TimelineLine, finding_blocks,
    lex_decks, lex_loading_screen, lex_power, merge_timeline,
};
use hs_model::SourceFile;

use crate::OracleError;
use crate::align::{AlignOutcome, Aligner};
use crate::deviation::ApprovedDeviation;
use crate::manifest::{
    FixtureInput, ManifestGame, OracleInputs, SessionInput, load_fixture_deck_file, read_verified,
    read_verified_allow_empty,
};
use crate::project::{AsEngineRef, BaselineMode, DiffScope, EngineRef, ReplayEngine, RewindEvent};
use crate::record::{
    OracleGame, OracleGameEndSummary, OracleMetaRecord, OracleRewind, OracleState, SampleKind,
};
use crate::structure::{
    BoundDeck, GameSpec, MatchInfo, is_block_end, is_block_start, is_complete, is_play_block_start,
    is_power_task_list, is_ptl_create_game, select_gm7_deck, split_games,
};

/// 源日志加载结果（一份 fixture 或一个 GM7 会话），供多局复用，避免重复词法解析。
#[derive(Debug)]
pub struct LoadedSource {
    /// fixture 原始文件名（如 `"2026-10-05-g7-rewind.log"`）或 GM7 `"Power.log"`。
    pub power_file_name: String,
    /// `Power.log` 原始字节。
    pub power_bytes: Vec<u8>,
    /// `LoadingScreen.log` 原始字节（fixture 为空）。
    pub loading_bytes: Vec<u8>,
    /// `Decks.log` 原始字节（fixture 为空）。
    pub decks_bytes: Vec<u8>,
    /// `Power.log` 各行起始字节偏移（按需建一次，供 `raw_log_line` O(1) 取行）。
    power_line_starts: OnceLock<Vec<usize>>,
    /// `LoadingScreen.log` 各行起始字节偏移（按需建一次，供 `raw_log_line` O(1) 取行）。
    loading_line_starts: OnceLock<Vec<usize>>,
    /// 会话时钟。
    pub clock: SessionClock,
    /// 是否有非空 `LoadingScreen` 通过过滤行。
    pub has_loading_screen: bool,
    /// 切分出的全部对局。
    pub games: Vec<GameSpec>,
    /// fixture 固定套牌（GM7 为 `None`）。
    pub fixture_deck: Option<BoundDeck>,
}

impl LoadedSource {
    /// 加载单份 fixture 源。
    pub fn load_fixture(
        repo_root: &Path,
        fixture: &FixtureInput,
        input_hashes: Option<&BTreeMap<String, String>>,
        verify_sha256: bool,
    ) -> Result<Self, OracleError> {
        let power_path = repo_root.join(&fixture.power);
        let power_bytes = read_verified(
            &power_path,
            input_hashes
                .and_then(|m| m.get(&fixture.power))
                .map(String::as_str),
            verify_sha256,
        )?;
        let deck_path = repo_root.join(&fixture.deck);
        let _ = read_verified(
            &deck_path,
            input_hashes
                .and_then(|m| m.get(&fixture.deck))
                .map(String::as_str),
            verify_sha256,
        )?;
        let deck_file = load_fixture_deck_file(&deck_path)?;
        let fixture_deck = BoundDeck::from_fixture_file(&deck_file);
        let power_file_name = Path::new(&fixture.power)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Power.log")
            .to_owned();
        let clock = SessionClock::without_start();
        let games = {
            let lines = lex_power_lines(&power_bytes, &clock, &power_file_name)?;
            let timeline: Vec<TimelineLine<'_>> =
                lines.into_iter().map(TimelineLine::Power).collect();
            split_games(&timeline, false)
        };
        Ok(Self {
            power_file_name,
            power_bytes,
            loading_bytes: Vec::new(),
            decks_bytes: Vec::new(),
            power_line_starts: OnceLock::new(),
            loading_line_starts: OnceLock::new(),
            clock,
            has_loading_screen: false,
            games,
            fixture_deck: Some(fixture_deck),
        })
    }

    /// 加载单个 GM7 会话源。
    pub fn load_gm7_session(
        corpus_root: &Path,
        session: &SessionInput,
        input_hashes: Option<&BTreeMap<String, String>>,
        verify_sha256: bool,
    ) -> Result<Self, OracleError> {
        let dir_name = Path::new(&session.dir)
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| OracleError::InvalidData(format!("无效会话目录：{}", session.dir)))?;
        let (_, clock) = SessionClock::from_session_dir(dir_name)
            .ok_or_else(|| OracleError::InvalidData(format!("会话目录名无法解析：{dir_name}")))?;

        let mut power_bytes = Vec::new();
        let mut loading_bytes = Vec::new();
        let mut decks_bytes = Vec::new();

        for file in &session.files {
            if file.role == "unused" {
                continue;
            }
            let rel = format!("{}/{}", session.dir, file.name);
            let full = corpus_root.join(&rel);
            let expected = input_hashes.and_then(|m| m.get(&rel)).map(String::as_str);
            let bytes = read_verified_allow_empty(&full, expected, verify_sha256)?;
            match file.role.as_str() {
                "power" => power_bytes = bytes,
                "loading_screen" => loading_bytes = bytes,
                "decks" => decks_bytes = bytes,
                _ => {}
            }
        }

        let (has_loading_screen, games) = {
            let power = lex_power_lines(&power_bytes, &clock, "Power.log")?;
            let loading = lex_loading_lines(&loading_bytes, &clock)?;
            let has_ls = !loading.is_empty();
            let merged: Vec<TimelineLine<'_>> = merge_timeline(power, loading).collect();
            (has_ls, split_games(&merged, has_ls))
        };

        Ok(Self {
            power_file_name: "Power.log".to_owned(),
            power_bytes,
            loading_bytes,
            decks_bytes,
            power_line_starts: OnceLock::new(),
            loading_line_starts: OnceLock::new(),
            clock,
            has_loading_screen,
            games,
            fixture_deck: None,
        })
    }

    /// 构造借用本源字节的归并时间轴。
    pub fn merged_timeline(&self) -> Result<Vec<TimelineLine<'_>>, OracleError> {
        let power = lex_power_lines(&self.power_bytes, &self.clock, &self.power_file_name)?;
        if self.loading_bytes.is_empty() {
            return Ok(power.into_iter().map(TimelineLine::Power).collect());
        }
        let loading = lex_loading_lines(&self.loading_bytes, &self.clock)?;
        Ok(merge_timeline(power, loading).collect())
    }

    /// 解析指定对局候选要绑定的套牌（逐条照抄 `GoldenOracleExportTests.swift:1182` 与 `gm7Deck` `:1151-1174`）：
    /// `variant == Some("nodeck")` 时为 `None`，否则优先用 fixture 卡组，其次按 `Decks.log` 时间窗选牌。
    /// 最终是否绑定由 [`drive_and_align`] 两遍重放里的 `OracleView::deck_mismatch()` 决定，
    /// 不读取 `manifest.json` 的 `deck_bound`。
    pub fn resolve_deck(
        &self,
        timeline: &[TimelineLine<'_>],
        spec: &GameSpec,
        variant: Option<&str>,
        db: &CardDb,
    ) -> Option<BoundDeck> {
        if variant == Some("nodeck") {
            return None;
        }
        if let Some(d) = &self.fixture_deck {
            return Some(d.clone());
        }
        if self.decks_bytes.is_empty() {
            return None;
        }
        let deck_lines: Vec<Line<'_, _>> = lex_decks(&self.decks_bytes, &self.clock)
            .filter_map(Result::ok)
            .collect();
        let found: Vec<FoundDeck<'_>> = finding_blocks(&deck_lines);
        select_gm7_deck(timeline, &self.games, spec, &found, db)
    }

    /// 按 `(source_file, 1-based line_no)` 取原始日志行文本（用于差异报告附带日志原文）。
    /// 每个源首次访问时只建一次行起始偏移索引，后续按行号 O(1) 切片。
    pub fn raw_log_line(&self, source_file: &str, line_no: u32) -> Option<String> {
        let idx = (line_no as usize).checked_sub(1)?;
        let (bytes, cache) = if source_file == "LoadingScreen.log" {
            (&self.loading_bytes, &self.loading_line_starts)
        } else {
            (&self.power_bytes, &self.power_line_starts)
        };
        let starts = cache.get_or_init(|| build_line_starts(bytes));
        let &start = starts.get(idx)?;
        if start > bytes.len() {
            return None;
        }
        let end = match starts.get(idx + 1) {
            Some(&next_start) => next_start.saturating_sub(1),
            None => bytes.len(),
        };
        let raw = bytes.get(start..end)?;
        let trimmed = raw.strip_suffix(b"\r").unwrap_or(raw);
        Some(String::from_utf8_lossy(trimmed).into_owned())
    }
}

fn build_line_starts(bytes: &[u8]) -> Vec<usize> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let mut starts = Vec::new();
    starts.push(0);
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

fn lex_power_lines<'a>(
    bytes: &'a [u8],
    clock: &SessionClock,
    name: &str,
) -> Result<Vec<Line<'a, PowerEvent<'a>>>, OracleError> {
    lex_power(bytes, clock)
        .map(|r| r.map_err(|e| OracleError::InvalidData(format!("{name} 词法错误：{e}"))))
        .collect()
}

fn lex_loading_lines<'a>(
    bytes: &'a [u8],
    clock: &SessionClock,
) -> Result<Vec<Line<'a, LoadingScreenEvent<'a>>>, OracleError> {
    lex_loading_screen(bytes, clock)
        .map(|r| {
            r.map_err(|e| OracleError::InvalidData(format!("LoadingScreen.log 词法错误：{e}")))
        })
        .collect()
}

fn source_file_name<'a>(line: &TimelineLine<'_>, power_file_name: &'a str) -> &'a str {
    match line.at().source {
        SourceFile::Power => power_file_name,
        other => other.file_name(),
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct DriverCheckpoint {
    segment: u32,
    play_line_no: u32,
    setup_pending: bool,
    out_of_block: usize,
    deck_checked: bool,
}

/// 驱动单局重放并对账（含 `deckMismatch` 两遍重放；严格照抄 `GoldenOracleExportTests.swift:499-631` 与 `:1182-1190`）：
///
/// 1. 先用 `make_engine()` 构造干净引擎并带 `deck` 重放第一遍（单遍执行，不偷看 Oracle `rewind` 标记）；
/// 2. 若 `deck.is_some()` 且局末 `engine.view().deck_mismatch().is_some()`，作废第一遍全部暂存采样、
///    差异与结构状态，再用 `make_engine()` 构造全新干净引擎以 `deck = None` 重跑第二遍；
/// 3. 最终对账结果完全来自有效那一遍；两遍的卡组判定过程记在 [`AlignOutcome::deck_pass`]。
///
/// 真引擎经 [`EngineRef::Real`] 驱动，不会收到采样钩子；只有替身（[`EngineRef::StandIn`]）收到。
/// 有效那一遍里首次出现的 `hand_inferred_player_id` 与 Oracle `header.player_id`（> 0 时）比对，
/// 不一致或没推断出来都记为结构失配（README 退出标准 4 的身份硬断言）。
#[allow(clippy::too_many_arguments)]
pub fn drive_and_align<E, F>(
    timeline: &[TimelineLine<'_>],
    spec: &GameSpec,
    power_file_name: &str,
    slug: &str,
    variant: Option<&str>,
    deck: Option<&BoundDeck>,
    match_info: Option<&MatchInfo>,
    mut make_engine: F,
    oracle: &OracleGame,
    scope: &DiffScope,
    all_diffs: bool,
    deviations: &[&'static ApprovedDeviation],
) -> AlignOutcome
where
    E: AsEngineRef,
    F: FnMut() -> E,
{
    let (mut engine, mut aligner, pass, deck_pass) = run_passes(
        timeline,
        spec,
        power_file_name,
        deck,
        match_info,
        &mut make_engine,
        || Aligner::new(oracle, scope, all_diffs).with_deviations(deviations),
    );
    let engine_ref = engine.engine_ref();
    let is_real = matches!(engine_ref, EngineRef::Real(_));
    // header 在整局跑完后才完整（build_number / game_type / format_type / player_id / opponent_id）。
    let header = engine_ref.view().project_header(slug, variant);
    aligner.check_header(&header, power_file_name);
    drop(header);

    let mut outcome = aligner.finish();
    outcome.deck_pass = deck_pass;
    // 身份硬断言只针对真引擎：替身没有实体状态，谈不上「推断」。
    if is_real {
        outcome.identity = check_identity(pass.inferred_player_id, oracle.header.player_id);
    }
    if let Some(IdentityCheck {
        inferred,
        oracle_player_id,
        ok: false,
    }) = outcome.identity
        && outcome.structural_error.is_none()
    {
        outcome.structural_error = Some(crate::align::StructuralMismatch::IdentityMismatch {
            inferred,
            oracle_player_id,
        });
    }
    outcome
}

/// 卡组绑定两遍重放的过程记录（引擎实测，不读 `manifest.json`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeckPass {
    /// 第一遍是否绑定了候选卡组。
    pub deck_bound: bool,
    /// 第一遍引擎 `OracleView::deck_mismatch()` 的返回值（没绑卡组时为 `None`）。
    pub first_pass_mismatch: Option<String>,
    /// 是否因不符作废第一遍、解绑卡组从干净引擎重跑了第二遍。
    pub replayed_without_deck: bool,
}

/// 不对账、只跑引擎的两遍重放：与 [`drive_and_align`] 共用同一套生命周期时序与两遍判定，
/// 用于在没有 Oracle 语料时直接检验引擎的卡组判定（`deck_mismatch`）。
pub fn replay_deck_check<E, F>(
    timeline: &[TimelineLine<'_>],
    spec: &GameSpec,
    power_file_name: &str,
    deck: Option<&BoundDeck>,
    match_info: Option<&MatchInfo>,
    mut make_engine: F,
) -> DeckPass
where
    E: AsEngineRef,
    F: FnMut() -> E,
{
    let (_, _, _, deck_pass) = run_passes(
        timeline,
        spec,
        power_file_name,
        deck,
        match_info,
        &mut make_engine,
        || NoSink,
    );
    deck_pass
}

/// 两遍重放的公共骨架：返回有效那一遍的引擎、采样接收方与结论。
fn run_passes<E, F, S, G>(
    timeline: &[TimelineLine<'_>],
    spec: &GameSpec,
    power_file_name: &str,
    deck: Option<&BoundDeck>,
    match_info: Option<&MatchInfo>,
    make_engine: &mut F,
    mut make_sink: G,
) -> (E, S, PassOutput, DeckPass)
where
    E: AsEngineRef,
    F: FnMut() -> E,
    S: PassSink,
    G: FnMut() -> S,
{
    let mut engine = make_engine();
    let mut sink = make_sink();
    let first = drive_single_pass(
        timeline,
        spec,
        power_file_name,
        deck,
        match_info,
        engine.engine_ref(),
        &mut sink,
    );
    let mut deck_pass = DeckPass {
        deck_bound: deck.is_some(),
        first_pass_mismatch: first.mismatch.clone(),
        replayed_without_deck: false,
    };
    if deck.is_some() && first.mismatch.is_some() {
        drop(sink);
        drop(engine);
        let mut clean_engine = make_engine();
        let mut clean_sink = make_sink();
        let second = drive_single_pass(
            timeline,
            spec,
            power_file_name,
            None,
            match_info,
            clean_engine.engine_ref(),
            &mut clean_sink,
        );
        deck_pass.replayed_without_deck = true;
        return (clean_engine, clean_sink, second, deck_pass);
    }
    (engine, sink, first, deck_pass)
}

/// 单遍重放的结论。
#[derive(Debug)]
pub(crate) struct PassOutput {
    pub(crate) mismatch: Option<String>,
    pub(crate) inferred_player_id: Option<hs_model::PlayerId>,
}

/// 单遍重放的采样接收方：对账用 [`Aligner`]；只要引擎结论时用 [`NoSink`]。
pub(crate) trait PassSink {
    fn on_state_sample(
        &mut self,
        segment: u32,
        line_no: u32,
        source_file: &str,
        kind: SampleKind,
        state: &OracleState,
    );
    fn on_play_block_start(&mut self, segment: u32, play_line_no: u32);
    fn on_rewind(&mut self, event: RewindEvent, source_file: &str);
    fn on_game_end_summary(
        &mut self,
        segment: u32,
        line_no: u32,
        source_file: &str,
        summary: &OracleGameEndSummary,
    );
}

impl PassSink for Aligner<'_> {
    fn on_state_sample(
        &mut self,
        segment: u32,
        line_no: u32,
        source_file: &str,
        kind: SampleKind,
        state: &OracleState,
    ) {
        Aligner::on_state_sample(self, segment, line_no, source_file, kind, state);
    }
    fn on_play_block_start(&mut self, segment: u32, play_line_no: u32) {
        Aligner::on_play_block_start(self, segment, play_line_no);
    }
    fn on_rewind(&mut self, event: RewindEvent, source_file: &str) {
        Aligner::on_rewind(self, event, source_file);
    }
    fn on_game_end_summary(
        &mut self,
        segment: u32,
        line_no: u32,
        source_file: &str,
        summary: &OracleGameEndSummary,
    ) {
        Aligner::on_game_end_summary(self, segment, line_no, source_file, summary);
    }
}

/// 什么都不收：只跑引擎。
#[derive(Debug)]
struct NoSink;

impl PassSink for NoSink {
    fn on_state_sample(&mut self, _: u32, _: u32, _: &str, _: SampleKind, _: &OracleState) {}
    fn on_play_block_start(&mut self, _: u32, _: u32) {}
    fn on_rewind(&mut self, _: RewindEvent, _: &str) {}
    fn on_game_end_summary(&mut self, _: u32, _: u32, _: &str, _: &OracleGameEndSummary) {}
}

/// 单局的生命周期输入（开局、绑定卡组、MatchInfo）由谁给：独立重放照抄导出器，按局前切好的结构给
/// （[`KnownLifecycle`]）；连续会话重放由实时的 `hs_io::SessionFeeder` 在逐行之间给，这里不做事
/// （[`NoLifecycle`]，见 `crate::continuous`）。
pub(crate) trait Lifecycle {
    /// 合成开局 / 重连局的 `createIndex` 处（真 LoadingScreen 局不调）。
    fn at_create_index(&mut self, segment: u32, engine: &mut EngineRef<'_>);
    /// 合成开局 / 重连局的 setup 采样前（真 LoadingScreen 局不调）。
    fn at_setup(&mut self, segment: u32, time: hs_model::LogTime, engine: &mut EngineRef<'_>);
    /// 非 `PowerTaskList` 行喂完之后（Rewind 已处理）。
    fn after_other_line(&mut self, line: &TimelineLine<'_>, engine: &mut EngineRef<'_>);
    /// 一行处理完的末尾（PTL 行在 COMPLETE / Rewind / 尾巴处提前返回时不调）。
    fn at_line_end(&mut self, index: usize, engine: &mut EngineRef<'_>);
}

/// 独立重放：局前已知的卡组与 MatchInfo（`GoldenOracleExportTests.swift:499-631`）。
pub(crate) struct KnownLifecycle<'a> {
    spec: &'a GameSpec,
    deck: Option<&'a BoundDeck>,
    match_info: Option<&'a MatchInfo>,
    baseline: BaselineMode,
}

impl Lifecycle for KnownLifecycle<'_> {
    fn at_create_index(&mut self, segment: u32, engine: &mut EngineRef<'_>) {
        engine.reset();
        if segment == 0 {
            engine.bind_deck(self.deck);
        }
    }

    fn at_setup(&mut self, segment: u32, time: hs_model::LogTime, engine: &mut EngineRef<'_>) {
        if segment == 0 {
            engine.on_synthetic_game_start(self.baseline, time);
        } else {
            engine.on_synthetic_reconnect(time);
        }
        if let Some(info) = self.match_info {
            engine.apply_match_info(info);
        }
    }

    fn after_other_line(&mut self, line: &TimelineLine<'_>, engine: &mut EngineRef<'_>) {
        if let TimelineLine::LoadingScreen(ls) = line
            && is_match_info_trigger(ls.content)
            && let Some(info) = self.match_info
        {
            engine.apply_match_info(info);
        }
    }

    fn at_line_end(&mut self, index: usize, engine: &mut EngineRef<'_>) {
        if self.spec.real_loading_screen && index == self.spec.entry_index {
            engine.bind_deck(self.deck);
        }
    }
}

/// 不给任何生命周期输入（连续会话重放由调用方在逐行之间喂）。
pub(crate) struct NoLifecycle;

impl Lifecycle for NoLifecycle {
    fn at_create_index(&mut self, _: u32, _: &mut EngineRef<'_>) {}
    fn at_setup(&mut self, _: u32, _: hs_model::LogTime, _: &mut EngineRef<'_>) {}
    fn after_other_line(&mut self, _: &TimelineLine<'_>, _: &mut EngineRef<'_>) {}
    fn at_line_end(&mut self, _: usize, _: &mut EngineRef<'_>) {}
}

/// `LoadingScreen` 行是否触发 MatchInfo（导出器 `applyMatchInfo` 的两个时机）。
pub(crate) fn is_match_info_trigger(c: &str) -> bool {
    (c.starts_with("LoadingScreen.OnSceneLoaded")
        && c.contains("currMode=GAMEPLAY")
        && !c.contains("prevMode=GAMEPLAY"))
        || (c.starts_with("MulliganManager.HandleGameStart")
            && c.contains("IsPastBeginPhase()=True"))
}

/// 单局重放的逐行游标：采样时序（setup / out_of_block / block_end / segment_end / game_end_state /
/// eof）、重连分段与 Rewind 暂存全在这里，独立重放与连续会话重放共用。
pub(crate) struct PassCursor<'s> {
    spec: &'s GameSpec,
    check_deck: bool,
    segment: u32,
    setup_pending: bool,
    out_of_block: usize,
    driver_checkpoints: Vec<DriverCheckpoint>,
    completed: bool,
    // 对齐 GoldenOracleExportTests.swift:536-542：重连会重建全部实体，卡组只在首段结束时检查一次。
    deck_checked: bool,
    mismatch: Option<String>,
    inferred_player_id: Option<hs_model::PlayerId>,
}

impl<'s> PassCursor<'s> {
    /// `check_deck`：是否在首段结束 / 局末取 `deck_mismatch()`（独立重放 = 是否带了卡组）。
    pub(crate) fn new(spec: &'s GameSpec, check_deck: bool) -> Self {
        Self {
            spec,
            check_deck,
            segment: 0,
            setup_pending: true,
            out_of_block: 0,
            driver_checkpoints: Vec::new(),
            completed: false,
            deck_checked: false,
            mismatch: None,
            inferred_player_id: None,
        }
    }

    /// 已在 `STATE=COMPLETE` 处结束。
    pub(crate) const fn completed(&self) -> bool {
        self.completed
    }

    fn restore_after_rewind(&mut self, rw: RewindEvent) {
        if let Some(pos) = self
            .driver_checkpoints
            .iter()
            .rposition(|cp| cp.segment == rw.segment && cp.play_line_no == rw.play_line_no)
        {
            let cp = self.driver_checkpoints[pos];
            self.setup_pending = cp.setup_pending;
            self.out_of_block = cp.out_of_block;
            if !cp.deck_checked {
                self.deck_checked = false;
                self.mismatch = None;
            }
            self.driver_checkpoints.truncate(pos);
        }
    }

    fn sample<S: PassSink>(
        &self,
        engine: &mut EngineRef<'_>,
        sink: &mut S,
        line_no: u32,
        sfile: &str,
        kind: SampleKind,
    ) {
        engine.on_sample_point(self.segment, line_no, kind);
        engine.drain_deferred();
        let state = engine.view().project_state(self.segment);
        sink.on_state_sample(self.segment, line_no, sfile, kind, &state);
    }

    /// 处理时间轴第 `i` 行（`entry_index <= i < end_index`）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step<S: PassSink, L: Lifecycle>(
        &mut self,
        i: usize,
        l: &TimelineLine<'_>,
        power_file_name: &str,
        engine: &mut EngineRef<'_>,
        sink: &mut S,
        lifecycle: &mut L,
    ) {
        let spec = self.spec;
        let line_no = l.at().line_no;
        let sfile = source_file_name(l, power_file_name);

        // 1. 重连分段切换（boundaryIndex 之前采 segment_end）
        if (self.segment as usize) + 1 < spec.segments.len()
            && spec.segments[self.segment as usize + 1].boundary_index == i
        {
            self.sample(engine, sink, line_no, sfile, SampleKind::SegmentEnd);
            if self.check_deck && !self.deck_checked {
                self.mismatch = engine.view().deck_mismatch();
                self.deck_checked = true;
            }
            self.segment += 1;
            self.setup_pending = true;
            self.out_of_block = 0;
        }

        // 2. 合成开局/重连：先在 createIndex 处 reset + bind_deck（不可与下方 setup 合并）
        if !spec.real_loading_screen && i == spec.segments[self.segment as usize].create_index {
            lifecycle.at_create_index(self.segment, engine);
        }

        // 3. 已回溯的 Rewind 触发块尾巴：旧版 `isRewound` 跳过的行，不采样、不计块外行数。
        if engine.skips_rewound_tail_line(l) {
            engine.push(l);
            return;
        }

        // 4. PowerTaskList 行 vs 其他行
        if is_power_task_list(l) {
            // 在 `PLAY` 块开始行进入采样判定之前保存驱动与对齐器检查点（不设上限、不丢弃）：
            // 若该 PLAY 块被回溯，落在本行上的暂存 out_of_block 也需一并丢弃。
            if is_play_block_start(l) {
                self.driver_checkpoints.push(DriverCheckpoint {
                    segment: self.segment,
                    play_line_no: line_no,
                    setup_pending: self.setup_pending,
                    out_of_block: self.out_of_block,
                    deck_checked: self.deck_checked,
                });
                sink.on_play_block_start(self.segment, line_no);
            }

            let before_outside = !engine.in_block();
            let is_bs = is_block_start(l);
            if is_bs && before_outside {
                if self.setup_pending {
                    if !spec.real_loading_screen {
                        lifecycle.at_setup(self.segment, l.time(), engine);
                    }
                    self.sample(engine, sink, line_no, sfile, SampleKind::Setup);
                    self.setup_pending = false;
                    self.out_of_block = 0;
                } else if self.out_of_block > 0 {
                    self.sample(engine, sink, line_no, sfile, SampleKind::OutOfBlock);
                    self.out_of_block = 0;
                }
            }

            let complete_line = is_complete(l);
            if complete_line {
                self.sample(engine, sink, line_no, sfile, SampleKind::GameEndState);
            }

            let outcome = engine.push(l);
            if self.inferred_player_id.is_none() {
                self.inferred_player_id = engine.view().hand_inferred_player_id();
            }
            if let Some(rw) = outcome.rewind {
                self.restore_after_rewind(rw);
                sink.on_rewind(rw, sfile);
                return;
            }

            let after_outside = !outcome.in_block_after;
            if !before_outside && after_outside {
                self.sample(engine, sink, line_no, sfile, SampleKind::BlockEnd);
                self.out_of_block = 0;
            } else if before_outside && after_outside && !is_bs {
                self.out_of_block += 1;
            }

            if complete_line {
                engine.drain_deferred();
                let summary = engine
                    .view()
                    .project_game_end_summary(self.segment, line_no);
                sink.on_game_end_summary(self.segment, line_no, sfile, &summary);
                self.completed = true;
                return;
            }
        } else {
            let outcome = engine.push(l);
            if self.inferred_player_id.is_none() {
                self.inferred_player_id = engine.view().hand_inferred_player_id();
            }
            if let Some(rw) = outcome.rewind {
                self.restore_after_rewind(rw);
                sink.on_rewind(rw, sfile);
                return;
            }
            lifecycle.after_other_line(l, engine);
        }

        lifecycle.at_line_end(i, engine);
    }

    /// 局末：没走到 `COMPLETE` 的补一个 eof 采样；首段没检查过的检测绑定卡组是否不符
    /// （`GoldenOracleExportTests.swift:636-639`）。
    pub(crate) fn finish<S: PassSink>(
        mut self,
        timeline: &[TimelineLine<'_>],
        power_file_name: &str,
        engine: &mut EngineRef<'_>,
        sink: &mut S,
    ) -> PassOutput {
        let spec = self.spec;
        if !self.completed {
            let last_idx = spec.entry_index.max(spec.end_index.saturating_sub(1));
            if let Some(last) = timeline.get(last_idx) {
                let line_no = last.at().line_no;
                let sfile = source_file_name(last, power_file_name);
                self.sample(engine, sink, line_no, sfile, SampleKind::Eof);
            }
        }
        if self.check_deck && !self.deck_checked {
            self.mismatch = engine.view().deck_mismatch();
        }
        PassOutput {
            mismatch: self.mismatch,
            inferred_player_id: self.inferred_player_id,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn drive_single_pass<S: PassSink>(
    timeline: &[TimelineLine<'_>],
    spec: &GameSpec,
    power_file_name: &str,
    deck: Option<&BoundDeck>,
    match_info: Option<&MatchInfo>,
    mut engine_ref: EngineRef<'_>,
    sink: &mut S,
) -> PassOutput {
    let engine = &mut engine_ref;
    let mut lifecycle = KnownLifecycle {
        spec,
        deck,
        match_info,
        baseline: if spec.is_practice() {
            BaselineMode::Adventure
        } else {
            BaselineMode::Tournament
        },
    };
    let mut cursor = PassCursor::new(spec, deck.is_some());
    for (offset, l) in timeline[spec.entry_index..spec.end_index]
        .iter()
        .enumerate()
    {
        cursor.step(
            spec.entry_index + offset,
            l,
            power_file_name,
            engine,
            sink,
            &mut lifecycle,
        );
        if cursor.completed() {
            break;
        }
    }
    cursor.finish(timeline, power_file_name, engine, sink)
}

/// 身份硬断言结果（README 退出标准 4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdentityCheck {
    /// 引擎首张可见手牌推断出的我方 `PlayerId`（`None` 表示没推断出来）。
    pub inferred: Option<u8>,
    /// Oracle `header.player_id`。
    pub oracle_player_id: i64,
    /// 是否一致。
    pub ok: bool,
}

/// 只有 Oracle 自身没有确定的我方 id（`<= 0`）时不比（`None`）；
/// Oracle 有 id 而引擎没推断出来，与推断错误同等记为失败（`inferred = None`）。
pub(crate) fn check_identity(
    inferred: Option<hs_model::PlayerId>,
    oracle_player_id: i64,
) -> Option<IdentityCheck> {
    if oracle_player_id <= 0 {
        return None;
    }
    let inferred = inferred.map(|p| p.0);
    Some(IdentityCheck {
        inferred,
        oracle_player_id,
        ok: inferred.is_some_and(|i| i64::from(i) == oracle_player_id),
    })
}

/// 驱动产出的单条结构采样点（供无引擎结构自洽测试使用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmittedSamplePoint {
    /// 分段号。
    pub segment: u32,
    /// 行号。
    pub line_no: u32,
    /// 源文件名。
    pub source_file: String,
    /// 种类（6 种采样点或 `"game_end_summary"`）。
    pub kind: &'static str,
    /// 是否强制点。
    pub forced: bool,
}

/// 无引擎结构自洽结果。
#[derive(Debug, Clone)]
pub struct StructureCheckReport {
    /// 驱动产出的采样点总数（含可去重点）。
    pub total_emitted: usize,
    /// 匹配到的 Oracle 记录数（不含 header 与 rewind）。
    pub matched_oracle_records: usize,
    /// 匹配到的强制点数。
    pub forced_matched: usize,
}

/// 无引擎结构自洽检查（`T2-04.md` §5 第 2 条）：
///
/// 块深度直接由 `BLOCK_START` / `BLOCK_END` / `CREATE_GAME` 计数；允许读取 Oracle 的 `rewind`
/// 标记跳过回溯区间并在 rewind 行恢复到 play 行之前的块深度与 `out_of_block` 状态。
/// 校验：
/// 1. 对局切分（`segments` / `truncated` / `game_start_source`）与 `manifest` 一致；
/// 2. Oracle 每条状态/总结记录 `(segment, line_no, kind)` 按顺序出现在驱动产出的采样点序列中；
/// 3. 强制点与 Oracle 一一对应（既不漏也不多）。
pub fn verify_structure_self_consistency(
    timeline: &[TimelineLine<'_>],
    spec: &GameSpec,
    power_file_name: &str,
    manifest_game: &ManifestGame,
    oracle_meta: &[OracleMetaRecord],
) -> Result<StructureCheckReport, String> {
    if spec.segments.len() != manifest_game.segments {
        return Err(format!(
            "{}: segments 不一致（驱动 {} vs manifest {}）",
            manifest_game.slug,
            spec.segments.len(),
            manifest_game.segments
        ));
    }
    if spec.truncated != manifest_game.truncated {
        return Err(format!(
            "{}: truncated 不一致（驱动 {} vs manifest {}）",
            manifest_game.slug, spec.truncated, manifest_game.truncated
        ));
    }
    if spec.game_start_source() != manifest_game.game_start_source {
        return Err(format!(
            "{}: game_start_source 不一致（驱动 {} vs manifest {}）",
            manifest_game.slug,
            spec.game_start_source(),
            manifest_game.game_start_source
        ));
    }

    let rewinds: Vec<OracleRewind> = oracle_meta
        .iter()
        .filter_map(|r| match r {
            OracleMetaRecord::Rewind(rw) => Some(*rw),
            _ => None,
        })
        .collect();
    if rewinds.len() != manifest_game.rewind_count {
        return Err(format!(
            "{}: rewind_count 不一致（Oracle {} vs manifest {}）",
            manifest_game.slug,
            rewinds.len(),
            manifest_game.rewind_count
        ));
    }

    let emitted = collect_sampling_points_block_depth(timeline, spec, power_file_name, &rewinds);

    // 展开 Oracle 期望序列（跳过 header 和 rewind 标记）
    let mut expected: Vec<(u32, u32, &str, bool)> = Vec::new();
    for rec in oracle_meta {
        match rec {
            OracleMetaRecord::Header | OracleMetaRecord::Rewind(_) => {}
            OracleMetaRecord::State {
                kind,
                segment,
                line_no,
                ..
            } => expected.push((*segment, *line_no, kind.as_str(), kind.is_forced())),
            OracleMetaRecord::GameEndSummary { segment, line_no } => {
                expected.push((*segment, *line_no, "game_end_summary", true));
            }
        }
    }

    let mut ei = 0usize;
    let mut forced_matched = 0usize;
    for pt in &emitted {
        let hit = expected.get(ei).is_some_and(|&(seg, lno, kind, _)| {
            seg == pt.segment && lno == pt.line_no && kind == pt.kind
        });
        if hit {
            if pt.forced {
                forced_matched += 1;
            }
            ei += 1;
        } else if pt.forced {
            return Err(format!(
                "{}: 驱动产出强制点 (seg={}, line={}, kind={})，但 Oracle 期望 {:?}",
                manifest_game.slug,
                pt.segment,
                pt.line_no,
                pt.kind,
                expected.get(ei)
            ));
        }
    }

    if ei != expected.len() {
        return Err(format!(
            "{}: Oracle 有 {} 条记录未出现在驱动采样点序列中，首条为 {:?}",
            manifest_game.slug,
            expected.len() - ei,
            expected.get(ei)
        ));
    }

    let oracle_forced = expected.iter().filter(|e| e.3).count();
    if forced_matched != oracle_forced {
        return Err(format!(
            "{}: 强制点数不一致（匹配 {forced_matched} vs Oracle {oracle_forced}）",
            manifest_game.slug
        ));
    }

    Ok(StructureCheckReport {
        total_emitted: emitted.len(),
        matched_oracle_records: expected.len(),
        forced_matched,
    })
}

/// 仅用块深度计数器运行采样点驱动（用于无引擎结构自洽验证与离线 fixture 自检）。
pub fn collect_sampling_points_block_depth(
    timeline: &[TimelineLine<'_>],
    spec: &GameSpec,
    power_file_name: &str,
    rewinds: &[OracleRewind],
) -> Vec<EmittedSamplePoint> {
    let mut out = Vec::new();
    let mut segment: u32 = 0;
    let mut setup_pending = true;
    let mut out_of_block: usize = 0;
    let mut block_depth: usize = 0;
    let mut completed = false;
    let mut next_rw = 0usize;
    let mut in_rewind_span = false;
    let mut saved_before_play: Option<(usize, bool, usize)> = None;

    for (offset, l) in timeline[spec.entry_index..spec.end_index]
        .iter()
        .enumerate()
    {
        let i = spec.entry_index + offset;
        let line_no = l.at().line_no;
        let sfile = source_file_name(l, power_file_name);

        if (segment as usize) + 1 < spec.segments.len()
            && spec.segments[segment as usize + 1].boundary_index == i
        {
            out.push(EmittedSamplePoint {
                segment,
                line_no,
                source_file: sfile.to_owned(),
                kind: SampleKind::SegmentEnd.as_str(),
                forced: true,
            });
            segment += 1;
            setup_pending = true;
            out_of_block = 0;
        }

        // 注意：对齐旧版 Game.reset()，合成重连 createIndex 不重置 block_depth；
        // 块栈只在 PowerTaskList 的 CREATE_GAME（PowerGameStateParser.swift:1614）处归零。

        // 工具自测允许读 rewind 标记：进入 play_line_no 前保存块深度，区间内不计入块深度，
        // 遇到 rewind_line_no 时恢复。
        if matches!(l, TimelineLine::Power(_))
            && let Some(rw) = rewinds.get(next_rw)
        {
            if !in_rewind_span && line_no == rw.play_line_no {
                in_rewind_span = true;
                saved_before_play = Some((block_depth, setup_pending, out_of_block));
                if line_no == rw.rewind_line_no {
                    in_rewind_span = false;
                    next_rw += 1;
                }
                continue;
            }
            if in_rewind_span {
                if line_no == rw.rewind_line_no {
                    if let Some((bd, sp, oob)) = saved_before_play.take() {
                        block_depth = bd;
                        setup_pending = sp;
                        out_of_block = oob;
                    }
                    in_rewind_span = false;
                    next_rw += 1;
                }
                continue;
            }
        }
        if in_rewind_span {
            continue;
        }

        if is_power_task_list(l) {
            let before_outside = block_depth == 0;
            let is_bs = is_block_start(l);
            if is_bs && before_outside {
                if setup_pending {
                    out.push(EmittedSamplePoint {
                        segment,
                        line_no,
                        source_file: sfile.to_owned(),
                        kind: SampleKind::Setup.as_str(),
                        forced: true,
                    });
                    setup_pending = false;
                    out_of_block = 0;
                } else if out_of_block > 0 {
                    out.push(EmittedSamplePoint {
                        segment,
                        line_no,
                        source_file: sfile.to_owned(),
                        kind: SampleKind::OutOfBlock.as_str(),
                        forced: false,
                    });
                    out_of_block = 0;
                }
            }
            let complete_line = is_complete(l);
            if complete_line {
                out.push(EmittedSamplePoint {
                    segment,
                    line_no,
                    source_file: sfile.to_owned(),
                    kind: SampleKind::GameEndState.as_str(),
                    forced: true,
                });
            }

            if is_bs {
                block_depth += 1;
            } else if is_ptl_create_game(l) {
                block_depth = 0;
            } else if is_block_end(l) {
                block_depth = block_depth.saturating_sub(1);
            }

            let after_outside = block_depth == 0;
            if !before_outside && after_outside {
                out.push(EmittedSamplePoint {
                    segment,
                    line_no,
                    source_file: sfile.to_owned(),
                    kind: SampleKind::BlockEnd.as_str(),
                    forced: false,
                });
                out_of_block = 0;
            } else if before_outside && after_outside && !is_bs {
                out_of_block += 1;
            }

            if complete_line {
                out.push(EmittedSamplePoint {
                    segment,
                    line_no,
                    source_file: sfile.to_owned(),
                    kind: "game_end_summary",
                    forced: true,
                });
                completed = true;
                break;
            }
        }
    }

    if !completed {
        let last_idx = spec.entry_index.max(spec.end_index.saturating_sub(1));
        if let Some(last) = timeline.get(last_idx) {
            out.push(EmittedSamplePoint {
                segment,
                line_no: last.at().line_no,
                source_file: source_file_name(last, power_file_name).to_owned(),
                kind: SampleKind::Eof.as_str(),
                forced: true,
            });
        }
    }

    out
}

/// 根据 `ManifestGame.source_path` 从 `OracleInputs` 查找对应 fixture / session 定义。
pub fn find_fixture_input<'a>(
    inputs: &'a OracleInputs,
    source_path: &str,
) -> Option<&'a FixtureInput> {
    inputs.fixtures.iter().find(|f| f.power == source_path)
}

/// 根据 `ManifestGame.source_path` 从 `OracleInputs` 查找对应 GM7 session 定义。
pub fn find_session_input<'a>(
    inputs: &'a OracleInputs,
    source_path: &str,
) -> Option<&'a SessionInput> {
    inputs.gm7_sessions.iter().find(|s| s.dir == source_path)
}

/// 对账引擎选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    /// 默认真引擎 `hs-engine`（T2-05 起经 [`crate::adapter::EngineAdapter`] 接入）。
    Real,
    /// 替身 1：回放 Oracle 自身（期望 78 份 0 Diff）。
    Echo,
    /// 替身 2：空引擎（验证首差异报告、汇总表与不 panic）。
    Null,
}

impl EngineKind {
    /// 引擎名。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Real => "hs-engine",
            Self::Echo => "echo",
            Self::Null => "null",
        }
    }

    /// 解析 `--engine` 参数。
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "real" | "hs-engine" => Some(Self::Real),
            "echo" => Some(Self::Echo),
            "null" => Some(Self::Null),
            _ => None,
        }
    }
}

/// 批量对账运行配置。
#[derive(Debug, Clone)]
pub struct RunConfig {
    /// Oracle 语料根目录（含 `manifest.json` 与 `games/`）。
    pub oracle_dir: std::path::PathBuf,
    /// 引擎类型。
    pub engine: EngineKind,
    /// 对账口径。
    pub scope: DiffScope,
    /// 仅跑指定 slug（`None` 表示全部）。
    pub slugs: Option<Vec<String>>,
    /// 仅跑指定 `source_type`（如快档 `Some("fixture")`）。
    pub source_type_filter: Option<String>,
    /// 是否输出每局全部差异（`--all`）。
    pub all_diffs: bool,
    /// 是否校验 SHA-256（全量档默认 `true`，快档 `false`）。
    pub verify_sha256: bool,
}

/// 并行加载一组唯一源日志（fixture 或 GM7 会话）。
pub fn load_sources_parallel(
    repo_root: &Path,
    corpus_root: &Path,
    inputs: &OracleInputs,
    manifest: &crate::manifest::Manifest,
    games: &[&ManifestGame],
    verify_sha256: bool,
) -> Result<BTreeMap<String, LoadedSource>, OracleError> {
    let mut keys: Vec<(String, String)> = Vec::new();
    for g in games {
        let pair = (g.source_type.clone(), g.source_path.clone());
        if !keys.contains(&pair) {
            keys.push(pair);
        }
    }

    let threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(keys.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<Result<(String, LoadedSource), OracleError>>> =
        std::sync::Mutex::new(Vec::with_capacity(keys.len()));

    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((source_type, source_path)) = keys.get(idx) else {
                        break;
                    };
                    let loaded = if source_type == "fixture" {
                        match find_fixture_input(inputs, source_path) {
                            Some(f) => LoadedSource::load_fixture(
                                repo_root,
                                f,
                                Some(&manifest.inputs),
                                verify_sha256,
                            ),
                            None => Err(OracleError::InvalidData(format!(
                                "oracle-inputs.json 找不到 fixture：{source_path}"
                            ))),
                        }
                    } else {
                        match find_session_input(inputs, source_path) {
                            Some(sess) => LoadedSource::load_gm7_session(
                                corpus_root,
                                sess,
                                Some(&manifest.inputs),
                                verify_sha256,
                            ),
                            None => Err(OracleError::InvalidData(format!(
                                "oracle-inputs.json 找不到 GM7 会话：{source_path}"
                            ))),
                        }
                    };
                    results
                        .lock()
                        .unwrap()
                        .push(loaded.map(|src| (source_path.clone(), src)));
                }
            });
        }
    });

    let mut map = BTreeMap::new();
    for item in results.into_inner().unwrap() {
        let (path, src) = item?;
        map.insert(path, src);
    }
    Ok(map)
}

/// 按全语料范围（全部 fixture + 全部 GM7 会话）统计 `preferred_local_name`
/// （严格对齐 `GoldenOracleExportTests.swift:1340-1351`）。
///
/// 不随快档或 `--slugs` 子集变化；已加载在 `loaded_sources` 中的源直接复用其 `games`，
/// 其余源并行只读切分后立即释放原始日志字节。
pub fn compute_preferred_local_name(
    repo_root: &Path,
    corpus_root: &Path,
    inputs: &OracleInputs,
    loaded_sources: &BTreeMap<String, LoadedSource>,
) -> Result<Option<String>, OracleError> {
    enum MissingSource<'a> {
        Fixture(&'a FixtureInput),
        Session(&'a SessionInput),
    }

    let mut existing_games: Vec<&GameSpec> = Vec::new();
    let mut missing: Vec<MissingSource<'_>> = Vec::new();

    for f in &inputs.fixtures {
        if let Some(src) = loaded_sources.get(&f.power) {
            existing_games.extend(src.games.iter());
        } else {
            missing.push(MissingSource::Fixture(f));
        }
    }
    for s in &inputs.gm7_sessions {
        if let Some(src) = loaded_sources.get(&s.dir) {
            existing_games.extend(src.games.iter());
        } else {
            missing.push(MissingSource::Session(s));
        }
    }

    let mut extra_games: Vec<GameSpec> = Vec::new();
    if !missing.is_empty() {
        let threads = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1)
            .min(missing.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        let results: std::sync::Mutex<Vec<Result<Vec<GameSpec>, OracleError>>> =
            std::sync::Mutex::new(Vec::with_capacity(missing.len()));

        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    loop {
                        let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = missing.get(idx) else {
                            break;
                        };
                        let res = match item {
                            MissingSource::Fixture(f) => split_fixture_games_only(repo_root, f),
                            MissingSource::Session(sess) => {
                                split_session_games_only(corpus_root, sess)
                            }
                        };
                        results.lock().unwrap().push(res);
                    }
                });
            }
        });

        for item in results.into_inner().unwrap() {
            extra_games.extend(item?);
        }
    }

    Ok(crate::structure::most_frequent_name(
        existing_games.into_iter().chain(extra_games.iter()),
    ))
}

fn split_fixture_games_only(
    repo_root: &Path,
    fixture: &FixtureInput,
) -> Result<Vec<GameSpec>, OracleError> {
    let power_path = repo_root.join(&fixture.power);
    let power_bytes = read_verified(&power_path, None, false)?;
    let power_file_name = Path::new(&fixture.power)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Power.log");
    let clock = SessionClock::without_start();
    let lines = lex_power_lines(&power_bytes, &clock, power_file_name)?;
    let timeline: Vec<TimelineLine<'_>> = lines.into_iter().map(TimelineLine::Power).collect();
    Ok(split_games(&timeline, false))
}

fn split_session_games_only(
    corpus_root: &Path,
    session: &SessionInput,
) -> Result<Vec<GameSpec>, OracleError> {
    let dir_name = Path::new(&session.dir)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| OracleError::InvalidData(format!("无效会话目录：{}", session.dir)))?;
    let (_, clock) = SessionClock::from_session_dir(dir_name)
        .ok_or_else(|| OracleError::InvalidData(format!("会话目录名无法解析：{dir_name}")))?;

    let mut power_bytes = Vec::new();
    let mut loading_bytes = Vec::new();
    for file in &session.files {
        match file.role.as_str() {
            "power" => {
                let full = corpus_root.join(format!("{}/{}", session.dir, file.name));
                power_bytes = read_verified_allow_empty(&full, None, false)?;
            }
            "loading_screen" => {
                let full = corpus_root.join(format!("{}/{}", session.dir, file.name));
                loading_bytes = read_verified_allow_empty(&full, None, false)?;
            }
            _ => {}
        }
    }
    let power = lex_power_lines(&power_bytes, &clock, "Power.log")?;
    let loading = lex_loading_lines(&loading_bytes, &clock)?;
    let has_ls = !loading.is_empty();
    let merged: Vec<TimelineLine<'_>> = merge_timeline(power, loading).collect();
    Ok(split_games(&merged, has_ls))
}

/// 从已加载源集合中安全查找 `ManifestGame` 对应的源与 1-based 对局切分，坏数据一律返回 `OracleError`。
fn lookup_game_spec<'a>(
    sources: &'a BTreeMap<String, LoadedSource>,
    mg: &ManifestGame,
) -> Result<(&'a LoadedSource, &'a GameSpec), OracleError> {
    let source = sources.get(&mg.source_path).ok_or_else(|| {
        OracleError::InvalidData(format!("{}: 未加载源日志：{}", mg.slug, mg.source_path))
    })?;
    let idx = mg.game_index.checked_sub(1).ok_or_else(|| {
        OracleError::InvalidData(format!(
            "{}: manifest game_index 必须 >= 1，实际为 0",
            mg.slug
        ))
    })?;
    let spec = source.games.get(idx).ok_or_else(|| {
        OracleError::InvalidData(format!(
            "{}: 源 {} 只切出 {} 局，找不到第 {} 局",
            mg.slug,
            mg.source_path,
            source.games.len(),
            mg.game_index
        ))
    })?;
    Ok((source, spec))
}

/// 并行执行批量 Oracle 对账（多线程 `std::thread::scope`，LPT 按文件大小降序调度）。
pub fn run_reconciliation(config: &RunConfig) -> Result<crate::report::RunReport, OracleError> {
    let total_start = std::time::Instant::now();
    let manifest = crate::manifest::load_manifest(&config.oracle_dir)?;

    let repo_root = crate::manifest::find_repo_root()?;
    let corpus_root = crate::manifest::corpus_root_from_oracle_dir(&config.oracle_dir);
    let inputs = crate::manifest::load_inputs_for(&config.oracle_dir, &repo_root)?;

    // 校验 --slugs 中每个 slug 都存在于 manifest
    if let Some(wanted) = &config.slugs {
        for slug in wanted {
            if !manifest.games.iter().any(|g| &g.slug == slug) {
                return Err(OracleError::InvalidData(format!(
                    "manifest.json 中不存在 slug：{slug}"
                )));
            }
        }
    }

    let selected: Vec<&ManifestGame> = manifest
        .games
        .iter()
        .filter(|g| {
            config
                .source_type_filter
                .as_deref()
                .is_none_or(|t| g.source_type == t)
        })
        .filter(|g| {
            config
                .slugs
                .as_ref()
                .is_none_or(|list| list.iter().any(|s| s == &g.slug))
        })
        .collect();

    if selected.is_empty() {
        return Err(OracleError::InvalidData(
            "筛选后没有待对账的对局".to_owned(),
        ));
    }

    // 提前初始化卡库（避免并发首次初始化等待）
    let db = hs_carddb::db();
    let sources = load_sources_parallel(
        &repo_root,
        &corpus_root,
        &inputs,
        &manifest,
        &selected,
        config.verify_sha256,
    )?;

    let preferred_name = compute_preferred_local_name(&repo_root, &corpus_root, &inputs, &sources)?;

    // 按 JSONL 文件大小降序调度（LPT），消除 88.7 MB 大单局尾延迟。
    let mut order: Vec<(usize, u64)> = selected
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let sz = std::fs::metadata(config.oracle_dir.join(&g.file)).map_or(0, |m| m.len());
            (i, sz)
        })
        .collect();
    order.sort_by_key(|a| std::cmp::Reverse(a.1));

    let threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(order.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let reports: std::sync::Mutex<Vec<Result<crate::report::GameReport, OracleError>>> =
        std::sync::Mutex::new(Vec::with_capacity(order.len()));

    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let pos = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(sel_idx, _)) = order.get(pos) else {
                        break;
                    };
                    let mg = selected[sel_idx];
                    let res = run_single_game(
                        mg,
                        &config.oracle_dir,
                        &sources,
                        preferred_name.as_deref(),
                        config.engine,
                        &config.scope,
                        config.all_diffs,
                        config.verify_sha256,
                        db,
                    );
                    reports.lock().unwrap().push(res);
                }
            });
        }
    });

    let mut game_reports = Vec::with_capacity(selected.len());
    for item in reports.into_inner().unwrap() {
        game_reports.push(item?);
    }

    let elapsed_ms = total_start.elapsed().as_millis() as u64;
    Ok(crate::report::RunReport::build(
        config.engine.as_str(),
        &config.scope,
        game_reports,
        elapsed_ms,
    ))
}

#[allow(clippy::too_many_arguments)]
fn run_single_game(
    mg: &ManifestGame,
    oracle_dir: &Path,
    sources: &BTreeMap<String, LoadedSource>,
    preferred_local_name: Option<&str>,
    engine_kind: EngineKind,
    scope: &DiffScope,
    all_diffs: bool,
    verify_sha256: bool,
    db: &CardDb,
) -> Result<crate::report::GameReport, OracleError> {
    let started = std::time::Instant::now();
    let jsonl_path = oracle_dir.join(&mg.file);
    let bytes = match read_verified(&jsonl_path, Some(&mg.sha256), verify_sha256) {
        Ok(b) => b,
        Err(OracleError::CorpusMissing { path, message }) => {
            return Err(OracleError::CorpusMissing { path, message });
        }
        Err(err) => {
            return Ok(crate::report::GameReport::structural_error(
                mg.slug.clone(),
                format!("读取/校验 Oracle JSONL 失败：{err}"),
                started.elapsed().as_millis() as u64,
            ));
        }
    };
    let mut oracle_game = match crate::record::parse_oracle_jsonl_with_panels(
        &bytes,
        &mg.slug,
        &scope.unexcluded_panels(),
    ) {
        Ok(g) => g,
        Err(err) => {
            return Ok(crate::report::GameReport::structural_error(
                mg.slug.clone(),
                format!("解析 Oracle JSONL 失败：{err}"),
                started.elapsed().as_millis() as u64,
            ));
        }
    };

    let counters_compared = scope
        .compares_counters()
        .then(|| crate::counters::count_compared(&oracle_game));
    let secrets_compared = scope
        .compares_secrets()
        .then(|| crate::secrets::count_compared(&oracle_game));
    let related_kept = scope
        .related_layer
        .as_ref()
        .map(|layer| crate::related::filter_oracle_game(&mut oracle_game, layer));

    let (source, spec) = match lookup_game_spec(sources, mg) {
        Ok(pair) => pair,
        Err(OracleError::InvalidData(reason)) => {
            return Ok(crate::report::GameReport::structural_error(
                mg.slug.clone(),
                reason,
                started.elapsed().as_millis() as u64,
            ));
        }
        Err(e) => return Err(e),
    };
    if spec.segments.len() != mg.segments
        || spec.truncated != mg.truncated
        || spec.game_start_source() != mg.game_start_source
    {
        return Ok(crate::report::GameReport::structural_error(
            mg.slug.clone(),
            format!(
                "对局切分与 manifest 不一致（segments {}/{}, truncated {}/{}, game_start_source {}/{}）",
                spec.segments.len(),
                mg.segments,
                spec.truncated,
                mg.truncated,
                spec.game_start_source(),
                mg.game_start_source
            ),
            started.elapsed().as_millis() as u64,
        ));
    }

    let timeline = source.merged_timeline()?;
    let deck = source.resolve_deck(&timeline, spec, mg.variant.as_deref(), db);
    let mi = crate::structure::match_info(spec, preferred_local_name);

    let deviations = match engine_kind {
        EngineKind::Real => ApprovedDeviation::for_game(&mg.slug),
        EngineKind::Echo | EngineKind::Null => Vec::new(),
    };
    let mut outcome = match engine_kind {
        EngineKind::Echo => drive_and_align(
            &timeline,
            spec,
            &source.power_file_name,
            &mg.slug,
            mg.variant.as_deref(),
            deck.as_ref(),
            mi.as_ref(),
            || crate::project::EchoEngine::new(&oracle_game),
            &oracle_game,
            scope,
            all_diffs,
            &[],
        ),
        EngineKind::Null => {
            let rewinds: Vec<OracleRewind> = oracle_game
                .records
                .iter()
                .filter_map(|r| match r {
                    crate::record::OracleRecord::Rewind(rw) => Some(*rw),
                    _ => None,
                })
                .collect();
            drive_and_align(
                &timeline,
                spec,
                &source.power_file_name,
                &mg.slug,
                mg.variant.as_deref(),
                deck.as_ref(),
                mi.as_ref(),
                || crate::project::NullEngine::new(rewinds.clone()),
                &oracle_game,
                scope,
                all_diffs,
                &[],
            )
        }
        EngineKind::Real => drive_and_align(
            &timeline,
            spec,
            &source.power_file_name,
            &mg.slug,
            mg.variant.as_deref(),
            deck.as_ref(),
            mi.as_ref(),
            || crate::adapter::EngineAdapter::for_scope(scope),
            &oracle_game,
            scope,
            all_diffs,
            &deviations,
        ),
    };

    for d in &mut outcome.diffs {
        d.log_line = source.raw_log_line(&d.source_file, d.line_no);
    }

    let identity = outcome.identity;
    let deck_pass = outcome.deck_pass;
    Ok(crate::report::GameReport::from_align(
        mg.slug.clone(),
        outcome.structural_error,
        outcome.diffs,
        outcome.matched_written,
        outcome.matched_deduped,
        outcome.matched_rewinds,
        started.elapsed().as_millis() as u64,
    )
    .with_deviations(outcome.deviations)
    .with_identity(identity)
    .with_deck_pass(deck_pass)
    .with_counters_compared(counters_compared)
    .with_secrets_compared(secrets_compared)
    .with_related_kept(related_kept))
}

/// 批量无引擎结构自洽检验（支持按 `source_type_filter` 跑 fixture 16 份或全量 78 份）。
pub fn verify_corpus_structure(
    oracle_dir: &Path,
    source_type_filter: Option<&str>,
    verify_sha256: bool,
) -> Result<(usize, usize, usize), OracleError> {
    let manifest = crate::manifest::load_manifest(oracle_dir)?;
    let repo_root = crate::manifest::find_repo_root()?;
    let corpus_root = crate::manifest::corpus_root_from_oracle_dir(oracle_dir);
    let inputs = crate::manifest::load_inputs_for(oracle_dir, &repo_root)?;

    let selected: Vec<&ManifestGame> = manifest
        .games
        .iter()
        .filter(|g| source_type_filter.is_none_or(|t| g.source_type == t))
        .collect();

    let sources = load_sources_parallel(
        &repo_root,
        &corpus_root,
        &inputs,
        &manifest,
        &selected,
        verify_sha256,
    )?;

    // 额外校验：每个源文件切分出的局数与 manifest 中该源的 core（variant == None）局数完全一致。
    for (source_path, src) in &sources {
        let manifest_core_count = selected
            .iter()
            .filter(|g| &g.source_path == source_path && g.variant.is_none())
            .count();
        if src.games.len() != manifest_core_count {
            return Err(OracleError::InvalidData(format!(
                "源 {source_path} 切出 {} 局，但 manifest 有 {} 局（非变体）",
                src.games.len(),
                manifest_core_count
            )));
        }
    }

    let threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(selected.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<Vec<Result<StructureCheckReport, OracleError>>> =
        std::sync::Mutex::new(Vec::with_capacity(selected.len()));

    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&mg) = selected.get(idx) else {
                        break;
                    };
                    let res = (|| -> Result<StructureCheckReport, OracleError> {
                        let bytes = read_verified(
                            &oracle_dir.join(&mg.file),
                            Some(&mg.sha256),
                            verify_sha256,
                        )?;
                        let meta = crate::record::parse_oracle_meta(&bytes, &mg.slug)?;
                        let (src, spec) = lookup_game_spec(&sources, mg)?;
                        let timeline = src.merged_timeline()?;
                        verify_structure_self_consistency(
                            &timeline,
                            spec,
                            &src.power_file_name,
                            mg,
                            &meta,
                        )
                        .map_err(OracleError::InvalidData)
                    })();
                    results.lock().unwrap().push(res);
                }
            });
        }
    });

    let mut total_records = 0usize;
    let mut total_forced = 0usize;
    for item in results.into_inner().unwrap() {
        let rep = item?;
        total_records += rep.matched_oracle_records;
        total_forced += rep.forced_matched;
    }

    Ok((selected.len(), total_records, total_forced))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{ExpectedCounts, SessionFileInput};

    struct TempDirGuard(std::path::PathBuf);

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let base = std::env::var_os("CARGO_TARGET_TMPDIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let dir = base.join(format!("hs-oracle-driver-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("创建临时测试目录");
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn synthetic_power_game(p1: &str, p2: &str, minute: u32) -> String {
        format!(
            concat!(
                "D 10:{m:02}:00.0000000 GameState.DebugPrintPower() - CREATE_GAME\n",
                "D 10:{m:02}:00.0001000 GameState.DebugPrintGame() - GameType=GT_RANKED\n",
                "D 10:{m:02}:00.0002000 GameState.DebugPrintGame() - PlayerID=1, PlayerName={p1}\n",
                "D 10:{m:02}:00.0003000 GameState.DebugPrintGame() - PlayerID=2, PlayerName={p2}\n",
                "D 10:{m:02}:00.0004000 PowerTaskList.DebugPrintPower() - CREATE_GAME\n",
                "D 10:{m:02}:00.0005000 PowerTaskList.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=1 EffectCardId= EffectIndex=0 Target=0 SubOption=-1\n",
                "D 10:{m:02}:00.0006000 PowerTaskList.DebugPrintPower() - BLOCK_END\n",
                "D 10:{m:02}:00.0007000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE\n",
            ),
            m = minute,
            p1 = p1,
            p2 = p2
        )
    }

    #[test]
    fn preferred_local_name_uses_all_sources_regardless_of_subset() {
        let tmp = TempDirGuard::new("preferred-name");
        let repo_root = tmp.0.join("repo");
        let corpus_root = tmp.0.join("corpus");
        let fixture_dir = repo_root.join("fixtures");
        let session_dir = corpus_root.join("raw/Hearthstone_2026_12_01_10_00_00");
        std::fs::create_dir_all(&fixture_dir).unwrap();
        std::fs::create_dir_all(&session_dir).unwrap();

        // fixture 只有 1 局：Alice vs Bob（若只看这个子集，会选出 Alice）
        let f_power = fixture_dir.join("f1.log");
        let f_deck = fixture_dir.join("f1.deck.json");
        std::fs::write(&f_power, synthetic_power_game("Alice#1", "Bob#2", 1)).unwrap();
        std::fs::write(
            &f_deck,
            r#"{"name":"d","player_class":"mage","cards":[{"id":"CS2_231","count":1}]}"#,
        )
        .unwrap();

        // GM7 会话有 2 局：Carol 出现 2 次（全集应选出 Carol#9）
        let s_power = session_dir.join("Power.log");
        let mut session_log = synthetic_power_game("Carol#9", "OppA#3", 2);
        session_log.push_str(&synthetic_power_game("Carol#9", "OppB#4", 5));
        std::fs::write(&s_power, session_log).unwrap();

        let inputs = OracleInputs {
            schema_version: "1.0".to_owned(),
            fixtures: vec![FixtureInput {
                name: "f1".to_owned(),
                power: "fixtures/f1.log".to_owned(),
                date: "2026-12-01".to_owned(),
                deck: "fixtures/f1.deck.json".to_owned(),
            }],
            gm7_sessions: vec![SessionInput {
                dir: "raw/Hearthstone_2026_12_01_10_00_00".to_owned(),
                files: vec![SessionFileInput {
                    name: "Power.log".to_owned(),
                    role: "power".to_owned(),
                }],
            }],
            nodeck_variants: Vec::new(),
            expected: ExpectedCounts {
                fixture_games: 1,
                gm7_games: 2,
                gm7_reconnect_segments: 0,
                nodeck_variants: 0,
            },
        };

        // 仅加载 fixture 子集（模拟快档或 --slugs 单个 fixture）
        let mut subset_loaded = BTreeMap::new();
        let loaded_f =
            LoadedSource::load_fixture(&repo_root, &inputs.fixtures[0], None, false).unwrap();
        // 确认单看子集名字确实不同
        assert_eq!(
            crate::structure::most_frequent_name(loaded_f.games.iter()).as_deref(),
            Some("Alice#1")
        );
        subset_loaded.insert(inputs.fixtures[0].power.clone(), loaded_f);

        let name_from_subset =
            compute_preferred_local_name(&repo_root, &corpus_root, &inputs, &subset_loaded)
                .unwrap();

        // 全集全部已加载
        let mut full_loaded = subset_loaded;
        let loaded_s =
            LoadedSource::load_gm7_session(&corpus_root, &inputs.gm7_sessions[0], None, false)
                .unwrap();
        full_loaded.insert(inputs.gm7_sessions[0].dir.clone(), loaded_s);
        let name_from_full =
            compute_preferred_local_name(&repo_root, &corpus_root, &inputs, &full_loaded).unwrap();

        assert_eq!(name_from_subset.as_deref(), Some("Carol#9"));
        assert_eq!(name_from_subset, name_from_full);
    }

    #[test]
    fn real_engine_reports_corpus_missing_when_oracle_dir_absent() {
        let cfg = RunConfig {
            oracle_dir: std::path::PathBuf::from("/nonexistent/hstracker-oracle-dir"),
            engine: EngineKind::Real,
            scope: DiffScope::full_phase2(),
            slugs: None,
            source_type_filter: None,
            all_diffs: false,
            verify_sha256: true,
        };
        // T2-05 起真引擎已接入：语料缺失时与替身一样报 CorpusMissing（CLI 退出 2）。
        assert!(
            matches!(
                run_reconciliation(&cfg),
                Err(OracleError::CorpusMissing { .. })
            ),
            "真引擎在语料缺失时必须报 CorpusMissing"
        );
    }

    #[test]
    fn lookup_game_spec_rejects_bad_manifest_indices_without_panic() {
        let mut sources = BTreeMap::new();
        sources.insert(
            "fixtures/a.log".to_owned(),
            LoadedSource {
                power_file_name: "a.log".to_owned(),
                power_bytes: Vec::new(),
                loading_bytes: Vec::new(),
                decks_bytes: Vec::new(),
                power_line_starts: OnceLock::new(),
                loading_line_starts: OnceLock::new(),
                clock: SessionClock::without_start(),
                has_loading_screen: false,
                games: vec![GameSpec {
                    index: 1,
                    segments: Vec::new(),
                    entry_index: 0,
                    end_index: 0,
                    complete_index: None,
                    truncated: false,
                    real_loading_screen: false,
                    game_type_name: None,
                    players: Vec::new(),
                }],
                fixture_deck: None,
            },
        );

        let make_mg = |source_path: &str, game_index: usize| ManifestGame {
            slug: "bad".to_owned(),
            file: "games/bad.jsonl".to_owned(),
            sha256: String::new(),
            source_type: "fixture".to_owned(),
            source_path: source_path.to_owned(),
            game_index,
            game_type: "GT_RANKED".to_owned(),
            format_type: "FT_WILD".to_owned(),
            build_number: 258741,
            game_start_source: "synthetic".to_owned(),
            deck_bound: false,
            deck_mismatch_reason: None,
            truncated: false,
            variant: None,
            tags: Vec::new(),
            segments: 1,
            rewind_count: 0,
            snapshot_count: 0,
            deduped_snapshots: 0,
            queued_action_warnings: 0,
            warnings: Vec::new(),
        };

        assert!(matches!(
            lookup_game_spec(&sources, &make_mg("fixtures/a.log", 0)),
            Err(OracleError::InvalidData(_))
        ));
        assert!(matches!(
            lookup_game_spec(&sources, &make_mg("fixtures/a.log", 2)),
            Err(OracleError::InvalidData(_))
        ));
        assert!(matches!(
            lookup_game_spec(&sources, &make_mg("fixtures/missing.log", 1)),
            Err(OracleError::InvalidData(_))
        ));
        assert!(lookup_game_spec(&sources, &make_mg("fixtures/a.log", 1)).is_ok());
    }

    #[test]
    fn raw_log_line_index_matches_split_across_edge_cases() {
        let power = b"line1\r\nline2\nline3\n".to_vec();
        let loading = b"ls1\r\nls2".to_vec();
        let src = LoadedSource {
            power_file_name: "Power.log".to_owned(),
            power_bytes: power,
            loading_bytes: loading,
            decks_bytes: Vec::new(),
            power_line_starts: OnceLock::new(),
            loading_line_starts: OnceLock::new(),
            clock: SessionClock::without_start(),
            has_loading_screen: true,
            games: Vec::new(),
            fixture_deck: None,
        };
        assert_eq!(src.raw_log_line("Power.log", 0), None);
        assert_eq!(src.raw_log_line("Power.log", 1).as_deref(), Some("line1"));
        assert_eq!(src.raw_log_line("Power.log", 2).as_deref(), Some("line2"));
        assert_eq!(src.raw_log_line("Power.log", 3).as_deref(), Some("line3"));
        assert_eq!(src.raw_log_line("Power.log", 4).as_deref(), Some(""));
        assert_eq!(src.raw_log_line("Power.log", 5), None);
        assert_eq!(
            src.raw_log_line("LoadingScreen.log", 1).as_deref(),
            Some("ls1")
        );
        assert_eq!(
            src.raw_log_line("LoadingScreen.log", 2).as_deref(),
            Some("ls2")
        );
        assert_eq!(src.raw_log_line("LoadingScreen.log", 3), None);
    }

    #[test]
    fn two_pass_replay_discards_first_pass_diffs_when_deck_mismatches() {
        use std::borrow::Cow;
        use std::sync::{Arc, Mutex};

        use crate::project::{OracleView, PushOutcome};
        use crate::record::{
            OracleDeckCard, OracleGameEndSummary, OracleHeader, OracleRecord, OracleSampleMeta,
            OracleState,
        };
        use hs_model::PlayerId;

        struct MismatchTestEngine {
            log: Arc<Mutex<Vec<bool>>>,
            bound: bool,
            block_depth: usize,
            expected_state: OracleState,
            expected_summary: OracleGameEndSummary,
            expected_header: OracleHeader,
        }

        impl OracleView for MismatchTestEngine {
            fn project_header(&self, slug: &str, variant: Option<&str>) -> Cow<'_, OracleHeader> {
                let mut h = self.expected_header.clone();
                h.slug = slug.to_owned();
                h.variant = variant.map(str::to_owned);
                // 第一遍带卡组时故意把 deck_bound 设为 true（与 Oracle 的 false 冲突）
                h.deck_bound = self.bound;
                Cow::Owned(h)
            }

            fn project_state(&self, segment: u32) -> Cow<'_, OracleState> {
                let mut s = self.expected_state.clone();
                s.segment = segment;
                // 第一遍带卡组时故意产出错误的 turn，制造差异
                if self.bound {
                    s.turn = 999;
                }
                Cow::Owned(s)
            }

            fn project_game_end_summary(
                &self,
                segment: u32,
                line_no: u32,
            ) -> Cow<'_, OracleGameEndSummary> {
                let mut s = self.expected_summary.clone();
                s.segment = segment;
                s.line_no = line_no;
                Cow::Owned(s)
            }

            fn hand_inferred_player_id(&self) -> Option<PlayerId> {
                Some(PlayerId(1))
            }

            fn deck_mismatch(&self) -> Option<String> {
                if self.bound {
                    Some("not in the bound deck: SC_000".to_owned())
                } else {
                    None
                }
            }
        }

        impl ReplayEngine for MismatchTestEngine {
            fn reset(&mut self) {}
            fn bind_deck(&mut self, deck: Option<&BoundDeck>) {
                self.bound = deck.is_some();
                self.log.lock().unwrap().push(self.bound);
            }
            fn on_synthetic_game_start(
                &mut self,
                _baseline: BaselineMode,
                _time: hs_model::LogTime,
            ) {
            }
            fn on_synthetic_reconnect(&mut self, _time: hs_model::LogTime) {}
            fn apply_match_info(&mut self, _info: &MatchInfo) {}
            fn in_block(&self) -> bool {
                self.block_depth > 0
            }
            fn push(&mut self, line: &TimelineLine<'_>) -> PushOutcome {
                let before = self.block_depth > 0;
                if is_power_task_list(line) {
                    if is_block_start(line) {
                        self.block_depth += 1;
                    } else if is_ptl_create_game(line) {
                        self.block_depth = 0;
                    } else if is_block_end(line) {
                        self.block_depth = self.block_depth.saturating_sub(1);
                    }
                }
                PushOutcome {
                    in_block_before: before,
                    in_block_after: self.block_depth > 0,
                    rewind: None,
                    game_complete: is_complete(line),
                }
            }
            fn drain_deferred(&mut self) {}
            fn view(&self) -> &dyn OracleView {
                self
            }
        }

        impl crate::project::AsEngineRef for MismatchTestEngine {
            fn engine_ref(&mut self) -> crate::project::EngineRef<'_> {
                crate::project::EngineRef::Real(self)
            }
        }

        let log_text = synthetic_power_game("Local#1", "Opp#2", 1);
        let clock = SessionClock::without_start();
        let power = lex_power_lines(log_text.as_bytes(), &clock, "Power.log").unwrap();
        let timeline: Vec<TimelineLine<'_>> = power.into_iter().map(TimelineLine::Power).collect();
        let games = split_games(&timeline, false);
        assert_eq!(games.len(), 1);
        let spec = &games[0];

        let expected_header = OracleHeader {
            schema_version: "1.0".to_owned(),
            slug: "mismatch_case".to_owned(),
            deck_bound: false,
            player_deck: None,
            ..Default::default()
        };
        let expected_state = OracleState {
            segment: 0,
            turn: 1,
            step: "MAIN_ACTION".to_owned(),
            ..Default::default()
        };
        let expected_summary = OracleGameEndSummary {
            line_no: 8,
            segment: 0,
            result: "WIN".to_owned(),
            was_conceded: false,
            turns: 1,
        };
        let oracle = OracleGame {
            header: expected_header.clone(),
            records: vec![
                OracleRecord::State {
                    meta: OracleSampleMeta {
                        kind: SampleKind::Setup,
                        line_no: 6,
                        source_file: "Power.log".to_owned(),
                        segment: 0,
                    },
                    state: Box::new(expected_state.clone()),
                },
                OracleRecord::State {
                    meta: OracleSampleMeta {
                        kind: SampleKind::BlockEnd,
                        line_no: 7,
                        source_file: "Power.log".to_owned(),
                        segment: 0,
                    },
                    state: Box::new(expected_state.clone()),
                },
                OracleRecord::State {
                    meta: OracleSampleMeta {
                        kind: SampleKind::GameEndState,
                        line_no: 8,
                        source_file: "Power.log".to_owned(),
                        segment: 0,
                    },
                    state: Box::new(expected_state.clone()),
                },
                OracleRecord::GameEndSummary(expected_summary.clone()),
            ],
        };

        let candidate_deck = BoundDeck {
            name: "test".to_owned(),
            player_class: "mage".to_owned(),
            hero_id: "HERO_08".to_owned(),
            cards: vec![OracleDeckCard {
                card_id: "CS2_231".to_owned(),
                count: 1,
            }],
            sideboards: Vec::new(),
        };

        let bind_log = Arc::new(Mutex::new(Vec::new()));
        let make_calls = Arc::new(Mutex::new(0usize));
        let outcome = drive_and_align(
            &timeline,
            spec,
            "Power.log",
            "mismatch_case",
            None,
            Some(&candidate_deck),
            None,
            || {
                *make_calls.lock().unwrap() += 1;
                MismatchTestEngine {
                    log: Arc::clone(&bind_log),
                    bound: false,
                    block_depth: 0,
                    expected_state: expected_state.clone(),
                    expected_summary: expected_summary.clone(),
                    expected_header: expected_header.clone(),
                }
            },
            &oracle,
            &DiffScope::full_phase2(),
            true,
            &[],
        );

        assert_eq!(
            *make_calls.lock().unwrap(),
            2,
            "不符时必须构造干净引擎跑两遍"
        );
        assert_eq!(
            *bind_log.lock().unwrap(),
            vec![true, false],
            "第一遍带卡组、第二遍不绑卡组"
        );
        assert!(
            outcome.is_ok(),
            "第一遍的暂存差异必须全部作废，第二遍应 0 Diff：{outcome:?}"
        );
    }

    #[test]
    fn single_game_split_mismatch_is_reported_as_structural_error_not_abort() {
        let tmp = TempDirGuard::new("split-mismatch");
        let oracle_dir = tmp.0.join("oracle");
        std::fs::create_dir_all(oracle_dir.join("games")).unwrap();
        let jsonl = concat!(
            r#"{"kind":"header","schema_version":"1.0","slug":"g1","build_number":1,"game_type":"GT_RANKED","format_type":"FT_WILD","player_id":1,"opponent_id":2,"deck_bound":false,"variant":null,"player_deck":null}"#,
            "\n"
        );
        std::fs::write(oracle_dir.join("games/g1.jsonl"), jsonl).unwrap();

        let power = synthetic_power_game("A#1", "B#2", 1).into_bytes();
        let clock = SessionClock::without_start();
        let lines = lex_power_lines(&power, &clock, "a.log").unwrap();
        let tl: Vec<TimelineLine<'_>> = lines.into_iter().map(TimelineLine::Power).collect();
        let games = split_games(&tl, false);

        let mut sources = BTreeMap::new();
        sources.insert(
            "fixtures/a.log".to_owned(),
            LoadedSource {
                power_file_name: "a.log".to_owned(),
                power_bytes: power,
                loading_bytes: Vec::new(),
                decks_bytes: Vec::new(),
                power_line_starts: OnceLock::new(),
                loading_line_starts: OnceLock::new(),
                clock,
                has_loading_screen: false,
                games,
                fixture_deck: None,
            },
        );

        // 故意把 manifest 的 segments 写成 99，与实际切分出的 1 段不符
        let mg = ManifestGame {
            slug: "g1".to_owned(),
            file: "games/g1.jsonl".to_owned(),
            sha256: String::new(),
            source_type: "fixture".to_owned(),
            source_path: "fixtures/a.log".to_owned(),
            game_index: 1,
            game_type: "GT_RANKED".to_owned(),
            format_type: "FT_WILD".to_owned(),
            build_number: 1,
            game_start_source: "synthetic".to_owned(),
            deck_bound: false,
            deck_mismatch_reason: None,
            truncated: false,
            variant: None,
            tags: Vec::new(),
            segments: 99,
            rewind_count: 0,
            snapshot_count: 0,
            deduped_snapshots: 0,
            queued_action_warnings: 0,
            warnings: Vec::new(),
        };

        let db = hs_carddb::db();
        let rep = run_single_game(
            &mg,
            &oracle_dir,
            &sources,
            None,
            EngineKind::Echo,
            &DiffScope::full_phase2(),
            false,
            false,
            db,
        )
        .expect("单局切分失配不应中止整次运行");

        assert!(!rep.passed);
        assert!(
            rep.structural_error
                .as_deref()
                .is_some_and(|e| e.contains("segments")),
            "期望记录为单局结构失配：{rep:?}"
        );
        let summary =
            crate::report::RunReport::build("echo", &DiffScope::full_phase2(), vec![rep], 1);
        assert_eq!(summary.structural_error_games, 1);
        assert!(!summary.all_passed());
    }

    #[test]
    fn bad_jsonl_and_sha_mismatch_do_not_abort_other_games() {
        let tmp = TempDirGuard::new("bad-jsonl");
        let oracle_dir = tmp.0.join("oracle");
        std::fs::create_dir_all(oracle_dir.join("games")).unwrap();

        let good_jsonl = concat!(
            r#"{"kind":"header","schema_version":"1.0","slug":"good","build_number":1,"game_type":"GT_RANKED","format_type":"FT_WILD","player_id":1,"opponent_id":2,"deck_bound":false,"variant":null,"player_deck":null}"#,
            "\n",
            r#"{"kind":"setup","line_no":6,"source_file":"a.log","segment":0,"turn":1,"step":"MAIN_ACTION","entities":[],"opponent_hand":[],"player_tracker":{"mode":"flat","groups":null,"cards":[],"top":[],"bottom":[],"sideboards":[],"godfrey_cards":[],"counts":{"deck":0,"hand":0,"has_coin":false,"game_started":false}},"opponent_tracker":{"cards":[],"groups":null,"package_cards":[],"package_label":"","godfrey_cards":[],"counts":{"deck":0,"hand":0,"has_coin":false,"game_started":false}}}"#,
            "\n",
            r#"{"kind":"block_end","line_no":7,"source_file":"a.log","segment":0,"turn":1,"step":"MAIN_ACTION","entities":[],"opponent_hand":[],"player_tracker":{"mode":"flat","groups":null,"cards":[],"top":[],"bottom":[],"sideboards":[],"godfrey_cards":[],"counts":{"deck":0,"hand":0,"has_coin":false,"game_started":false}},"opponent_tracker":{"cards":[],"groups":null,"package_cards":[],"package_label":"","godfrey_cards":[],"counts":{"deck":0,"hand":0,"has_coin":false,"game_started":false}}}"#,
            "\n",
            r#"{"kind":"game_end_state","line_no":8,"source_file":"a.log","segment":0,"turn":1,"step":"MAIN_ACTION","entities":[],"opponent_hand":[],"player_tracker":{"mode":"flat","groups":null,"cards":[],"top":[],"bottom":[],"sideboards":[],"godfrey_cards":[],"counts":{"deck":0,"hand":0,"has_coin":false,"game_started":false}},"opponent_tracker":{"cards":[],"groups":null,"package_cards":[],"package_label":"","godfrey_cards":[],"counts":{"deck":0,"hand":0,"has_coin":false,"game_started":false}}}"#,
            "\n",
            r#"{"kind":"game_end_summary","line_no":8,"segment":0,"result":"WIN","was_conceded":false,"turns":1}"#,
            "\n",
        );
        let bad_json = b"{broken json line\n";
        let good_sha = crate::sha256::hex_digest(good_jsonl.as_bytes());
        let bad_json_sha = crate::sha256::hex_digest(bad_json);

        std::fs::write(oracle_dir.join("games/good.jsonl"), good_jsonl).unwrap();
        std::fs::write(oracle_dir.join("games/bad_sha.jsonl"), good_jsonl).unwrap();
        std::fs::write(oracle_dir.join("games/bad_json.jsonl"), bad_json).unwrap();

        let power = synthetic_power_game("A#1", "B#2", 1).into_bytes();
        let clock = SessionClock::without_start();
        let lines = lex_power_lines(&power, &clock, "a.log").unwrap();
        let tl: Vec<TimelineLine<'_>> = lines.into_iter().map(TimelineLine::Power).collect();
        let games = split_games(&tl, false);

        let mut sources = BTreeMap::new();
        sources.insert(
            "fixtures/a.log".to_owned(),
            LoadedSource {
                power_file_name: "a.log".to_owned(),
                power_bytes: power,
                loading_bytes: Vec::new(),
                decks_bytes: Vec::new(),
                power_line_starts: OnceLock::new(),
                loading_line_starts: OnceLock::new(),
                clock,
                has_loading_screen: false,
                games,
                fixture_deck: None,
            },
        );

        let make_mg = |slug: &str, file: &str, sha: String| ManifestGame {
            slug: slug.to_owned(),
            file: file.to_owned(),
            sha256: sha,
            source_type: "fixture".to_owned(),
            source_path: "fixtures/a.log".to_owned(),
            game_index: 1,
            game_type: "GT_RANKED".to_owned(),
            format_type: "FT_WILD".to_owned(),
            build_number: 1,
            game_start_source: "synthetic".to_owned(),
            deck_bound: false,
            deck_mismatch_reason: None,
            truncated: false,
            variant: None,
            tags: Vec::new(),
            segments: 1,
            rewind_count: 0,
            snapshot_count: 3,
            deduped_snapshots: 0,
            queued_action_warnings: 0,
            warnings: Vec::new(),
        };

        let db = hs_carddb::db();
        let scope = DiffScope::full_phase2();
        let r_good = run_single_game(
            &make_mg("good", "games/good.jsonl", good_sha),
            &oracle_dir,
            &sources,
            None,
            EngineKind::Echo,
            &scope,
            false,
            true,
            db,
        )
        .unwrap();
        let r_bad_sha = run_single_game(
            &make_mg("bad_sha", "games/bad_sha.jsonl", "deadbeef".to_owned()),
            &oracle_dir,
            &sources,
            None,
            EngineKind::Echo,
            &scope,
            false,
            true,
            db,
        )
        .unwrap();
        let r_bad_json = run_single_game(
            &make_mg("bad_json", "games/bad_json.jsonl", bad_json_sha),
            &oracle_dir,
            &sources,
            None,
            EngineKind::Echo,
            &scope,
            false,
            true,
            db,
        )
        .unwrap();

        assert!(r_good.passed, "正常局应继续通过：{r_good:?}");
        assert!(
            r_bad_sha
                .structural_error
                .as_deref()
                .is_some_and(|e| e.contains("SHA-256")),
            "SHA 不符应记为单局失配：{r_bad_sha:?}"
        );
        assert!(
            r_bad_json
                .structural_error
                .as_deref()
                .is_some_and(|e| e.contains("解析 Oracle JSONL 失败")),
            "坏 JSONL 应记为单局失配：{r_bad_json:?}"
        );

        let summary =
            crate::report::RunReport::build("echo", &scope, vec![r_good, r_bad_sha, r_bad_json], 5);
        assert_eq!(summary.total_games, 3);
        assert_eq!(summary.passed_games, 1);
        assert_eq!(summary.structural_error_games, 2);
        assert!(!summary.all_passed());

        let summary_path = tmp.0.join("last.json");
        summary.write_json_summary(&summary_path).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&summary_path).unwrap()).unwrap();
        assert_eq!(written["passed_games"], 1);
        assert_eq!(written["structural_error_games"], 2);
    }
}
