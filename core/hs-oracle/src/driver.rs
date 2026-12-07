//! `runPass` 重放驱动移植（`GoldenOracleExportTests.swift:499-631`）与无引擎结构自洽校验。

use std::collections::BTreeMap;
use std::path::Path;

use hs_carddb::CardDb;
use hs_log::{
    FoundDeck, Line, LoadingScreenEvent, PowerEvent, SessionClock, TimelineLine, finding_blocks,
    lex_decks, lex_loading_screen, lex_power, merge_timeline,
};
use hs_model::SourceFile;

use crate::OracleError;
use crate::align::{AlignOutcome, Aligner};
use crate::manifest::{
    FixtureInput, ManifestGame, OracleInputs, SessionInput, load_fixture_deck_file, read_verified,
    read_verified_allow_empty,
};
use crate::project::{BaselineMode, DiffScope, ReplayEngine};
use crate::record::{OracleGame, OracleMetaRecord, OracleRewind, SampleKind};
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

    /// 解析指定对局要绑定的套牌（照抄 `GoldenOracleExporter.export` + `gm7Deck`）。
    pub fn resolve_deck(
        &self,
        timeline: &[TimelineLine<'_>],
        spec: &GameSpec,
        variant: Option<&str>,
        deck_bound_hint: bool,
        db: &CardDb,
    ) -> Option<BoundDeck> {
        if variant == Some("nodeck") || !deck_bound_hint {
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
    pub fn raw_log_line(&self, source_file: &str, line_no: u32) -> Option<String> {
        if line_no == 0 {
            return None;
        }
        let bytes = if source_file == "LoadingScreen.log" {
            &self.loading_bytes
        } else {
            &self.power_bytes
        };
        let raw = bytes.split(|&b| b == b'\n').nth((line_no - 1) as usize)?;
        let trimmed = raw.strip_suffix(b"\r").unwrap_or(raw);
        Some(String::from_utf8_lossy(trimmed).into_owned())
    }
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
struct DriverCheckpoint {
    play_line_no: u32,
    setup_pending: bool,
    out_of_block: usize,
}

/// 驱动单局重放并对账（单遍执行，不偷看 Oracle `rewind` 标记；严格照抄 `runPass` `:499-631`）。
#[allow(clippy::too_many_arguments)]
pub fn drive_and_align(
    timeline: &[TimelineLine<'_>],
    spec: &GameSpec,
    power_file_name: &str,
    slug: &str,
    variant: Option<&str>,
    deck: Option<&BoundDeck>,
    match_info: Option<&MatchInfo>,
    engine: &mut dyn ReplayEngine,
    oracle: &OracleGame,
    scope: &DiffScope,
    all_diffs: bool,
) -> AlignOutcome {
    let mut aligner = Aligner::new(oracle, scope, all_diffs);
    let baseline = if spec.is_practice() {
        BaselineMode::Adventure
    } else {
        BaselineMode::Tournament
    };

    let mut segment: u32 = 0;
    let mut setup_pending = true;
    let mut out_of_block: usize = 0;
    let mut driver_checkpoints: Vec<DriverCheckpoint> = Vec::new();
    let mut completed = false;

    for (offset, l) in timeline[spec.entry_index..spec.end_index]
        .iter()
        .enumerate()
    {
        let i = spec.entry_index + offset;
        let line_no = l.at().line_no;
        let sfile = source_file_name(l, power_file_name);

        // 1. 重连分段切换（boundaryIndex 之前采 segment_end）
        if (segment as usize) + 1 < spec.segments.len()
            && spec.segments[segment as usize + 1].boundary_index == i
        {
            engine.on_sample_point(segment, line_no, SampleKind::SegmentEnd);
            engine.drain_deferred();
            let state = engine.view().project_state(segment);
            aligner.on_state_sample(segment, line_no, sfile, SampleKind::SegmentEnd, &state);
            segment += 1;
            setup_pending = true;
            out_of_block = 0;
        }

        // 2. 合成开局/重连：先在 createIndex 处 reset + bind_deck（不可与下方 setup 合并）
        if !spec.real_loading_screen && i == spec.segments[segment as usize].create_index {
            engine.reset();
            if segment == 0 {
                engine.bind_deck(deck);
            }
        }

        // 3. PowerTaskList 行 vs 其他行
        if is_power_task_list(l) {
            // 在 `PLAY` 块开始行进入采样判定之前保存驱动与对齐器检查点：
            // 若该 PLAY 块被回溯，落在本行上的暂存 out_of_block 也需一并丢弃。
            if is_play_block_start(l) {
                driver_checkpoints.push(DriverCheckpoint {
                    play_line_no: line_no,
                    setup_pending,
                    out_of_block,
                });
                if driver_checkpoints.len() > 32 {
                    driver_checkpoints.remove(0);
                }
                aligner.on_play_block_start(line_no);
            }

            let before_outside = !engine.in_block();
            let is_bs = is_block_start(l);
            if is_bs && before_outside {
                if setup_pending {
                    if !spec.real_loading_screen {
                        if segment == 0 {
                            engine.on_synthetic_game_start(baseline, l.time());
                        } else {
                            engine.on_synthetic_reconnect(l.time());
                        }
                        if let Some(info) = match_info {
                            engine.apply_match_info(info);
                        }
                    }
                    engine.on_sample_point(segment, line_no, SampleKind::Setup);
                    engine.drain_deferred();
                    let state = engine.view().project_state(segment);
                    aligner.on_state_sample(segment, line_no, sfile, SampleKind::Setup, &state);
                    setup_pending = false;
                    out_of_block = 0;
                } else if out_of_block > 0 {
                    engine.on_sample_point(segment, line_no, SampleKind::OutOfBlock);
                    engine.drain_deferred();
                    let state = engine.view().project_state(segment);
                    aligner.on_state_sample(
                        segment,
                        line_no,
                        sfile,
                        SampleKind::OutOfBlock,
                        &state,
                    );
                    out_of_block = 0;
                }
            }

            let complete_line = is_complete(l);
            if complete_line {
                engine.on_sample_point(segment, line_no, SampleKind::GameEndState);
                engine.drain_deferred();
                let state = engine.view().project_state(segment);
                aligner.on_state_sample(segment, line_no, sfile, SampleKind::GameEndState, &state);
            }

            let outcome = engine.push(l);
            if let Some(rw) = outcome.rewind {
                if let Some(pos) = driver_checkpoints
                    .iter()
                    .rposition(|cp| cp.play_line_no == rw.play_line_no)
                {
                    let cp = driver_checkpoints[pos];
                    setup_pending = cp.setup_pending;
                    out_of_block = cp.out_of_block;
                    driver_checkpoints.truncate(pos);
                }
                aligner.on_rewind(rw, sfile);
                continue;
            }

            let after_outside = !outcome.in_block_after;
            if !before_outside && after_outside {
                engine.on_sample_point(segment, line_no, SampleKind::BlockEnd);
                engine.drain_deferred();
                let state = engine.view().project_state(segment);
                aligner.on_state_sample(segment, line_no, sfile, SampleKind::BlockEnd, &state);
                out_of_block = 0;
            } else if before_outside && after_outside && !is_bs {
                out_of_block += 1;
            }

            if complete_line {
                engine.drain_deferred();
                let summary = engine.view().project_game_end_summary(segment, line_no);
                aligner.on_game_end_summary(segment, line_no, sfile, &summary);
                completed = true;
                break;
            }
        } else {
            let outcome = engine.push(l);
            if let Some(rw) = outcome.rewind {
                if let Some(pos) = driver_checkpoints
                    .iter()
                    .rposition(|cp| cp.play_line_no == rw.play_line_no)
                {
                    let cp = driver_checkpoints[pos];
                    setup_pending = cp.setup_pending;
                    out_of_block = cp.out_of_block;
                    driver_checkpoints.truncate(pos);
                }
                aligner.on_rewind(rw, sfile);
                continue;
            }
            if let TimelineLine::LoadingScreen(ls) = l {
                let c = ls.content;
                let triggers_match_info = (c.starts_with("LoadingScreen.OnSceneLoaded")
                    && c.contains("currMode=GAMEPLAY")
                    && !c.contains("prevMode=GAMEPLAY"))
                    || (c.starts_with("MulliganManager.HandleGameStart")
                        && c.contains("IsPastBeginPhase()=True"));
                if triggers_match_info && let Some(info) = match_info {
                    engine.apply_match_info(info);
                }
            }
        }

        if spec.real_loading_screen && i == spec.entry_index {
            engine.bind_deck(deck);
        }
    }

    if !completed {
        let last_idx = spec.entry_index.max(spec.end_index.saturating_sub(1));
        if let Some(last) = timeline.get(last_idx) {
            let line_no = last.at().line_no;
            let sfile = source_file_name(last, power_file_name);
            engine.on_sample_point(segment, line_no, SampleKind::Eof);
            engine.drain_deferred();
            let state = engine.view().project_state(segment);
            aligner.on_state_sample(segment, line_no, sfile, SampleKind::Eof, &state);
        }
    }

    // header 在整局跑完后才完整（build_number / game_type / format_type / player_id / opponent_id）。
    let header = engine.view().project_header(slug, variant);
    aligner.check_header(&header, power_file_name);

    aligner.finish()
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
    /// 默认真引擎 `hs-engine`（T2-04 阶段未实现，报错退出 1）。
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

/// 并行执行批量 Oracle 对账（多线程 `std::thread::scope`，LPT 按文件大小降序调度）。
pub fn run_reconciliation(config: &RunConfig) -> Result<crate::report::RunReport, OracleError> {
    let total_start = std::time::Instant::now();
    let manifest = crate::manifest::load_manifest(&config.oracle_dir)?;
    if config.engine == EngineKind::Real {
        return Err(OracleError::EngineNotImplemented);
    }

    let repo_root = crate::manifest::find_repo_root()?;
    let corpus_root = crate::manifest::corpus_root_from_oracle_dir(&config.oracle_dir);
    let inputs = crate::manifest::load_oracle_inputs(&repo_root)?;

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

    let preferred_name =
        crate::structure::most_frequent_name(sources.values().flat_map(|src| src.games.iter()));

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
    let bytes = read_verified(&jsonl_path, Some(&mg.sha256), verify_sha256)?;
    let oracle_game = crate::record::parse_oracle_jsonl(&bytes, &mg.slug)?;

    let source = sources
        .get(&mg.source_path)
        .ok_or_else(|| OracleError::InvalidData(format!("未加载源日志：{}", mg.source_path)))?;
    let spec = source
        .games
        .get(mg.game_index.saturating_sub(1))
        .ok_or_else(|| {
            OracleError::InvalidData(format!(
                "{}: 源 {} 只切出 {} 局，找不到第 {} 局",
                mg.slug,
                mg.source_path,
                source.games.len(),
                mg.game_index
            ))
        })?;
    if spec.segments.len() != mg.segments
        || spec.truncated != mg.truncated
        || spec.game_start_source() != mg.game_start_source
    {
        return Err(OracleError::InvalidData(format!(
            "{}: 对局切分与 manifest 不一致（segments {}/{}, truncated {}/{}, game_start_source {}/{}）",
            mg.slug,
            spec.segments.len(),
            mg.segments,
            spec.truncated,
            mg.truncated,
            spec.game_start_source(),
            mg.game_start_source
        )));
    }

    let timeline = source.merged_timeline()?;
    let deck = source.resolve_deck(&timeline, spec, mg.variant.as_deref(), mg.deck_bound, db);
    let mi = crate::structure::match_info(spec, preferred_local_name);

    let mut outcome = match engine_kind {
        EngineKind::Echo => {
            let mut eng = crate::project::EchoEngine::new(&oracle_game);
            drive_and_align(
                &timeline,
                spec,
                &source.power_file_name,
                &mg.slug,
                mg.variant.as_deref(),
                deck.as_ref(),
                mi.as_ref(),
                &mut eng,
                &oracle_game,
                scope,
                all_diffs,
            )
        }
        EngineKind::Null => {
            let rewinds: Vec<OracleRewind> = oracle_game
                .records
                .iter()
                .filter_map(|r| match r {
                    crate::record::OracleRecord::Rewind(rw) => Some(*rw),
                    _ => None,
                })
                .collect();
            let mut eng = crate::project::NullEngine::new(rewinds);
            drive_and_align(
                &timeline,
                spec,
                &source.power_file_name,
                &mg.slug,
                mg.variant.as_deref(),
                deck.as_ref(),
                mi.as_ref(),
                &mut eng,
                &oracle_game,
                scope,
                all_diffs,
            )
        }
        EngineKind::Real => return Err(OracleError::EngineNotImplemented),
    };

    for d in &mut outcome.diffs {
        d.log_line = source.raw_log_line(&d.source_file, d.line_no);
    }

    Ok(crate::report::GameReport::from_align(
        mg.slug.clone(),
        outcome.structural_error,
        outcome.diffs,
        outcome.matched_written,
        outcome.matched_deduped,
        outcome.matched_rewinds,
        started.elapsed().as_millis() as u64,
    ))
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
    let inputs = crate::manifest::load_oracle_inputs(&repo_root)?;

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
                        let src = &sources[&mg.source_path];
                        let spec = &src.games[mg.game_index - 1];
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
