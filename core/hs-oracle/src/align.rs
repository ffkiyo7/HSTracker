//! 去重对齐器与 Rewind 暂存回滚（`T2-04.md` §3.4 / §3.5）。
//!
//! 规则：
//! - 维护期望记录指针 `cursor` 与最近一条已写盘状态记录 `last_state_idx`；
//! - 强制点（`setup` / `segment_end` / `game_end_state` / `eof` / `game_end_summary`）必须与
//!   `oracle[cursor]` 精确匹配 `(segment, line_no, kind)`，否则报「采样点失配」；
//! - 非强制点（`out_of_block` / `block_end`）若匹配 `oracle[cursor]` 则推进指针，否则在未跳过
//!   未消费 Oracle 记录的前提下与 `last_state_idx` 比对（期望值不变）；
//! - Rewind：单遍执行不偷看 Oracle `rewind` 标记；在每条 `BLOCK_START BlockType=PLAY` 行前打检查点，
//!   收到引擎 `RewindEvent` 时滚回对应检查点、丢弃暂存差异/错误，并逐字段比对 `rewind` 标记。

use std::fmt;

use crate::counters::{COUNTERS_PANEL, OracleCounters};
use crate::deviation::ApprovedDeviation;
use crate::diff::{
    DiffLocation, FieldDiff, compare_game_end_summary, compare_header, compare_rewind,
    compare_state_with,
};
use crate::project::{DiffScope, RewindEvent};
use crate::record::{
    OracleGame, OracleGameEndSummary, OracleHeader, OracleRecord, OracleRewind, OracleState,
    PanelValue, SampleKind,
};

/// 结构错误（采样点失配），优先级高于字段差异报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructuralMismatch {
    /// 强制点在 Oracle 当前位置找不到匹配记录。
    ForcedPointMismatch {
        /// Rust 采样分段。
        segment: u32,
        /// Rust 采样行号。
        line_no: u32,
        /// Rust 采样种类。
        kind: String,
        /// Oracle 当前位置描述（若已到末尾则为 `"<EOF>"`）。
        oracle_actual: String,
    },
    /// 非强制点越过了尚未消费的 Oracle 记录（或尚无前置已写盘状态）。
    SkippedOracleRecord {
        /// Rust 采样分段。
        segment: u32,
        /// Rust 采样行号。
        line_no: u32,
        /// Rust 采样种类。
        kind: String,
        /// 被跳过的 Oracle 记录描述。
        oracle_expected: String,
    },
    /// 引擎发出 `RewindEvent`，但找不到 `play_line_no` 检查点或 Oracle 当前位置不是 `rewind` 标记。
    RewindMismatch {
        /// 引擎发出的事件。
        event: RewindEvent,
        /// 具体原因。
        reason: String,
    },
    /// 身份硬断言失败：首张可见手牌推断出的我方 id 与 Oracle `header.player_id` 不一致。
    IdentityMismatch {
        /// 引擎推断值（`None` 表示没推断出来）。
        inferred: Option<u8>,
        /// Oracle `header.player_id`。
        oracle_player_id: i64,
    },
    /// 登记过的偏差的采样点数与登记的不一致。
    DeviationCountMismatch {
        /// 偏差名。
        name: &'static str,
        /// 登记的采样点数。
        expected: usize,
        /// 实际不同的采样点数。
        actual: usize,
    },
    /// 对局结束时 Oracle 还有未消费记录。
    TrailingOracleRecords {
        /// 剩余条数。
        remaining: usize,
        /// 第一条剩余记录描述。
        first_remaining: String,
    },
}

impl fmt::Display for StructuralMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForcedPointMismatch {
                segment,
                line_no,
                kind,
                oracle_actual,
            } => write!(
                f,
                "采样点失配（强制点）：Rust 产出 (seg={segment}, line={line_no}, kind={kind})，但 Oracle 下一条为 {oracle_actual}"
            ),
            Self::SkippedOracleRecord {
                segment,
                line_no,
                kind,
                oracle_expected,
            } => write!(
                f,
                "采样点失配（跳过 Oracle 记录）：Rust 到达 (seg={segment}, line={line_no}, kind={kind})，但 Oracle 尚有未消费记录 {oracle_expected}"
            ),
            Self::RewindMismatch { event, reason } => write!(
                f,
                "采样点失配（Rewind）：Rust 发出 Rewind(seg={}, play={}, rewind={})，{reason}",
                event.segment, event.play_line_no, event.rewind_line_no
            ),
            Self::DeviationCountMismatch {
                name,
                expected,
                actual,
            } => write!(
                f,
                "登记的偏差 {name} 应正好涉及 {expected} 个采样点，实际 {actual} 个"
            ),
            Self::TrailingOracleRecords {
                remaining,
                first_remaining,
            } => write!(
                f,
                "采样点失配（Oracle 末尾剩余 {remaining} 条未消费记录）：首条为 {first_remaining}"
            ),
            Self::IdentityMismatch {
                inferred,
                oracle_player_id,
            } => match inferred {
                Some(id) => write!(
                    f,
                    "身份硬断言失败：首张可见手牌推断我方 PlayerID={id}，Oracle header.player_id={oracle_player_id}"
                ),
                None => write!(
                    f,
                    "身份硬断言失败：引擎没推断出我方 PlayerID，Oracle header.player_id={oracle_player_id}"
                ),
            },
        }
    }
}

/// 单局对齐与比对结果。
#[derive(Debug, Clone)]
pub struct AlignOutcome {
    /// 首个结构错误（若存在则优先于字段差异报告）。
    pub structural_error: Option<StructuralMismatch>,
    /// 字段差异列表（`all == false` 时最多包含首条差异；但允许在 Rewind 检查点窗口内暂存后截断）。
    pub diffs: Vec<FieldDiff>,
    /// 匹配的 Oracle 写盘状态数。
    pub matched_written: usize,
    /// 通过去重对齐的非强制采样点数。
    pub matched_deduped: usize,
    /// 匹配的 Rewind 数。
    pub matched_rewinds: usize,
    /// 登记过的偏差与各自放行的采样点数。
    pub deviations: Vec<(&'static ApprovedDeviation, usize)>,
    /// 身份硬断言（驱动在对齐结束后填写；`None` 表示未比对）。
    pub identity: Option<crate::driver::IdentityCheck>,
    /// 卡组绑定两遍重放的过程（驱动在对齐结束后填写）。
    pub deck_pass: crate::driver::DeckPass,
}

impl AlignOutcome {
    /// 是否完全通过（无结构错误且 0 字段差异）。
    pub fn is_ok(&self) -> bool {
        self.structural_error.is_none() && self.diffs.is_empty()
    }
}

#[derive(Debug, Clone)]
struct AlignCheckpoint {
    segment: u32,
    play_line_no: u32,
    cursor: usize,
    last_state_idx: Option<usize>,
    diffs_len: usize,
    structural_error: Option<StructuralMismatch>,
    matched_written: usize,
    matched_deduped: usize,
    matched_rewinds: usize,
    deviations: Vec<(&'static ApprovedDeviation, usize)>,
}

/// 逐采样点流式对齐器。
#[derive(Debug)]
pub struct Aligner<'a> {
    oracle: &'a OracleGame,
    scope: &'a DiffScope,
    all_diffs: bool,
    cursor: usize,
    last_state_idx: Option<usize>,
    diffs: Vec<FieldDiff>,
    structural_error: Option<StructuralMismatch>,
    matched_written: usize,
    matched_deduped: usize,
    matched_rewinds: usize,
    checkpoints: Vec<AlignCheckpoint>,
    deviations: Vec<(&'static ApprovedDeviation, usize)>,
}

impl<'a> Aligner<'a> {
    /// 为单局创建对齐器。
    pub fn new(oracle: &'a OracleGame, scope: &'a DiffScope, all_diffs: bool) -> Self {
        Self {
            oracle,
            scope,
            all_diffs,
            cursor: 0,
            last_state_idx: None,
            diffs: Vec::new(),
            structural_error: None,
            matched_written: 0,
            matched_deduped: 0,
            matched_rewinds: 0,
            checkpoints: Vec::new(),
            deviations: Vec::new(),
        }
    }

    /// 按登记过的偏差放行（只给真引擎用）。
    #[must_use]
    pub fn with_deviations(mut self, deviations: &[&'static ApprovedDeviation]) -> Self {
        self.deviations = deviations.iter().map(|&d| (d, 0)).collect();
        self
    }

    /// 计数器的偏差：给采样点计数，并返回放行之后拿去比的计数器投影（没有放行时为 `None`）。
    ///
    /// 放行的那几条与 Oracle 完全相同，所以直接换成 Oracle 的；其余照旧比新版的。
    fn allow_counters(
        &mut self,
        oracle: &OracleState,
        rust: &OracleState,
        loc: DiffLocation<'_>,
    ) -> Option<PanelValue> {
        if !self
            .deviations
            .iter()
            .any(|(d, _)| d.old_counter.is_some() && d.covers(loc))
            || !self.scope.compares_counters()
        {
            return None;
        }
        let (Some(PanelValue::Counters(o)), Some(PanelValue::Counters(r))) = (
            oracle.stage3.get(COUNTERS_PANEL),
            rust.stage3.get(COUNTERS_PANEL),
        ) else {
            return None;
        };
        let mut allowed: Option<OracleCounters> = None;
        for (d, samples) in &mut self.deviations {
            let Some((id, sides)) = d.explains_counter(loc, o, r) else {
                continue;
            };
            if sides == [false; 2] {
                continue;
            }
            *samples += 1;
            let i = id as usize;
            let out = allowed.get_or_insert_with(|| r.clone());
            if sides[0] {
                out.player[i].clone_from(&o.player[i]);
            }
            if sides[1] {
                out.opponent[i].clone_from(&o.opponent[i]);
            }
        }
        allowed.map(PanelValue::Counters)
    }

    /// 比对一个状态采样点；落在登记过的偏差里的字段只计数。
    fn check_state(&mut self, oracle: &OracleState, rust: &OracleState, loc: DiffLocation<'_>) {
        let want_more = self.want_more_diffs();
        let allowed = self.allow_counters(oracle, rust, loc);
        let counters = allowed.as_ref();
        if !self
            .deviations
            .iter()
            .any(|(d, _)| d.old_counter.is_none() && d.covers(loc))
        {
            if want_more {
                let (scope, all) = (self.scope, self.all_diffs);
                compare_state_with(oracle, rust, counters, scope, loc, all, &mut self.diffs);
            }
            return;
        }
        let mut found = Vec::new();
        compare_state_with(oracle, rust, counters, self.scope, loc, true, &mut found);
        for (d, samples) in &mut self.deviations {
            let before = found.len();
            found.retain(|f| !d.allows(loc, &f.field_path));
            *samples += usize::from(found.len() < before);
        }
        if want_more {
            let keep = if self.all_diffs { found.len() } else { 1 };
            self.diffs.extend(found.into_iter().take(keep));
        }
    }

    fn want_more_diffs(&self) -> bool {
        // 注意：若存在活跃的 PLAY 检查点（可能后续发生 Rewind 丢弃暂存差异），
        // 即使 `all_diffs == false` 也保留在检查点之后暂存的首条差异；真正已有检查点之前的差异才可跳过。
        if self.all_diffs {
            return true;
        }
        let committed_len = self
            .checkpoints
            .first()
            .map_or(self.diffs.len(), |cp| cp.diffs_len);
        committed_len == 0 && self.diffs.len() == committed_len
    }

    /// 在 `BLOCK_START BlockType=PLAY` 行处理前记录检查点（不偷看是否会 rewind，不设固定上限、不丢弃检查点）。
    pub fn on_play_block_start(&mut self, segment: u32, play_line_no: u32) {
        self.checkpoints.push(AlignCheckpoint {
            segment,
            play_line_no,
            cursor: self.cursor,
            last_state_idx: self.last_state_idx,
            diffs_len: self.diffs.len(),
            structural_error: self.structural_error.clone(),
            matched_written: self.matched_written,
            matched_deduped: self.matched_deduped,
            matched_rewinds: self.matched_rewinds,
            deviations: self.deviations.clone(),
        });
    }

    /// 比对 `header`（开局前或局末由驱动调用）。
    pub fn check_header(&mut self, rust_header: &OracleHeader, source_file: &str) {
        if !self.want_more_diffs() {
            return;
        }
        let loc = DiffLocation {
            segment: 0,
            kind: "header",
            source_file,
            line_no: 0,
        };
        compare_header(
            &self.oracle.header,
            rust_header,
            self.scope,
            loc,
            self.all_diffs,
            &mut self.diffs,
        );
    }

    /// 处理一个状态采样点（`setup` / `out_of_block` / `block_end` / `segment_end` / `game_end_state` / `eof`）。
    pub fn on_state_sample(
        &mut self,
        segment: u32,
        line_no: u32,
        source_file: &str,
        kind: SampleKind,
        rust_state: &OracleState,
    ) {
        if self.structural_error.is_some() {
            return;
        }

        let next = self.oracle.records.get(self.cursor);
        let loc = DiffLocation {
            segment,
            kind: kind.as_str(),
            source_file,
            line_no,
        };

        // 情形 1：Oracle 下一条记录正好等于这个采样点 -> 前移指针并比对。
        if let Some(OracleRecord::State { meta, state }) = next
            && meta.segment == segment
            && meta.line_no == line_no
            && meta.kind == kind
        {
            self.last_state_idx = Some(self.cursor);
            self.cursor += 1;
            self.matched_written += 1;
            self.check_state(state, rust_state, loc);
            return;
        }

        // 情形 2：强制点在 Oracle 当前位置找不到 -> 采样点失配。
        if kind.is_forced() {
            self.structural_error = Some(StructuralMismatch::ForcedPointMismatch {
                segment,
                line_no,
                kind: kind.as_str().to_owned(),
                oracle_actual: describe_record(next),
            });
            return;
        }

        // 情形 3：非强制点。先检查是否已经越过了同 segment 同源文件的未消费 Oracle 记录。
        if let Some(rec) = next
            && record_was_skipped(rec, segment, source_file, line_no)
        {
            self.structural_error = Some(StructuralMismatch::SkippedOracleRecord {
                segment,
                line_no,
                kind: kind.as_str().to_owned(),
                oracle_expected: describe_record(Some(rec)),
            });
            return;
        }

        // 去重跳过：用最近一条已写盘状态比对（同 segment）。
        let Some(last_idx) = self.last_state_idx else {
            self.structural_error = Some(StructuralMismatch::SkippedOracleRecord {
                segment,
                line_no,
                kind: kind.as_str().to_owned(),
                oracle_expected: format!(
                    "非强制点出现在首条强制写盘点之前（Oracle 下一条：{}）",
                    describe_record(next)
                ),
            });
            return;
        };
        let Some(OracleRecord::State { meta, state }) = self.oracle.records.get(last_idx) else {
            self.structural_error = Some(StructuralMismatch::SkippedOracleRecord {
                segment,
                line_no,
                kind: kind.as_str().to_owned(),
                oracle_expected: "内部错误：last_state_idx 不指向状态记录".to_owned(),
            });
            return;
        };
        if meta.segment != segment {
            self.structural_error = Some(StructuralMismatch::SkippedOracleRecord {
                segment,
                line_no,
                kind: kind.as_str().to_owned(),
                oracle_expected: format!(
                    "segment={segment} 尚无前置写盘点（上一写盘点在 segment={}）",
                    meta.segment
                ),
            });
            return;
        }
        self.matched_deduped += 1;
        self.check_state(state, rust_state, loc);
    }

    /// 处理局末总结（强制点）。
    pub fn on_game_end_summary(
        &mut self,
        segment: u32,
        line_no: u32,
        source_file: &str,
        rust_summary: &OracleGameEndSummary,
    ) {
        if self.structural_error.is_some() {
            return;
        }
        let next = self.oracle.records.get(self.cursor);
        if let Some(OracleRecord::GameEndSummary(oracle_summary)) = next
            && oracle_summary.segment == segment
            && oracle_summary.line_no == line_no
        {
            self.cursor += 1;
            self.matched_written += 1;
            if self.want_more_diffs() {
                let loc = DiffLocation {
                    segment,
                    kind: "game_end_summary",
                    source_file,
                    line_no,
                };
                compare_game_end_summary(
                    oracle_summary,
                    rust_summary,
                    self.scope,
                    loc,
                    self.all_diffs,
                    &mut self.diffs,
                );
            }
            return;
        }
        self.structural_error = Some(StructuralMismatch::ForcedPointMismatch {
            segment,
            line_no,
            kind: "game_end_summary".to_owned(),
            oracle_actual: describe_record(next),
        });
    }

    /// 处理引擎发出的 `RewindEvent`：滚回 `(segment, play_line_no)` 检查点、丢弃暂存采样，并比对 `rewind` 标记。
    pub fn on_rewind(&mut self, event: RewindEvent, source_file: &str) {
        let Some(pos) = self
            .checkpoints
            .iter()
            .rposition(|cp| cp.segment == event.segment && cp.play_line_no == event.play_line_no)
        else {
            if self.structural_error.is_none() {
                self.structural_error = Some(StructuralMismatch::RewindMismatch {
                    event,
                    reason: "找不到对应的 PLAY 检查点".to_owned(),
                });
            }
            return;
        };

        let cp = self.checkpoints[pos].clone();
        self.checkpoints.truncate(pos);
        self.cursor = cp.cursor;
        self.last_state_idx = cp.last_state_idx;
        self.diffs.truncate(cp.diffs_len);
        self.structural_error = cp.structural_error;
        self.matched_written = cp.matched_written;
        self.matched_deduped = cp.matched_deduped;
        self.matched_rewinds = cp.matched_rewinds;
        self.deviations = cp.deviations;

        if self.structural_error.is_some() {
            return;
        }

        let next = self.oracle.records.get(self.cursor);
        match next {
            Some(OracleRecord::Rewind(oracle_rw)) => {
                self.cursor += 1;
                self.matched_rewinds += 1;
                let rust_rw = OracleRewind {
                    segment: event.segment,
                    play_line_no: event.play_line_no,
                    rewind_line_no: event.rewind_line_no,
                };
                if self.want_more_diffs() {
                    let loc = DiffLocation {
                        segment: event.segment,
                        kind: "rewind",
                        source_file,
                        line_no: event.rewind_line_no,
                    };
                    compare_rewind(
                        oracle_rw,
                        &rust_rw,
                        self.scope,
                        loc,
                        self.all_diffs,
                        &mut self.diffs,
                    );
                }
            }
            other => {
                self.structural_error = Some(StructuralMismatch::RewindMismatch {
                    event,
                    reason: format!(
                        "Oracle 当前位置不是 rewind 标记，而是 {}",
                        describe_record(other)
                    ),
                });
            }
        }
    }

    /// 结束对局并检查是否还有未消费的 Oracle 记录。
    pub fn finish(mut self) -> AlignOutcome {
        if self.structural_error.is_none() && self.cursor < self.oracle.records.len() {
            let remaining = self.oracle.records.len() - self.cursor;
            self.structural_error = Some(StructuralMismatch::TrailingOracleRecords {
                remaining,
                first_remaining: describe_record(self.oracle.records.get(self.cursor)),
            });
        }
        let miscounted = self
            .deviations
            .iter()
            .find(|(d, samples)| d.is_countable(self.scope) && d.samples != *samples);
        if let (None, Some(&(d, actual))) = (&self.structural_error, miscounted) {
            self.structural_error = Some(StructuralMismatch::DeviationCountMismatch {
                name: d.name,
                expected: d.samples,
                actual,
            });
        }
        if !self.all_diffs && self.diffs.len() > 1 {
            self.diffs.truncate(1);
        }
        AlignOutcome {
            structural_error: self.structural_error,
            diffs: self.diffs,
            matched_written: self.matched_written,
            matched_deduped: self.matched_deduped,
            matched_rewinds: self.matched_rewinds,
            deviations: self.deviations,
            identity: None,
            deck_pass: crate::driver::DeckPass::default(),
        }
    }
}

fn record_was_skipped(rec: &OracleRecord, segment: u32, source_file: &str, line_no: u32) -> bool {
    match rec {
        OracleRecord::Header(_) => true,
        OracleRecord::State { meta, .. } => {
            meta.segment < segment
                || (meta.segment == segment
                    && meta.source_file == source_file
                    && meta.line_no < line_no)
        }
        OracleRecord::GameEndSummary(s) => {
            s.segment < segment || (s.segment == segment && s.line_no < line_no)
        }
        // Rewind 标记只有在收到 RewindEvent 时才消费；在进入待回溯区间内未触发 rewind 前不算跳过。
        OracleRecord::Rewind(_) => false,
    }
}

fn describe_record(rec: Option<&OracleRecord>) -> String {
    match rec {
        None => "<EOF>".to_owned(),
        Some(OracleRecord::Header(_)) => "header".to_owned(),
        Some(OracleRecord::State { meta, .. }) => format!(
            "(seg={}, line={}, file={}, kind={})",
            meta.segment, meta.line_no, meta.source_file, meta.kind
        ),
        Some(OracleRecord::GameEndSummary(s)) => {
            format!(
                "(seg={}, line={}, kind=game_end_summary)",
                s.segment, s.line_no
            )
        }
        Some(OracleRecord::Rewind(r)) => format!(
            "(seg={}, play={}, rewind={}, kind=rewind)",
            r.segment, r.play_line_no, r.rewind_line_no
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::OracleSampleMeta;

    fn state(segment: u32, turn: i64) -> OracleState {
        OracleState {
            segment,
            turn,
            step: "MAIN_ACTION".to_owned(),
            ..Default::default()
        }
    }

    fn state_rec(segment: u32, line_no: u32, kind: SampleKind, turn: i64) -> OracleRecord {
        OracleRecord::State {
            meta: OracleSampleMeta {
                kind,
                line_no,
                source_file: "Power.log".to_owned(),
                segment,
            },
            state: Box::new(state(segment, turn)),
        }
    }

    fn make_game(records: Vec<OracleRecord>) -> OracleGame {
        OracleGame {
            header: OracleHeader {
                schema_version: "1.0".to_owned(),
                slug: "unit".to_owned(),
                ..Default::default()
            },
            records,
        }
    }

    #[test]
    fn dedup_skip_passes_when_unchanged_and_diffs_when_changed() {
        let game = make_game(vec![
            state_rec(0, 10, SampleKind::Setup, 0),
            state_rec(0, 30, SampleKind::BlockEnd, 1),
            state_rec(0, 40, SampleKind::GameEndState, 1),
            OracleRecord::GameEndSummary(OracleGameEndSummary {
                line_no: 40,
                segment: 0,
                result: "WIN".to_owned(),
                was_conceded: false,
                turns: 1,
            }),
        ]);
        let scope = DiffScope::full_phase2();

        // 去重点（line 20）状态与 line 10 相同 -> 0 Diff
        let mut a = Aligner::new(&game, &scope, false);
        a.on_state_sample(0, 10, "Power.log", SampleKind::Setup, &state(0, 0));
        a.on_state_sample(0, 20, "Power.log", SampleKind::BlockEnd, &state(0, 0));
        a.on_state_sample(0, 30, "Power.log", SampleKind::BlockEnd, &state(0, 1));
        a.on_state_sample(0, 40, "Power.log", SampleKind::GameEndState, &state(0, 1));
        a.on_game_end_summary(
            0,
            40,
            "Power.log",
            &OracleGameEndSummary {
                line_no: 40,
                segment: 0,
                result: "WIN".to_owned(),
                was_conceded: false,
                turns: 1,
            },
        );
        let out = a.finish();
        assert!(out.is_ok(), "期望 0 Diff：{out:?}");
        assert_eq!(out.matched_written, 4);
        assert_eq!(out.matched_deduped, 1);

        // 去重点（line 20）状态与 line 10 不同 -> 报 turn 差异
        let mut b = Aligner::new(&game, &scope, false);
        b.on_state_sample(0, 10, "Power.log", SampleKind::Setup, &state(0, 0));
        b.on_state_sample(0, 20, "Power.log", SampleKind::BlockEnd, &state(0, 99));
        b.on_state_sample(0, 30, "Power.log", SampleKind::BlockEnd, &state(0, 1));
        b.on_state_sample(0, 40, "Power.log", SampleKind::GameEndState, &state(0, 1));
        b.on_game_end_summary(
            0,
            40,
            "Power.log",
            &OracleGameEndSummary {
                line_no: 40,
                segment: 0,
                result: "WIN".to_owned(),
                was_conceded: false,
                turns: 1,
            },
        );
        let out = b.finish();
        assert!(out.structural_error.is_none());
        assert_eq!(out.diffs.len(), 1);
        assert_eq!(out.diffs[0].line_no, 20);
        assert_eq!(out.diffs[0].field_path, "turn");
    }

    static TURN_DEVIATION: ApprovedDeviation = ApprovedDeviation {
        name: "unit",
        slug: "unit",
        segment: 0,
        lines: (15, 35),
        extra_points: &[],
        fields: &["turn"],
        samples: 2,
        old_counter: None,
        pending: false,
    };

    /// 放行区间内的登记字段只计数；区间外、别的字段、次数不对都照样报。
    #[test]
    fn an_approved_deviation_is_counted_and_nothing_else_is() {
        let game = make_game(vec![
            state_rec(0, 10, SampleKind::Setup, 0),
            state_rec(0, 40, SampleKind::Eof, 0),
        ]);
        let scope = DiffScope::full_phase2();
        let run = |changed: &[(u32, &str)]| {
            let mut a = Aligner::new(&game, &scope, true).with_deviations(&[&TURN_DEVIATION]);
            for (line, kind) in [
                (10, SampleKind::Setup),
                (20, SampleKind::BlockEnd),
                (30, SampleKind::BlockEnd),
                (40, SampleKind::Eof),
            ] {
                let mut s = state(0, 0);
                for (_, field) in changed.iter().filter(|(l, _)| *l == line) {
                    match *field {
                        "turn" => s.turn = 7,
                        _ => s.step = "OTHER".to_owned(),
                    }
                }
                a.on_state_sample(0, line, "Power.log", kind, &s);
            }
            a.finish()
        };

        let ok = run(&[(20, "turn"), (30, "turn")]);
        assert!(ok.is_ok(), "{ok:?}");
        assert_eq!(ok.deviations[0].1, 2);

        let short = run(&[(20, "turn")]);
        assert!(matches!(
            short.structural_error,
            Some(StructuralMismatch::DeviationCountMismatch {
                expected: 2,
                actual: 1,
                ..
            })
        ));

        let other = run(&[(20, "turn"), (30, "turn"), (30, "step")]);
        assert_eq!(other.diffs.len(), 1);
        assert_eq!(other.diffs[0].field_path, "step");

        let outside = run(&[(20, "turn"), (30, "turn"), (40, "turn")]);
        assert_eq!(outside.diffs.len(), 1);
        assert_eq!(outside.diffs[0].line_no, 40);
    }

    /// 回溯丢弃的采样点也退回计数。
    #[test]
    fn a_rewind_takes_back_the_deviation_samples() {
        let game = make_game(vec![
            state_rec(0, 10, SampleKind::Setup, 0),
            OracleRecord::Rewind(OracleRewind {
                segment: 0,
                play_line_no: 16,
                rewind_line_no: 25,
            }),
            state_rec(0, 40, SampleKind::Eof, 0),
        ]);
        let scope = DiffScope::full_phase2();
        let mut a = Aligner::new(&game, &scope, false).with_deviations(&[&TURN_DEVIATION]);
        a.on_state_sample(0, 10, "Power.log", SampleKind::Setup, &state(0, 0));
        a.on_play_block_start(0, 16);
        a.on_state_sample(0, 20, "Power.log", SampleKind::BlockEnd, &state(0, 7));
        a.on_rewind(
            RewindEvent {
                segment: 0,
                play_line_no: 16,
                rewind_line_no: 25,
            },
            "Power.log",
        );
        for line in [28, 32] {
            a.on_state_sample(0, line, "Power.log", SampleKind::BlockEnd, &state(0, 7));
        }
        a.on_state_sample(0, 40, "Power.log", SampleKind::Eof, &state(0, 0));
        let out = a.finish();
        assert!(out.is_ok(), "{out:?}");
        assert_eq!(out.deviations[0].1, 2);
    }

    #[test]
    fn segment_switch_and_truncated_eof() {
        let game = make_game(vec![
            state_rec(0, 10, SampleKind::Setup, 0),
            state_rec(0, 50, SampleKind::SegmentEnd, 3),
            state_rec(1, 60, SampleKind::Setup, 3),
            state_rec(1, 90, SampleKind::Eof, 4),
        ]);
        let scope = DiffScope::full_phase2();
        let mut a = Aligner::new(&game, &scope, false);
        a.on_state_sample(0, 10, "Power.log", SampleKind::Setup, &state(0, 0));
        a.on_state_sample(0, 50, "Power.log", SampleKind::SegmentEnd, &state(0, 3));
        a.on_state_sample(1, 60, "Power.log", SampleKind::Setup, &state(1, 3));
        a.on_state_sample(1, 70, "Power.log", SampleKind::OutOfBlock, &state(1, 3));
        a.on_state_sample(1, 90, "Power.log", SampleKind::Eof, &state(1, 4));
        let out = a.finish();
        assert!(out.is_ok(), "{out:?}");
        assert_eq!(out.matched_written, 4);
        assert_eq!(out.matched_deduped, 1);
    }

    #[test]
    fn rewind_discards_tentative_samples_and_diffs_including_play_line() {
        let game = make_game(vec![
            state_rec(0, 10, SampleKind::Setup, 0),
            state_rec(0, 20, SampleKind::BlockEnd, 1),
            OracleRecord::Rewind(OracleRewind {
                segment: 0,
                play_line_no: 25,
                rewind_line_no: 35,
            }),
            state_rec(0, 40, SampleKind::BlockEnd, 2),
            state_rec(0, 50, SampleKind::Eof, 2),
        ]);
        let scope = DiffScope::full_phase2();
        let mut a = Aligner::new(&game, &scope, true);
        a.on_state_sample(0, 10, "Power.log", SampleKind::Setup, &state(0, 0));
        a.on_state_sample(0, 20, "Power.log", SampleKind::BlockEnd, &state(0, 1));
        // 在 play_line_no=25 之前打检查点
        a.on_play_block_start(0, 25);
        // 暂存样本（含 play_line_no 本身的 out_of_block 与区间内的 block_end，故意带差异）
        a.on_state_sample(0, 25, "Power.log", SampleKind::OutOfBlock, &state(0, 777));
        a.on_state_sample(0, 30, "Power.log", SampleKind::BlockEnd, &state(0, 888));
        assert!(!a.diffs.is_empty());

        // 引擎在 35 触发 Rewind -> 丢弃 25..=35 的暂存差异并比对 rewind 标记
        a.on_rewind(
            RewindEvent {
                segment: 0,
                play_line_no: 25,
                rewind_line_no: 35,
            },
            "Power.log",
        );
        a.on_state_sample(0, 40, "Power.log", SampleKind::BlockEnd, &state(0, 2));
        a.on_state_sample(0, 50, "Power.log", SampleKind::Eof, &state(0, 2));
        let out = a.finish();
        assert!(out.is_ok(), "回滚后应 0 Diff：{out:?}");
        assert_eq!(out.matched_rewinds, 1);
    }

    #[test]
    fn in_block_complete_matches_game_end_state_and_summary() {
        // COMPLETE 落在块内：先 game_end_state（强制），再 game_end_summary（强制），无 eof。
        let game = make_game(vec![
            state_rec(0, 10, SampleKind::Setup, 0),
            state_rec(0, 25, SampleKind::GameEndState, 3),
            OracleRecord::GameEndSummary(OracleGameEndSummary {
                line_no: 25,
                segment: 0,
                result: "LOSS".to_owned(),
                was_conceded: true,
                turns: 3,
            }),
        ]);
        let scope = DiffScope::full_phase2();
        let mut a = Aligner::new(&game, &scope, false);
        a.on_state_sample(0, 10, "Power.log", SampleKind::Setup, &state(0, 0));
        a.on_state_sample(0, 25, "Power.log", SampleKind::GameEndState, &state(0, 3));
        a.on_game_end_summary(
            0,
            25,
            "Power.log",
            &OracleGameEndSummary {
                line_no: 25,
                segment: 0,
                result: "LOSS".to_owned(),
                was_conceded: true,
                turns: 3,
            },
        );
        let out = a.finish();
        assert!(out.is_ok(), "{out:?}");
    }

    #[test]
    fn sampling_point_mismatches_are_reported() {
        let game = make_game(vec![
            state_rec(0, 10, SampleKind::Setup, 0),
            state_rec(0, 20, SampleKind::BlockEnd, 1),
            state_rec(0, 30, SampleKind::Eof, 1),
        ]);
        let scope = DiffScope::full_phase2();

        // 1. 强制点行号不对
        let mut a = Aligner::new(&game, &scope, false);
        a.on_state_sample(0, 11, "Power.log", SampleKind::Setup, &state(0, 0));
        assert!(matches!(
            a.finish().structural_error,
            Some(StructuralMismatch::ForcedPointMismatch { .. })
        ));

        // 2. 跳过中间一条 Oracle 记录
        let mut b = Aligner::new(&game, &scope, false);
        b.on_state_sample(0, 10, "Power.log", SampleKind::Setup, &state(0, 0));
        b.on_state_sample(0, 25, "Power.log", SampleKind::BlockEnd, &state(0, 0));
        assert!(matches!(
            b.finish().structural_error,
            Some(StructuralMismatch::SkippedOracleRecord { .. })
        ));

        // 3. 末尾残留未消费 Oracle 记录
        let mut c = Aligner::new(&game, &scope, false);
        c.on_state_sample(0, 10, "Power.log", SampleKind::Setup, &state(0, 0));
        c.on_state_sample(0, 20, "Power.log", SampleKind::BlockEnd, &state(0, 1));
        assert!(matches!(
            c.finish().structural_error,
            Some(StructuralMismatch::TrailingOracleRecords { remaining: 1, .. })
        ));
    }
}
