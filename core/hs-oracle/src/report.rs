//! 人类可读差异报告、按 `field_path` 汇总表与 GM7 机读 JSON 摘要（`T2-04.md` §3.8）。

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::OracleError;
use crate::align::StructuralMismatch;
use crate::counters::CountersCompared;
use crate::deviation::ApprovedDeviation;
use crate::diff::FieldDiff;
use crate::manifest::gm7_root;
use crate::project::{DiffScope, normalize_array_indices};
use crate::related::RelatedKept;
use crate::secrets::SecretsCompared;

/// 单局对账报告。
#[derive(Debug, Clone, Serialize)]
pub struct GameReport {
    /// 对局 slug。
    pub slug: String,
    /// 是否 0 Diff（无结构错误且无字段差异）。
    pub passed: bool,
    /// 结构错误描述（优先于字段差异）。
    pub structural_error: Option<String>,
    /// 本局收集的字段差异（默认最多 1 条，`--all` 时全部）。
    pub diffs: Vec<FieldDiff>,
    /// 匹配的写盘快照数。
    pub matched_written: usize,
    /// 匹配的去重采样点数。
    pub matched_deduped: usize,
    /// 匹配的 Rewind 数。
    pub matched_rewinds: usize,
    /// 本局登记的已批准偏差与各自放行的采样点数。
    pub approved_deviations: Vec<(&'static str, usize)>,
    /// 同上，登记了、还待用户批的。
    pub pending_deviations: Vec<(&'static str, usize)>,
    /// 是否做了身份硬断言（只对真引擎；Oracle `header.player_id > 0` 就比，
    /// 引擎没推断出我方与推断错误同样记为失配；Oracle `player_id <= 0` 时不比）。
    pub identity_checked: bool,
    /// 身份硬断言是否通过（未比对时为 `false`）。
    pub identity_ok: bool,
    /// 第一遍是否绑定了候选卡组。
    pub deck_bound: bool,
    /// 第一遍引擎 `OracleView::deck_mismatch()` 的实测返回值（未绑卡组时为 `None`）。
    pub deck_mismatch: Option<String>,
    /// 是否因卡组不符作废第一遍、解绑卡组重跑了第二遍。
    pub replayed_without_deck: bool,
    /// 本局耗时（毫秒）。
    pub elapsed_ms: u64,
    /// 参与对账的计数器条目数（计数器不在口径里时不出现）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counters_compared: Option<CountersCompared>,
    /// 参与对账的奥秘条目数（奥秘不在口径里时不出现）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets_compared: Option<SecretsCompared>,
    /// `--related-layer` 时 Oracle 侧留下的关联卡条目数（其余口径不出现在 JSON 里）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related_kept: Option<RelatedKept>,
}

impl GameReport {
    /// 从对齐结果构造单局报告（同时回填日志原文）。
    pub fn from_align(
        slug: String,
        structural_error: Option<StructuralMismatch>,
        diffs: Vec<FieldDiff>,
        matched_written: usize,
        matched_deduped: usize,
        matched_rewinds: usize,
        elapsed_ms: u64,
    ) -> Self {
        let passed = structural_error.is_none() && diffs.is_empty();
        Self {
            slug,
            passed,
            structural_error: structural_error.map(|e| e.to_string()),
            diffs,
            matched_written,
            matched_deduped,
            matched_rewinds,
            approved_deviations: Vec::new(),
            pending_deviations: Vec::new(),
            identity_checked: false,
            identity_ok: false,
            deck_bound: false,
            deck_mismatch: None,
            replayed_without_deck: false,
            elapsed_ms,
            counters_compared: None,
            secrets_compared: None,
            related_kept: None,
        }
    }

    /// 记录登记过的偏差的命中情况。
    #[must_use]
    pub fn with_deviations(mut self, deviations: Vec<(&'static ApprovedDeviation, usize)>) -> Self {
        for (d, n) in deviations {
            let list = if d.pending {
                &mut self.pending_deviations
            } else {
                &mut self.approved_deviations
            };
            list.push((d.name, n));
        }
        self
    }

    /// 记录身份硬断言结果。
    #[must_use]
    pub fn with_identity(mut self, identity: Option<crate::driver::IdentityCheck>) -> Self {
        self.identity_checked = identity.is_some();
        self.identity_ok = identity.is_some_and(|i| i.ok);
        self
    }

    /// 记录卡组绑定两遍重放的过程（引擎实测）。
    #[must_use]
    pub fn with_deck_pass(mut self, deck_pass: crate::driver::DeckPass) -> Self {
        self.deck_bound = deck_pass.deck_bound;
        self.deck_mismatch = deck_pass.first_pass_mismatch;
        self.replayed_without_deck = deck_pass.replayed_without_deck;
        self
    }

    /// 记录参与对账的计数器条目数。
    #[must_use]
    pub fn with_counters_compared(mut self, n: Option<CountersCompared>) -> Self {
        self.counters_compared = n;
        self
    }

    /// 记录参与对账的奥秘条目数。
    #[must_use]
    pub fn with_secrets_compared(mut self, n: Option<SecretsCompared>) -> Self {
        self.secrets_compared = n;
        self
    }

    /// 记录 `--related-layer` 过滤后 Oracle 侧留下的条目数。
    #[must_use]
    pub fn with_related_kept(mut self, kept: Option<RelatedKept>) -> Self {
        self.related_kept = kept;
        self
    }

    /// 构造单局结构失配报告（如对局切分与 manifest 不一致、manifest 局号非法等），
    /// 供整次运行继续汇总、落盘 `last.json` 并按退出码 1 返回。
    pub fn structural_error(slug: String, reason: String, elapsed_ms: u64) -> Self {
        Self {
            slug,
            passed: false,
            structural_error: Some(reason),
            diffs: Vec::new(),
            matched_written: 0,
            matched_deduped: 0,
            matched_rewinds: 0,
            approved_deviations: Vec::new(),
            pending_deviations: Vec::new(),
            identity_checked: false,
            identity_ok: false,
            deck_bound: false,
            deck_mismatch: None,
            replayed_without_deck: false,
            elapsed_ms,
            counters_compared: None,
            secrets_compared: None,
            related_kept: None,
        }
    }
}

/// 按 `field_path` 汇总的差异局数条目。
#[derive(Debug, Clone, Serialize)]
pub struct FieldPathSummary {
    /// 归一化字段路径（数组下标归并为 `[*]`）。
    pub field_path: String,
    /// 涉及差异的局数。
    pub game_count: usize,
}

/// 整次运行的汇总报告（同时用于 stdout 排版与 `last.json` 落盘）。
#[derive(Debug, Clone, Serialize)]
pub struct RunReport {
    /// 使用的引擎名（`"echo"` / `"null"` / `"hs-engine"`）。
    pub engine: String,
    /// 口径预设（`"2-core"` / `"2-entities"` / `"2-full"`）。
    pub stage: String,
    /// 是否为完整阶段 2 退出口径。
    pub is_full_phase2: bool,
    /// 额外口径描述。
    pub scope_desc: String,
    /// 总局数。
    pub total_games: usize,
    /// 0 Diff 局数。
    pub passed_games: usize,
    /// 存在字段差异的局数（不含结构错误）。
    pub diff_games: usize,
    /// 存在结构错误的局数。
    pub structural_error_games: usize,
    /// 做了身份硬断言的局数。
    pub identity_checked_games: usize,
    /// 身份硬断言通过的局数。
    pub identity_ok_games: usize,
    /// 第一遍绑定了候选卡组的局数。
    pub deck_bound_games: usize,
    /// 引擎判卡组不符、解绑重跑第二遍的局数。
    pub replayed_without_deck_games: usize,
    /// 各局参与对账的计数器条目数之和（计数器不在口径里时不出现）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counters_compared: Option<CountersCompared>,
    /// 各局参与对账的奥秘条目数之和（奥秘不在口径里时不出现）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets_compared: Option<SecretsCompared>,
    /// `--related-layer` 时各局 Oracle 侧留下的关联卡条目数之和（其余口径不出现在 JSON 里）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related_kept: Option<RelatedKept>,
    /// 总耗时（毫秒）。
    pub elapsed_ms: u64,
    /// 按 `field_path` 汇总的差异局数（降序）。
    pub by_field_path: Vec<FieldPathSummary>,
    /// 各局明细（按 slug 排序）。
    pub games: Vec<GameReport>,
}

impl RunReport {
    /// 汇总全部对局结果。
    pub fn build(
        engine: &str,
        scope: &DiffScope,
        mut games: Vec<GameReport>,
        elapsed_ms: u64,
    ) -> Self {
        games.sort_by(|a, b| a.slug.cmp(&b.slug));
        let total_games = games.len();
        let mut passed_games = 0usize;
        let mut diff_games = 0usize;
        let mut structural_error_games = 0usize;
        let mut path_games: BTreeMap<String, usize> = BTreeMap::new();

        for g in &games {
            if g.passed {
                passed_games += 1;
            } else if g.structural_error.is_some() {
                structural_error_games += 1;
            } else {
                diff_games += 1;
            }
            let mut seen_in_game: BTreeSet<String> = BTreeSet::new();
            for d in &g.diffs {
                let norm = normalize_array_indices(&d.field_path);
                if seen_in_game.insert(norm.clone()) {
                    *path_games.entry(norm).or_insert(0) += 1;
                }
            }
        }

        let mut by_field_path: Vec<FieldPathSummary> = path_games
            .into_iter()
            .map(|(field_path, game_count)| FieldPathSummary {
                field_path,
                game_count,
            })
            .collect();
        by_field_path.sort_by(|a, b| {
            b.game_count
                .cmp(&a.game_count)
                .then_with(|| a.field_path.cmp(&b.field_path))
        });

        Self {
            engine: engine.to_owned(),
            stage: scope.preset.as_str().to_owned(),
            is_full_phase2: scope.is_full_phase2(),
            scope_desc: scope.describe(),
            total_games,
            passed_games,
            diff_games,
            structural_error_games,
            identity_checked_games: games.iter().filter(|g| g.identity_checked).count(),
            identity_ok_games: games.iter().filter(|g| g.identity_ok).count(),
            deck_bound_games: games.iter().filter(|g| g.deck_bound).count(),
            replayed_without_deck_games: games.iter().filter(|g| g.replayed_without_deck).count(),
            counters_compared: scope.compares_counters().then(|| {
                let mut sum = CountersCompared::default();
                for c in games.iter().filter_map(|g| g.counters_compared) {
                    sum += c;
                }
                sum
            }),
            secrets_compared: scope.compares_secrets().then(|| {
                let mut sum = SecretsCompared::default();
                for c in games.iter().filter_map(|g| g.secrets_compared) {
                    sum += c;
                }
                sum
            }),
            related_kept: scope.related_layer.as_ref().map(|_| {
                let mut sum = RelatedKept::default();
                for k in games.iter().filter_map(|g| g.related_kept) {
                    sum += k;
                }
                sum
            }),
            elapsed_ms,
            by_field_path,
            games,
        }
    }

    /// 是否全部 0 Diff。
    pub fn all_passed(&self) -> bool {
        self.passed_games == self.total_games
            && self.diff_games == 0
            && self.structural_error_games == 0
    }

    /// 排版人类可读报告（`T2-04.md` §3.8）。
    pub fn format_human(&self) -> String {
        let mut s = String::new();
        if !self.is_full_phase2 {
            let _ = writeln!(
                s,
                "⚠️  非完整口径（{}）——此结果不可作为阶段 2 退出 0 Diff 依据",
                self.scope_desc
            );
        }

        for g in &self.games {
            if let Some(err) = &g.structural_error {
                let _ = writeln!(s, "[STRUCTURAL] {} | {err}", g.slug);
                continue;
            }
            for d in &g.diffs {
                let _ = writeln!(
                    s,
                    "[DIFF] {} / seg={} / {} / {}:{} / {}",
                    g.slug, d.segment, d.kind, d.source_file, d.line_no, d.field_path
                );
                let _ = writeln!(s, "  oracle: {}", truncate_val(&d.oracle_val, 240));
                let _ = writeln!(s, "  rust:   {}", truncate_val(&d.rust_val, 240));
                if let Some(line) = &d.log_line {
                    let _ = writeln!(s, "  log:    {}", truncate_val(line, 240));
                }
            }
        }

        if !self.by_field_path.is_empty() {
            let _ = writeln!(s, "\n差异字段汇总（按 field_path 统计局数）：");
            let _ = writeln!(s, "  {:<44} {:>6}", "field_path", "局数");
            let _ = writeln!(s, "  {:-<44} {:-<6}", "", "");
            for row in &self.by_field_path {
                let _ = writeln!(s, "  {:<44} {:>6}", row.field_path, row.game_count);
            }
        }

        let _ = writeln!(
            s,
            "\noracle-diff 汇总（engine={}, {}）：共 {} 局，0 Diff {} 局，字段差异 {} 局，结构失配 {} 局，耗时 {:.2} s",
            self.engine,
            self.scope_desc,
            self.total_games,
            self.passed_games,
            self.diff_games,
            self.structural_error_games,
            self.elapsed_ms as f64 / 1000.0
        );
        // 同一局的不同分段各有一条登记，局数按对局去重。
        for (label, listed) in [
            (
                "已批准的偏差",
                (|g| &g.approved_deviations) as fn(&GameReport) -> &Vec<_>,
            ),
            ("待批的偏差", |g| &g.pending_deviations),
        ] {
            let mut totals: BTreeMap<&str, (BTreeSet<&str>, usize)> = BTreeMap::new();
            for g in &self.games {
                for &(name, samples) in listed(g).iter().filter(|(_, n)| *n > 0) {
                    let total = totals.entry(name).or_default();
                    total.0.insert(&g.slug);
                    total.1 += samples;
                }
            }
            for (name, (games, samples)) in totals {
                let games = games.len();
                let _ = writeln!(s, "{label}：{name}，{games} 局，放行 {samples} 个采样点");
            }
        }
        if self.identity_checked_games > 0 {
            let _ = writeln!(
                s,
                "身份硬断言：比对 {} 局，通过 {} 局（共 {} 局）",
                self.identity_checked_games, self.identity_ok_games, self.total_games
            );
        }
        if self.deck_bound_games > 0 {
            let _ = write!(
                s,
                "卡组判定（引擎 deck_mismatch 实测）：第一遍绑定卡组 {} 局，判不符并解绑重跑 {} 局",
                self.deck_bound_games, self.replayed_without_deck_games
            );
            for g in self.games.iter().filter(|g| g.replayed_without_deck) {
                let _ = write!(
                    s,
                    "；{}：{}",
                    g.slug,
                    g.deck_mismatch.as_deref().unwrap_or("")
                );
            }
            let _ = writeln!(s);
        }
        if let Some(c) = self.counters_compared {
            let _ = writeln!(
                s,
                "计数器：比对 {} 条，其中有值的 {} 条（{} 局合计）",
                c.entries, c.with_value, self.total_games
            );
        }
        if let Some(c) = self.secrets_compared {
            let _ = writeln!(
                s,
                "奥秘：比对活跃奥秘 {} 条（{} 个采样点）、secret_list {} 行（{} 局合计）",
                c.active, c.samples, c.list_rows, self.total_games
            );
        }
        if let Some(k) = self.related_kept {
            let _ = writeln!(
                s,
                "关联卡按层过滤：Oracle 侧留下 related_cards {} 条、opponent_tracker.related_cards {} 条（{} 局合计）",
                k.related_cards, k.opponent_tracker, self.total_games
            );
        }
        if !self.is_full_phase2 {
            let _ = writeln!(s, "⚠️  非完整口径（{}）", self.scope_desc);
        }
        s
    }

    /// 将机读 JSON 摘要写入指定路径（默认 `$GM7_ROOT/rust/tmp/oracle-diff/last.json`）。
    pub fn write_json_summary(&self, path: &Path) -> Result<(), OracleError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| OracleError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(|source| OracleError::Json {
            context: path.display().to_string(),
            source,
        })?;
        std::fs::write(path, json).map_err(|source| OracleError::Io {
            path: path.to_path_buf(),
            source,
        })
    }
}

/// 机读摘要默认输出路径（只落 GM7，绝不写进仓库）。
pub fn default_summary_path() -> PathBuf {
    gm7_root().join("rust/tmp/oracle-diff/last.json")
}

fn truncate_val(s: &str, max_chars: usize) -> String {
    let mut it = s.chars();
    let prefix: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}
