//! 投影清单、`DiffScope` / `StagePreset`、`ReplayEngine` / `OracleView` 接口，以及 `EchoEngine` / `NullEngine` 替身。

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;

use hs_log::TimelineLine;
use hs_model::{EntityCardRef, FakeCardSpec, LogTime, PlayerId};

use crate::record::{
    OracleGame, OracleGameEndSummary, OracleHeader, OracleRecord, OracleRewind, OracleState,
    SampleKind,
};
use crate::structure::{
    BoundDeck, MatchInfo, is_block_end, is_block_start, is_complete, is_play_block_start,
    is_power_task_list, is_ptl_create_game,
};

/// 阶段 2 投影排除清单（必须与 `docs/rewrite/stage2/README.md` 第 4.2 节完全一致）。
/// 改动本常量时必须同步修改 README §4.2 表格（由单元测试强制校验）。
pub const PHASE2_EXCLUDED: &[(&str, &str)] = &[
    ("secrets", "奥秘推导属 hs-rules"),
    ("counters", "66 种计数器属 hs-rules"),
    ("active_effects", "EffectSystem 属 hs-rules"),
    ("highlights", "悬停协同高亮属 L2 谓词"),
    ("related_cards", "关联卡属 L1/L2/L3"),
    ("opponent_tracker.related_cards", "同上"),
    (
        "queued_action_count",
        "旧 Swift 实现细节（延迟创建队列长度），新引擎无对应物",
    ),
];

/// 永久排除、任何口径都不摘除的投影（旧 Swift 实现细节，新引擎无对应物）。
pub const PERMANENTLY_EXCLUDED: &str = "queued_action_count";

/// 阶段 3 已摘除的投影（`docs/rewrite/stage3/T3-01.md` §1.5）：后续任务把字段加进来即视为摘除，
/// 默认口径（`2-full`）随之把它纳入对账；更窄的 `2-core` / `2-entities` 不受影响。T3-03 起有 `counters`，T3-04 起有 `secrets`。
pub const PHASE3_UNEXCLUDED: &[&str] = &["secrets", "counters"];

/// 阶段 3 可摘除的投影：`PHASE2_EXCLUDED` 去掉 [`PERMANENTLY_EXCLUDED`]，保持表内顺序。
pub fn stage3_panels() -> impl Iterator<Item = &'static str> {
    PHASE2_EXCLUDED
        .iter()
        .map(|&(p, _)| p)
        .filter(|&p| p != PERMANENTLY_EXCLUDED)
}

/// 校验 `--unexclude` 的取值：只认 [`stage3_panels`] 里的 6 项，`queued_action_count` 拒绝。
pub fn parse_unexclude(name: &str) -> Result<&'static str, String> {
    let name = name.trim();
    if name == PERMANENTLY_EXCLUDED {
        return Err(format!(
            "{PERMANENTLY_EXCLUDED} 是永久排除项（旧 Swift 实现细节，新引擎无对应物），不能摘除"
        ));
    }
    stage3_panels().find(|&p| p == name).ok_or_else(|| {
        format!(
            "未知 --unexclude 值：{name}（可选：{}）",
            stage3_panels().collect::<Vec<_>>().join("、")
        )
    })
}

/// 阶段 3 新增的顶级面板名（`opponent_tracker.related_cards` 归 `opponent_tracker` 面板）。
pub const STAGE3_SECTIONS: &[&str] = &[
    "secrets",
    "counters",
    "active_effects",
    "highlights",
    "related_cards",
];

/// 阶段 2 对账口径预设（`docs/rewrite/stage2/T2-04.md` §3.6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StagePreset {
    /// T2-05：`segment` / `turn` / `step` / `game_end_summary` / `rewind` + `entities` 基础 8 字段。
    Stage2Core,
    /// T2-06：`header` / `segment` / `turn` / `step` / `entities`（全 14 字段）/ `opponent_hand` / `game_end_summary` / `rewind`。
    Stage2Entities,
    /// T2-07 起（阶段 2 退出口径）：README §4.1 全部面板减 §4.2 投影清单（再减阶段 3 已摘除项）。
    #[default]
    Stage2Full,
    /// 阶段 3 全摘口径（T3-01）：`2-full` 再把 6 项可摘除投影全部摘除，只剩 `queued_action_count`。
    /// 阶段 3 收尾前必然有 Diff，不进 `scripts/test.sh`、不进门禁。
    Stage3Full,
}

impl StagePreset {
    /// CLI 名称。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stage2Core => "2-core",
            Self::Stage2Entities => "2-entities",
            Self::Stage2Full => "2-full",
            Self::Stage3Full => "3-full",
        }
    }

    /// 解析 `--stage` 参数。
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "2-core" => Some(Self::Stage2Core),
            "2-entities" => Some(Self::Stage2Entities),
            "2-full" => Some(Self::Stage2Full),
            "3-full" => Some(Self::Stage3Full),
            _ => None,
        }
    }
}

impl fmt::Display for StagePreset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 引擎卡引用的 Oracle 写法：日志里的 `cardId` 原文；占位牌按 `record.rs` 的规范化口径写成
/// `CREATED_BY_<规范 JSON>`（旧版 base64 只在这里有对应物，引擎里没有）。
pub fn oracle_card_id(card: &EntityCardRef) -> String {
    match card {
        EntityCardRef::Fake(spec) => fake_card_id(spec),
        _ => card.log_id().unwrap_or_default().to_owned(),
    }
}

fn fake_card_id(spec: &FakeCardSpec) -> String {
    // `serde_json::Map` 默认按键名升序。
    let mut m = serde_json::Map::new();
    let original = hs_carddb::db().card(spec.original_card_id).card_id();
    m.insert("originalCardId".into(), original.as_str().into());
    if let Some(t) = spec.card_type {
        m.insert("type".into(), t.to_u32().into());
    }
    if let Some(r) = spec.rarity {
        m.insert("rarity".into(), format!("{r:?}").to_lowercase().into());
    }
    if let Some(c) = spec.cost {
        m.insert("cost".into(), c.into());
    }
    let tags: Vec<i64> = spec
        .tags()
        .iter()
        .flat_map(|&(t, v)| [i64::from(t.to_u32()), v])
        .collect();
    m.insert("tags".into(), tags.into());
    format!("CREATED_BY_{}", serde_json::Value::Object(m))
}

/// 所有受阶段 2 管理的顶级面板名。
pub const VALID_SECTIONS: &[&str] = &[
    "header",
    "segment",
    "turn",
    "step",
    "entities",
    "opponent_hand",
    "player_tracker",
    "opponent_tracker",
    "game_end_summary",
    "rewind",
];

/// 对账范围：`StagePreset` + 可选 `--sections` / `--fields` 收窄过滤。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiffScope {
    /// 口径预设。
    pub preset: StagePreset,
    /// 可选面板白名单（在 preset 基础上进一步收窄）。
    pub sections: Option<BTreeSet<String>>,
    /// 可选字段路径过滤（在 preset / sections 基础上进一步收窄，如 `turn`、`entities.zone`）。
    pub fields: Option<BTreeSet<String>>,
    /// `--unexclude` 临时摘除的投影（只认 [`stage3_panels`] 里的项，见 [`parse_unexclude`]）。
    pub unexcluded: BTreeSet<String>,
    /// `--related-layer`：两项关联卡投影摘除，且只比源卡属于该层的条目（T3-02 临时口径，T3-06 删除）。
    pub related_layer: Option<crate::related::RelatedLayer>,
}

impl DiffScope {
    /// 阶段 2 完整退出口径（`2-full` 且无收窄过滤）。
    pub fn full_phase2() -> Self {
        Self {
            preset: StagePreset::Stage2Full,
            sections: None,
            fields: None,
            unexcluded: BTreeSet::new(),
            related_layer: None,
        }
    }

    /// 是否完整阶段 2 退出口径；返回 `false` 时报告必须醒目标注「非完整口径」。
    pub fn is_full_phase2(&self) -> bool {
        self.preset == StagePreset::Stage2Full
            && self.sections.is_none()
            && self.fields.is_none()
            && self.unexcluded.is_empty()
            && self.related_layer.is_none()
    }

    /// 本口径下摘除（纳入对账）的阶段 3 投影：（`2-full` 时）[`PHASE3_UNEXCLUDED`] ∪ `--unexclude`
    /// ∪（`--related-layer` 时）两项关联卡投影；`3-full` 为全部 6 项。按 `PHASE2_EXCLUDED` 表内顺序返回。
    pub fn unexcluded_panels(&self) -> Vec<&'static str> {
        stage3_panels()
            .filter(|p| {
                self.preset == StagePreset::Stage3Full
                    || (self.preset == StagePreset::Stage2Full && PHASE3_UNEXCLUDED.contains(p))
                    || self.unexcluded.contains(*p)
                    || (self.related_layer.is_some() && crate::related::RELATED_PANELS.contains(p))
            })
            .collect()
    }

    /// 本口径下仍排除的投影 = `PHASE2_EXCLUDED` − [`DiffScope::unexcluded_panels`]（`queued_action_count` 恒在）。
    pub fn excluded_panels(&self) -> Vec<&'static str> {
        let un = self.unexcluded_panels();
        PHASE2_EXCLUDED
            .iter()
            .map(|&(p, _)| p)
            .filter(|p| !un.contains(p))
            .collect()
    }

    /// 某个已摘除的阶段 3 投影在当前 `--sections` / `--fields` 收窄下是否参与比对。
    pub fn compares_stage3_panel(&self, panel: &str) -> bool {
        let section = panel.split('.').next().unwrap_or(panel);
        if section == "opponent_tracker" {
            if !self.includes_section("opponent_tracker") {
                return false;
            }
        } else if let Some(secs) = &self.sections
            && !secs.contains(section)
        {
            return false;
        }
        self.matches_field_path(panel)
    }

    /// 计数器是否在对账范围内。
    pub fn compares_counters(&self) -> bool {
        self.compares_unexcluded(crate::counters::COUNTERS_PANEL)
    }

    /// 奥秘是否在对账范围内。
    pub fn compares_secrets(&self) -> bool {
        self.compares_unexcluded(crate::secrets::SECRETS_PANEL)
    }

    fn compares_unexcluded(&self, panel: &str) -> bool {
        self.unexcluded_panels().contains(&panel) && self.compares_stage3_panel(panel)
    }

    /// 当前口径下某个面板是否在比对范围内。
    pub fn includes_section(&self, section: &str) -> bool {
        let in_preset = match self.preset {
            StagePreset::Stage2Core => matches!(
                section,
                "segment" | "turn" | "step" | "entities" | "game_end_summary" | "rewind"
            ),
            StagePreset::Stage2Entities => matches!(
                section,
                "header"
                    | "segment"
                    | "turn"
                    | "step"
                    | "entities"
                    | "opponent_hand"
                    | "game_end_summary"
                    | "rewind"
            ),
            StagePreset::Stage2Full | StagePreset::Stage3Full => VALID_SECTIONS.contains(&section),
        };
        if !in_preset {
            return false;
        }
        if let Some(secs) = &self.sections
            && !secs.contains(section)
        {
            return false;
        }
        if let Some(fields) = &self.fields {
            return fields.iter().any(|f| {
                let norm = normalize_filter_pattern(f);
                norm == section || norm.starts_with(&format!("{section}."))
            });
        }
        true
    }

    /// `entities` 是否只比对 T2-05 的基础 8 个字段。
    pub fn entity_core_only(&self) -> bool {
        self.preset == StagePreset::Stage2Core
    }

    /// 检查具体差异路径（如 `entities[3].zone`、`header.build_number`）是否命中 `--fields` 过滤。
    pub fn matches_field_path(&self, path: &str) -> bool {
        let Some(fields) = &self.fields else {
            return true;
        };
        let norm_star = normalize_array_indices(path);
        let norm_strip = strip_array_indices(path);
        fields.iter().any(|raw| {
            let pat = normalize_filter_pattern(raw);
            norm_star == pat
                || norm_strip == pat
                || norm_star.starts_with(&format!("{pat}."))
                || norm_strip.starts_with(&format!("{pat}."))
                || norm_star.starts_with(&format!("{pat}["))
        })
    }

    /// 人类可读口径描述。
    pub fn describe(&self) -> String {
        let mut s = format!("stage={}", self.preset);
        if let Some(secs) = &self.sections {
            let list: Vec<&str> = secs.iter().map(String::as_str).collect();
            s.push_str(&format!(", sections={}", list.join(",")));
        }
        if let Some(fields) = &self.fields {
            let list: Vec<&str> = fields.iter().map(String::as_str).collect();
            s.push_str(&format!(", fields={}", list.join(",")));
        }
        if !self.unexcluded.is_empty() {
            let list: Vec<&str> = self.unexcluded.iter().map(String::as_str).collect();
            s.push_str(&format!(", unexclude={}", list.join(",")));
        }
        if let Some(l) = &self.related_layer {
            s.push_str(&format!(", related-layer={}", l.layer));
        }
        s
    }
}

/// 将路径里的 `[123]` 统一替换为 `[*]`（用于汇总与模式匹配）。
pub fn normalize_array_indices(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < bytes.len() && bytes[j] == b']' {
                out.push_str("[*]");
                i = j + 1;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn strip_array_indices(path: &str) -> String {
    normalize_array_indices(path).replace("[*]", "")
}

fn normalize_filter_pattern(raw: &str) -> String {
    normalize_array_indices(raw.trim()).replace("[*]", "")
}

/// 合成开局前的基线模式（`GoldenOracleExportTests.swift:421`：`spec.isPractice ? .adventure : .tournament`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineMode {
    /// 练习模式（`GT_VS_AI`）。
    Adventure,
    /// 构筑对战（天梯/休闲等）。
    Tournament,
}

/// 引擎检测并执行回溯后向对账器发出的事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RewindEvent {
    /// 所属分段号。
    pub segment: u32,
    /// 回溯起点 `BLOCK_START BlockType=PLAY` 的行号。
    pub play_line_no: u32,
    /// 触发回溯的行号。
    pub rewind_line_no: u32,
}

/// `ReplayEngine::push` 的返回结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PushOutcome {
    /// 处理本行前是否处于块内（`currentBlock != nil`）。
    pub in_block_before: bool,
    /// 处理本行后是否处于块内（`currentBlock != nil`）。
    pub in_block_after: bool,
    /// 若本行触发了 Rewind，返回已滚回后的事件。
    pub rewind: Option<RewindEvent>,
    /// 本行是否标志着对局完成（`STATE=COMPLETE`）。
    pub game_complete: bool,
}

/// 引擎只读投影视图（各 task 逐步扩展，阶段 3 面板留在此处扩展）。
pub trait OracleView {
    /// 投影 `header` 记录。
    fn project_header(&self, slug: &str, variant: Option<&str>) -> Cow<'_, OracleHeader>;
    /// 投影当前采样点状态（阶段 2 面板）。
    fn project_state(&self, segment: u32) -> Cow<'_, OracleState>;
    /// 投影局末总结。
    fn project_game_end_summary(&self, segment: u32, line_no: u32)
    -> Cow<'_, OracleGameEndSummary>;
    /// 首张可见手牌出现后推导出的我方 `PlayerId`，供 78 局身份硬断言（README 退出标准 4）。
    fn hand_inferred_player_id(&self) -> Option<PlayerId>;
    /// 检测已绑定卡组是否与对局中观测到的牌库初始卡牌不符
    /// （逐条对齐 `GoldenOracleExportTests.swift:645-668` `deckMismatch(_:)`）。
    ///
    /// 若不符，返回原因字符串（如 `"not in the bound deck: SC_000"`），驱动层将按
    /// `GoldenOracleExportTests.swift:1182-1190` 作废第一遍暂存采样与差异、从干净状态去掉卡组重跑第二遍；
    /// 返回 `None` 表示相符或未绑定卡组。`EchoEngine` / `NullEngine` 替身无实体状态，恒返回 `None`；
    /// 真引擎自 T2-05 起实现本方法。
    fn deck_mismatch(&self) -> Option<String>;
}

/// 驱动与引擎之间的唯一接口（`T2-04.md` §3.2）。
///
/// 生命周期钩子调用顺序严格对齐 `GoldenOracleExportTests.swift:547-570`：
/// 先在 `createIndex` 处 `reset` + `bind_deck`，再逐行 `push`，到首条块外 `BLOCK_START` 前
/// 才调 `on_synthetic_game_start` / `on_synthetic_reconnect` + `apply_match_info`。
pub trait ReplayEngine {
    /// `Gameplay.Start` 或合成开局/重连前的重置（`synthetic_reconnect_resets`）。
    fn reset(&mut self);
    /// 绑定当前对局套牌（`None` 表示未绑定或 `nodeck` 变体）。
    fn bind_deck(&mut self, deck: Option<&BoundDeck>);
    /// segment 0 且无真实 `LoadingScreen.log` 时的合成开局。
    fn on_synthetic_game_start(&mut self, baseline: BaselineMode, time: LogTime);
    /// `segment > 0` 且无真实 `LoadingScreen.log` 时的合成重连。
    fn on_synthetic_reconnect(&mut self, time: LogTime);
    /// 注入由日志玩家名补齐的 `MatchInfo`（`match_info_from_log_player_names`）。
    fn apply_match_info(&mut self, info: &MatchInfo);
    /// 当前是否处于块内（对应旧版 `powerGameStateParser.currentBlock != nil`）。
    fn in_block(&self) -> bool;
    /// 喂入一条归并时间轴行。
    fn push(&mut self, line: &TimelineLine<'_>) -> PushOutcome;
    /// 对应 `OfflineReplay.drainDeferredChecks()`：每次采样前、`COMPLETE` 后各调一次。
    fn drain_deferred(&mut self);
    /// 返回状态投影视图。
    fn view(&self) -> &dyn OracleView;
    /// 这一行是否属于已回溯的 Rewind 触发块尾巴（引擎会跳过它）。
    ///
    /// 对应旧版 `LogReaderManager.isRewound` 跳过的行：驱动对这些行既不采样也不计块外行数。
    /// 尾巴里的 `CREATE_GAME`（新对局 / 重连）不算尾巴。替身不跳行，沿用默认 `false`。
    fn skips_rewound_tail_line(&self, _line: &TimelineLine<'_>) -> bool {
        false
    }
}

/// 替身专用接口（T2-05 起从 [`ReplayEngine`] 迁出）：只有测试替身能感知采样点。
///
/// 真引擎（`hs-engine` 适配器）只实现 [`ReplayEngine`]，驱动经 [`EngineRef::Real`] 调用时
/// 根本不会发出采样钩子，类型上杜绝真引擎依赖采样语义。
pub trait StandInEngine: ReplayEngine {
    /// 驱动在每个采样点（排空延迟检查之前）通知替身，默认空实现。
    fn on_sample_point(&mut self, _segment: u32, _line_no: u32, _kind: SampleKind) {}
}

/// 驱动持有的引擎引用：真引擎与替身分两条路，只有替身收到采样钩子。
#[derive(Debug)]
pub enum EngineRef<'e> {
    /// 真引擎。
    Real(&'e mut dyn ReplayEngine),
    /// 测试替身。
    StandIn(&'e mut dyn StandInEngine),
}

impl std::fmt::Debug for dyn ReplayEngine + '_ {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("dyn ReplayEngine")
    }
}

impl std::fmt::Debug for dyn StandInEngine + '_ {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("dyn StandInEngine")
    }
}

/// 能交给驱动的引擎：声明自己是真引擎还是替身。
pub trait AsEngineRef {
    /// 取驱动用的引用。
    fn engine_ref(&mut self) -> EngineRef<'_>;
}

impl EngineRef<'_> {
    fn base(&mut self) -> &mut dyn ReplayEngine {
        match self {
            Self::Real(e) => &mut **e,
            Self::StandIn(e) => &mut **e,
        }
    }

    fn base_ref(&self) -> &dyn ReplayEngine {
        match self {
            Self::Real(e) => &**e,
            Self::StandIn(e) => &**e,
        }
    }

    /// 采样钩子：只转给替身，真引擎什么也收不到。
    pub fn on_sample_point(&mut self, segment: u32, line_no: u32, kind: SampleKind) {
        if let Self::StandIn(e) = self {
            e.on_sample_point(segment, line_no, kind);
        }
    }
}

impl ReplayEngine for EngineRef<'_> {
    fn reset(&mut self) {
        self.base().reset();
    }

    fn bind_deck(&mut self, deck: Option<&BoundDeck>) {
        self.base().bind_deck(deck);
    }

    fn on_synthetic_game_start(&mut self, baseline: BaselineMode, time: LogTime) {
        self.base().on_synthetic_game_start(baseline, time);
    }

    fn on_synthetic_reconnect(&mut self, time: LogTime) {
        self.base().on_synthetic_reconnect(time);
    }

    fn apply_match_info(&mut self, info: &MatchInfo) {
        self.base().apply_match_info(info);
    }

    fn in_block(&self) -> bool {
        self.base_ref().in_block()
    }

    fn push(&mut self, line: &TimelineLine<'_>) -> PushOutcome {
        self.base().push(line)
    }

    fn drain_deferred(&mut self) {
        self.base().drain_deferred();
    }

    fn view(&self) -> &dyn OracleView {
        self.base_ref().view()
    }

    fn skips_rewound_tail_line(&self, line: &TimelineLine<'_>) -> bool {
        self.base_ref().skips_rewound_tail_line(line)
    }
}

/// 供 `EchoEngine` / `NullEngine` 共用的轻量块深度 + Rewind 追踪器。
#[derive(Debug, Clone)]
struct BlockRewindTracker {
    block_depth: usize,
    play_depths: Vec<(u32, usize)>,
    rewinds: Vec<OracleRewind>,
    next_rewind: usize,
}

impl BlockRewindTracker {
    fn new(rewinds: Vec<OracleRewind>) -> Self {
        Self {
            block_depth: 0,
            play_depths: Vec::new(),
            rewinds,
            next_rewind: 0,
        }
    }

    fn reset(&mut self) {
        // 对齐旧版：Game.reset() 不清空 powerGameStateParser.currentBlock；
        // 只有 PowerTaskList 的 CREATE_GAME（PowerGameStateParser.swift:1614）才重置块栈。
    }

    fn in_block(&self) -> bool {
        self.block_depth > 0
    }

    fn push(&mut self, line: &TimelineLine<'_>) -> PushOutcome {
        let in_block_before = self.block_depth > 0;
        let line_no = line.at().line_no;

        if is_power_task_list(line) {
            if is_play_block_start(line) {
                self.play_depths.push((line_no, self.block_depth));
            }
            // 检查是否命中当前预期的 rewind 行（仅 Power.log 行）。
            if let Some(&rw) = self.rewinds.get(self.next_rewind)
                && line_no == rw.rewind_line_no
            {
                self.next_rewind += 1;
                if let Some(pos) = self
                    .play_depths
                    .iter()
                    .rposition(|&(pl, _)| pl == rw.play_line_no)
                {
                    self.block_depth = self.play_depths[pos].1;
                    self.play_depths.truncate(pos);
                } else {
                    self.block_depth = 0;
                }
                return PushOutcome {
                    in_block_before,
                    in_block_after: self.block_depth > 0,
                    rewind: Some(RewindEvent {
                        segment: rw.segment,
                        play_line_no: rw.play_line_no,
                        rewind_line_no: rw.rewind_line_no,
                    }),
                    game_complete: false,
                };
            }

            if is_block_start(line) {
                self.block_depth += 1;
            } else if is_ptl_create_game(line) {
                // 对齐 PowerGameStateParser.swift:1614-1615：CREATE_GAME 重置 currentBlock。
                self.block_depth = 0;
            } else if is_block_end(line) {
                self.block_depth = self.block_depth.saturating_sub(1);
            }
        } else if matches!(line, TimelineLine::Power(_)) {
            // Rewind 触发行也可能是 GameState.* 行，同样检测。
            if let Some(&rw) = self.rewinds.get(self.next_rewind)
                && line_no == rw.rewind_line_no
            {
                self.next_rewind += 1;
                if let Some(pos) = self
                    .play_depths
                    .iter()
                    .rposition(|&(pl, _)| pl == rw.play_line_no)
                {
                    self.block_depth = self.play_depths[pos].1;
                    self.play_depths.truncate(pos);
                } else {
                    self.block_depth = 0;
                }
                return PushOutcome {
                    in_block_before,
                    in_block_after: self.block_depth > 0,
                    rewind: Some(RewindEvent {
                        segment: rw.segment,
                        play_line_no: rw.play_line_no,
                        rewind_line_no: rw.rewind_line_no,
                    }),
                    game_complete: false,
                };
            }
        }

        PushOutcome {
            in_block_before,
            in_block_after: self.block_depth > 0,
            rewind: None,
            game_complete: is_complete(line),
        }
    }
}

/// 替身 1：回放 Oracle 自身记录（验证解析、投影、对齐、比较整条链路应 78 份 0 Diff）。
///
/// 独立维护自身对 Oracle 记录的只读游标与 `PLAY` 检查点，不共享对齐器内部状态。
#[derive(Debug)]
pub struct EchoEngine<'a> {
    oracle: &'a OracleGame,
    tracker: BlockRewindTracker,
    cursor: usize,
    last_state_idx: Option<usize>,
    active_state_idx: Option<usize>,
    play_checkpoints: Vec<(u32, usize, Option<usize>)>,
    empty_state: OracleState,
    empty_summary: OracleGameEndSummary,
}

impl<'a> EchoEngine<'a> {
    /// 构造指向一份已解析 Oracle 对局的回放替身。
    pub fn new(oracle: &'a OracleGame) -> Self {
        let rewinds: Vec<OracleRewind> = oracle
            .records
            .iter()
            .filter_map(|r| match r {
                OracleRecord::Rewind(rw) => Some(*rw),
                _ => None,
            })
            .collect();
        Self {
            oracle,
            tracker: BlockRewindTracker::new(rewinds),
            cursor: 0,
            last_state_idx: None,
            active_state_idx: None,
            play_checkpoints: Vec::new(),
            empty_state: OracleState::default(),
            empty_summary: OracleGameEndSummary::default(),
        }
    }

    fn summary_at(&self, segment: u32, line_no: u32) -> Option<&'a OracleGameEndSummary> {
        self.oracle.records.iter().find_map(|r| match r {
            OracleRecord::GameEndSummary(s) if s.segment == segment && s.line_no == line_no => {
                Some(s)
            }
            _ => None,
        })
    }
}

impl OracleView for EchoEngine<'_> {
    fn project_header(&self, _slug: &str, _variant: Option<&str>) -> Cow<'_, OracleHeader> {
        Cow::Borrowed(&self.oracle.header)
    }

    fn project_state(&self, _segment: u32) -> Cow<'_, OracleState> {
        if let Some(idx) = self.active_state_idx
            && let Some(OracleRecord::State { state, .. }) = self.oracle.records.get(idx)
        {
            return Cow::Borrowed(state);
        }
        Cow::Borrowed(&self.empty_state)
    }

    fn project_game_end_summary(
        &self,
        segment: u32,
        line_no: u32,
    ) -> Cow<'_, OracleGameEndSummary> {
        if let Some(s) = self.summary_at(segment, line_no) {
            return Cow::Borrowed(s);
        }
        Cow::Borrowed(&self.empty_summary)
    }

    fn hand_inferred_player_id(&self) -> Option<PlayerId> {
        u8::try_from(self.oracle.header.player_id)
            .ok()
            .filter(|&id| id > 0)
            .map(PlayerId)
    }

    fn deck_mismatch(&self) -> Option<String> {
        None
    }
}

impl ReplayEngine for EchoEngine<'_> {
    fn reset(&mut self) {
        self.tracker.reset();
    }

    fn bind_deck(&mut self, _deck: Option<&BoundDeck>) {}

    fn on_synthetic_game_start(&mut self, _baseline: BaselineMode, _time: LogTime) {}

    fn on_synthetic_reconnect(&mut self, _time: LogTime) {}

    fn apply_match_info(&mut self, _info: &MatchInfo) {}

    fn in_block(&self) -> bool {
        self.tracker.in_block()
    }

    fn push(&mut self, line: &TimelineLine<'_>) -> PushOutcome {
        self.push_line(line)
    }

    fn drain_deferred(&mut self) {}

    fn view(&self) -> &dyn OracleView {
        self
    }
}

impl StandInEngine for EchoEngine<'_> {
    fn on_sample_point(&mut self, segment: u32, line_no: u32, kind: SampleKind) {
        if let Some(OracleRecord::State { meta, .. }) = self.oracle.records.get(self.cursor)
            && meta.segment == segment
            && meta.line_no == line_no
            && meta.kind == kind
        {
            self.last_state_idx = Some(self.cursor);
            self.active_state_idx = Some(self.cursor);
            self.cursor += 1;
            return;
        }
        // 非强制点被去重（或正处于待回溯的暂存区间内）：回放最近一条已写盘状态。
        self.active_state_idx = self.last_state_idx;
    }
}

impl AsEngineRef for EchoEngine<'_> {
    fn engine_ref(&mut self) -> EngineRef<'_> {
        EngineRef::StandIn(self)
    }
}

impl EchoEngine<'_> {
    fn push_line(&mut self, line: &TimelineLine<'_>) -> PushOutcome {
        if is_play_block_start(line) {
            // 若采样钩子在本行已触发，此处注意：driver 会在 `on_sample_point` 前先通知检查点，
            // 但 EchoEngine 自己记的检查点在 `push` 时仍可按 line_no 回滚到上一个未越过 play_line_no 的位置。
            // 实际上我们直接按 `line_no` 重放至 `<= play_line_no` 之前的状态更稳妥。
            self.play_checkpoints
                .push((line.at().line_no, self.cursor, self.last_state_idx));
        }
        let outcome = self.tracker.push(line);
        if let Some(rw) = outcome.rewind {
            // 滚回 play_line_no 之前：退回 cursor 到对应的 Rewind 记录位置并消费该 Rewind 标记。
            if let Some(rw_idx) = self.oracle.records.iter().position(|r| {
                matches!(
                    r,
                    OracleRecord::Rewind(o)
                        if o.segment == rw.segment
                            && o.play_line_no == rw.play_line_no
                            && o.rewind_line_no == rw.rewind_line_no
                )
            }) {
                self.cursor = rw_idx + 1;
                self.last_state_idx = self.oracle.records[..rw_idx]
                    .iter()
                    .rposition(|r| matches!(r, OracleRecord::State { .. }));
                self.active_state_idx = self.last_state_idx;
            }
            self.play_checkpoints
                .retain(|&(pl, _, _)| pl < rw.play_line_no);
        }
        outcome
    }
}

/// 替身 2：空引擎（所有面板输出空/默认值，用于验证字段 diff、报告格式与汇总表不 panic）。
#[derive(Debug)]
pub struct NullEngine {
    tracker: BlockRewindTracker,
    empty_header: OracleHeader,
    empty_state: OracleState,
    empty_summary: OracleGameEndSummary,
}

impl NullEngine {
    /// 构造空引擎；传入 Oracle 的 rewind 列表以保持采样点对齐，从而测试全部字段 diff 路径。
    pub fn new(rewinds: Vec<OracleRewind>) -> Self {
        Self {
            tracker: BlockRewindTracker::new(rewinds),
            empty_header: OracleHeader {
                schema_version: "1.0".to_owned(),
                game_type: "GT_UNKNOWN".to_owned(),
                format_type: "FT_UNKNOWN".to_owned(),
                ..OracleHeader::default()
            },
            empty_state: OracleState {
                step: "INVALID".to_owned(),
                player_tracker: crate::record::OraclePlayerTracker {
                    mode: "flat".to_owned(),
                    ..Default::default()
                },
                ..OracleState::default()
            },
            empty_summary: OracleGameEndSummary {
                result: "NONE".to_owned(),
                ..OracleGameEndSummary::default()
            },
        }
    }
}

impl OracleView for NullEngine {
    fn project_header(&self, slug: &str, variant: Option<&str>) -> Cow<'_, OracleHeader> {
        let mut h = self.empty_header.clone();
        h.slug = slug.to_owned();
        h.variant = variant.map(str::to_owned);
        Cow::Owned(h)
    }

    fn project_state(&self, segment: u32) -> Cow<'_, OracleState> {
        let mut s = self.empty_state.clone();
        s.segment = segment;
        Cow::Owned(s)
    }

    fn project_game_end_summary(
        &self,
        segment: u32,
        line_no: u32,
    ) -> Cow<'_, OracleGameEndSummary> {
        let mut s = self.empty_summary.clone();
        s.segment = segment;
        s.line_no = line_no;
        Cow::Owned(s)
    }

    fn hand_inferred_player_id(&self) -> Option<PlayerId> {
        None
    }

    fn deck_mismatch(&self) -> Option<String> {
        None
    }
}

impl ReplayEngine for NullEngine {
    fn reset(&mut self) {
        self.tracker.reset();
    }

    fn bind_deck(&mut self, _deck: Option<&BoundDeck>) {}

    fn on_synthetic_game_start(&mut self, _baseline: BaselineMode, _time: LogTime) {}

    fn on_synthetic_reconnect(&mut self, _time: LogTime) {}

    fn apply_match_info(&mut self, _info: &MatchInfo) {}

    fn in_block(&self) -> bool {
        self.tracker.in_block()
    }

    fn push(&mut self, line: &TimelineLine<'_>) -> PushOutcome {
        self.tracker.push(line)
    }

    fn drain_deferred(&mut self) {}

    fn view(&self) -> &dyn OracleView {
        self
    }
}

impl StandInEngine for NullEngine {}

impl AsEngineRef for NullEngine {
    fn engine_ref(&mut self) -> EngineRef<'_> {
        EngineRef::StandIn(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::find_repo_root;

    /// 单测硬断言：`PHASE2_EXCLUDED` 与 `docs/rewrite/stage2/README.md` §4.2 表格完全一致。
    #[test]
    fn phase2_excluded_matches_readme_section_4_2() {
        let repo = find_repo_root().expect("仓库根");
        let readme = std::fs::read_to_string(repo.join("docs/rewrite/stage2/README.md"))
            .expect("读取 stage2/README.md");

        let mut in_section = false;
        let mut readme_paths = BTreeSet::new();
        for line in readme.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("### 4.2 ") {
                in_section = true;
                continue;
            }
            if in_section && trimmed.starts_with("### ") {
                break;
            }
            if !in_section || !trimmed.starts_with('|') {
                continue;
            }
            let cells: Vec<&str> = trimmed.split('|').map(str::trim).collect();
            // 表格行：["", "`path`...", "理由", "摘除时机", ""]
            if cells.len() < 4 {
                continue;
            }
            let first = cells[1];
            if first == "路径" || first.starts_with("---") {
                continue;
            }
            // 提取反引号内的路径名（如 `` `related_cards`（顶层） `` -> `related_cards`）。
            if let Some(start) = first.find('`')
                && let Some(end) = first[start + 1..].find('`')
            {
                let path = &first[start + 1..start + 1 + end];
                readme_paths.insert(path.to_owned());
            }
        }

        let code_paths: BTreeSet<String> = PHASE2_EXCLUDED
            .iter()
            .map(|(p, _)| (*p).to_owned())
            .collect();
        assert_eq!(
            PHASE2_EXCLUDED.len(),
            code_paths.len(),
            "PHASE2_EXCLUDED 存在重复路径"
        );
        assert_eq!(
            code_paths, readme_paths,
            "PHASE2_EXCLUDED 与 docs/rewrite/stage2/README.md §4.2 表格不一致"
        );
        for (path, reason) in PHASE2_EXCLUDED {
            assert!(!reason.trim().is_empty(), "{path} 缺少排除理由");
        }
    }

    #[test]
    fn scope_presets_and_filters() {
        let full = DiffScope::full_phase2();
        assert!(full.is_full_phase2());
        assert!(full.includes_section("player_tracker"));
        assert!(full.includes_section("opponent_tracker"));

        let core = DiffScope {
            preset: StagePreset::Stage2Core,
            ..DiffScope::default()
        };
        assert!(!core.is_full_phase2());
        assert!(core.entity_core_only());
        assert!(core.includes_section("entities"));
        assert!(core.includes_section("turn"));
        assert!(!core.includes_section("header"));
        assert!(!core.includes_section("opponent_hand"));
        assert!(!core.includes_section("player_tracker"));

        let entities = DiffScope {
            preset: StagePreset::Stage2Entities,
            ..DiffScope::default()
        };
        assert!(entities.includes_section("header"));
        assert!(entities.includes_section("opponent_hand"));
        assert!(!entities.includes_section("player_tracker"));

        let narrowed = DiffScope {
            preset: StagePreset::Stage2Full,
            fields: Some(BTreeSet::from(["entities.zone".to_owned()])),
            ..DiffScope::default()
        };
        assert!(!narrowed.is_full_phase2());
        assert!(narrowed.includes_section("entities"));
        assert!(!narrowed.includes_section("turn"));
        assert!(narrowed.matches_field_path("entities[5].zone"));
        assert!(!narrowed.matches_field_path("entities[5].zone_pos"));
    }

    #[test]
    fn stage3_unexclude_switches() {
        // 默认口径摘除了 counters（T3-03）与 secrets（T3-04），其余仍按 PHASE2_EXCLUDED 排除。
        assert_eq!(PHASE3_UNEXCLUDED, ["secrets", "counters"]);
        let default = DiffScope::full_phase2();
        assert_eq!(default.unexcluded_panels(), vec!["secrets", "counters"]);
        assert!(default.compares_counters() && default.compares_secrets());
        assert_eq!(
            default.excluded_panels(),
            PHASE2_EXCLUDED
                .iter()
                .map(|&(p, _)| p)
                .filter(|&p| p != "counters" && p != "secrets")
                .collect::<Vec<_>>()
        );
        // 更窄的阶段 2 口径不带阶段 3 投影。
        for preset in [StagePreset::Stage2Core, StagePreset::Stage2Entities] {
            let scope = DiffScope {
                preset,
                ..DiffScope::default()
            };
            assert!(scope.unexcluded_panels().is_empty());
        }
        assert_eq!(default.describe(), "stage=2-full");

        // 6 项可摘除，queued_action_count 拒绝，未知名拒绝。
        assert_eq!(stage3_panels().count(), 6);
        assert_eq!(parse_unexclude("secrets"), Ok("secrets"));
        assert_eq!(
            parse_unexclude("opponent_tracker.related_cards"),
            Ok("opponent_tracker.related_cards")
        );
        assert!(parse_unexclude("queued_action_count").is_err());
        assert!(parse_unexclude("entities").is_err());

        let effects = DiffScope {
            unexcluded: BTreeSet::from(["active_effects".to_owned()]),
            ..DiffScope::full_phase2()
        };
        assert!(!effects.is_full_phase2());
        assert_eq!(
            effects.unexcluded_panels(),
            vec!["secrets", "counters", "active_effects"]
        );
        assert!(!effects.excluded_panels().contains(&"active_effects"));
        assert!(effects.excluded_panels().contains(&"queued_action_count"));
        assert!(effects.compares_stage3_panel("active_effects"));
        assert_eq!(effects.describe(), "stage=2-full, unexclude=active_effects");

        let full3 = DiffScope {
            preset: StagePreset::Stage3Full,
            ..DiffScope::default()
        };
        assert!(!full3.is_full_phase2());
        assert_eq!(full3.excluded_panels(), vec![PERMANENTLY_EXCLUDED]);
        assert_eq!(full3.unexcluded_panels().len(), 6);
        assert!(full3.includes_section("player_tracker"));
        assert_eq!(StagePreset::parse("3-full"), Some(StagePreset::Stage3Full));
        assert_eq!(full3.describe(), "stage=3-full");

        // 收窄过滤同样作用于阶段 3 面板。
        let narrowed = DiffScope {
            preset: StagePreset::Stage3Full,
            fields: Some(BTreeSet::from(["entities.zone".to_owned()])),
            ..DiffScope::default()
        };
        assert!(!narrowed.compares_stage3_panel("secrets"));
        assert!(!narrowed.compares_stage3_panel("opponent_tracker.related_cards"));
        let only_counters = DiffScope {
            preset: StagePreset::Stage3Full,
            sections: Some(BTreeSet::from(["counters".to_owned()])),
            ..DiffScope::default()
        };
        assert!(only_counters.compares_stage3_panel("counters"));
        assert!(!only_counters.compares_stage3_panel("secrets"));
        assert!(!only_counters.compares_stage3_panel("opponent_tracker.related_cards"));
    }
}
