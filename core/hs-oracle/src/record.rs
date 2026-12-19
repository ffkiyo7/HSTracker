//! Oracle JSONL 记录的 typed 反序列化、流式跳过未迁面板，以及 `CREATED_BY_` 规范化。
//!
//! 关键性能约定：
//! - 顶层不使用 `#[serde(tag = "kind")]`（那会把整行先缓冲成 `serde` 内部 `Content`），
//!   而是用扁平 `RawRecord` 配合 `serde::de::IgnoredAny` 流式跳过 `counters` / `secrets` /
//!   `active_effects` / `highlights` / `related_cards` / `queued_action_count`；
//! - `OracleOpponentTracker` 同样用 `IgnoredAny` 跳过 `related_cards`。

use std::borrow::Cow;
use std::fmt;

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::OracleError;
use crate::counters::{COUNTERS_PANEL, OracleCounters};
use crate::secrets::{OracleSecrets, SECRETS_PANEL};

/// 状态快照采样点种类（与 `GoldenOracleExportTests.swift` `runPass` 完全对应）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleKind {
    /// 本分段第一条块外 `BLOCK_START` 之前（强制）。
    Setup,
    /// 块外 `BLOCK_START` 之前，且自上次采样以来处理过块外非 `BLOCK_START` 行（可去重）。
    OutOfBlock,
    /// 处理完一行后块深度从非 0 变为 0（可去重）。
    BlockEnd,
    /// 下一分段 `boundaryIndex` 之前（强制）。
    SegmentEnd,
    /// 处理 `STATE=COMPLETE` 行之前，不要求块外（强制）。
    GameEndState,
    /// 截断局最后一行之后（强制）。
    Eof,
}

impl SampleKind {
    /// JSONL 中的 `kind` 字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::OutOfBlock => "out_of_block",
            Self::BlockEnd => "block_end",
            Self::SegmentEnd => "segment_end",
            Self::GameEndState => "game_end_state",
            Self::Eof => "eof",
        }
    }

    /// 从 JSONL 字符串解析。
    pub fn from_kind_str(s: &str) -> Option<Self> {
        match s {
            "setup" => Some(Self::Setup),
            "out_of_block" => Some(Self::OutOfBlock),
            "block_end" => Some(Self::BlockEnd),
            "segment_end" => Some(Self::SegmentEnd),
            "game_end_state" => Some(Self::GameEndState),
            "eof" => Some(Self::Eof),
            _ => None,
        }
    }

    /// 是否强制采样点（不去重，Oracle 中必有对应记录）。
    pub const fn is_forced(self) -> bool {
        matches!(
            self,
            Self::Setup | Self::SegmentEnd | Self::GameEndState | Self::Eof
        )
    }
}

impl fmt::Display for SampleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 显式放行并流式跳过投影清单中已排除字段的零大小占位类型（零堆分配）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct IgnoredField;

impl<'de> Deserialize<'de> for IgnoredField {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let _ = IgnoredAny::deserialize(deserializer)?;
        Ok(Self)
    }
}

/// 卡组中的单条卡（`header.player_deck`）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleDeckCard {
    /// `card_id`。
    pub card_id: String,
    /// 张数。
    pub count: i64,
}

/// 卡组中的单条备牌组（`header.player_deck.sideboards`）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleDeckSideboard {
    /// 主人 `card_id`。
    pub owner_card_id: String,
    /// 备牌卡表。
    pub cards: Vec<OracleDeckCard>,
}

/// `header.player_deck` 的规范结构（对应 `OracleDecks.makePlainDeck`）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OraclePlainDeck {
    /// 职业名（小写，如 `"rogue"`）。
    pub player_class: String,
    /// 按 `card_id` 升序排列的主卡表。
    pub cards: Vec<OracleDeckCard>,
    /// 按 `owner_card_id` 升序排列的备牌表。
    pub sideboards: Vec<OracleDeckSideboard>,
}

/// `kind = "header"` 记录。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleHeader {
    /// schema 版本（`"1.0"`）。
    pub schema_version: String,
    /// 对局 slug。
    pub slug: String,
    /// 客户端 build。
    pub build_number: i64,
    /// 对局类型（如 `"GT_RANKED"`）。
    pub game_type: String,
    /// 赛制（如 `"FT_WILD"`）。
    pub format_type: String,
    /// 我方 PlayerID。
    pub player_id: i64,
    /// 对手 PlayerID。
    pub opponent_id: i64,
    /// 是否绑定卡组。
    pub deck_bound: bool,
    /// 变体名（`None` 或 `Some("nodeck")`）。
    pub variant: Option<String>,
    /// 绑定卡组明文结构（未绑定为 `None`）。
    pub player_deck: Option<OraclePlainDeck>,
}

/// `extra_info` 附加信息（`GoldenOracleSerializer.swift:195-206`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OracleExtraInfo {
    /// 伊辛迪奥斯计数。
    Incindius {
        /// 打出回合。
        turn_played: i64,
        /// 计数。
        counter: i64,
    },
    /// 拼装牌两半（0 表示自身那一半）。
    Assembled {
        /// 第一半 dbfId。
        first_half_dbf_id: i64,
        /// 第二半 dbfId。
        second_half_dbf_id: i64,
    },
    /// 其他兜底类型。
    Other {
        /// 类型名。
        kind: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawExtraInfo {
    kind: String,
    #[serde(default)]
    turn_played: Option<i64>,
    #[serde(default)]
    counter: Option<i64>,
    #[serde(default)]
    first_half_dbf_id: Option<i64>,
    #[serde(default)]
    second_half_dbf_id: Option<i64>,
}

impl<'de> Deserialize<'de> for OracleExtraInfo {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawExtraInfo::deserialize(deserializer)?;
        match raw.kind.as_str() {
            "incindius" => Ok(Self::Incindius {
                turn_played: raw.turn_played.unwrap_or(0),
                counter: raw.counter.unwrap_or(0),
            }),
            "assembled" => Ok(Self::Assembled {
                first_half_dbf_id: raw.first_half_dbf_id.unwrap_or(0),
                second_half_dbf_id: raw.second_half_dbf_id.unwrap_or(0),
            }),
            _ => Ok(Self::Other { kind: raw.kind }),
        }
    }
}

impl Serialize for OracleExtraInfo {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match self {
            Self::Incindius {
                turn_played,
                counter,
            } => {
                let mut m = serializer.serialize_map(Some(3))?;
                m.serialize_entry("counter", counter)?;
                m.serialize_entry("kind", "incindius")?;
                m.serialize_entry("turn_played", turn_played)?;
                m.end()
            }
            Self::Assembled {
                first_half_dbf_id,
                second_half_dbf_id,
            } => {
                let mut m = serializer.serialize_map(Some(3))?;
                m.serialize_entry("first_half_dbf_id", first_half_dbf_id)?;
                m.serialize_entry("kind", "assembled")?;
                m.serialize_entry("second_half_dbf_id", second_half_dbf_id)?;
                m.end()
            }
            Self::Other { kind } => {
                let mut m = serializer.serialize_map(Some(1))?;
                m.serialize_entry("kind", kind)?;
                m.end()
            }
        }
    }
}

/// 实体快照（全部 14 个字段）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleEntity {
    /// 实体 id。
    pub id: i64,
    /// `card_id`（规范化后）。
    pub card_id: String,
    /// `latest_card_id`（规范化后）。
    pub latest_card_id: String,
    /// 当前区域名（如 `"DECK"`）。
    pub zone: String,
    /// 区域内位置。
    pub zone_pos: i64,
    /// 当前控制者。
    pub controller: i64,
    /// 初始区域（可能为 `null`）。
    pub original_zone: Option<String>,
    /// 初始控制者。
    pub original_controller: i64,
    /// 是否为衍生卡。
    pub created: bool,
    /// 是否被洗入牌库。
    pub was_shuffled_into_deck: bool,
    /// 开局是否置入 `SETASIDE`（备牌等）。
    pub was_set_aside_at_setup: bool,
    /// 是否隐藏。
    pub hidden: bool,
    /// 是否被弃掉。
    pub discarded: bool,
    /// 同名卡分行附加信息。
    pub extra_info: Option<OracleExtraInfo>,
}

/// 卡条单行（10 字段）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleCardRow {
    /// 规范化 `card_id`。
    pub card_id: String,
    /// 数量。
    pub count: i64,
    /// 费用。
    pub cost: i64,
    /// 是否衍生。
    pub is_created: bool,
    /// `"none"` / `"graveyard"` / `"burned"`。
    pub zone_status: String,
    /// 是否被弃掉。
    pub was_discarded: bool,
    /// 是否在手牌高亮。
    pub highlight_in_hand: bool,
    /// 是否拼点揭示。
    pub jousted: bool,
    /// 附加信息。
    pub extra_info: Option<OracleExtraInfo>,
    /// 卡名后缀。
    pub suffix: Option<String>,
}

/// 牌库顶/底位置行（比 [`OracleCardRow`] 多 `deck_list_index`；不写 `flatten` 以保流式性能）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OraclePositionalCardRow {
    /// 规范化 `card_id`。
    pub card_id: String,
    /// 数量。
    pub count: i64,
    /// 费用。
    pub cost: i64,
    /// 是否衍生。
    pub is_created: bool,
    /// `"none"` / `"graveyard"` / `"burned"`。
    pub zone_status: String,
    /// 是否被弃掉。
    pub was_discarded: bool,
    /// 是否在手牌高亮。
    pub highlight_in_hand: bool,
    /// 是否拼点揭示。
    pub jousted: bool,
    /// 附加信息。
    pub extra_info: Option<OracleExtraInfo>,
    /// 卡名后缀。
    pub suffix: Option<String>,
    /// 牌库位置序号。
    pub deck_list_index: i64,
}

/// 分区卡条分组。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleCardZoneGroups {
    /// 牌库区。
    pub deck: Vec<OracleCardRow>,
    /// 手牌区。
    pub hand: Vec<OracleCardRow>,
    /// 已打出区。
    pub played: Vec<OracleCardRow>,
}

/// 记牌器备牌组。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleSideboard {
    /// 主人 `card_id`。
    pub owner_card_id: String,
    /// 备牌行。
    pub cards: Vec<OracleCardRow>,
}

/// 记牌器计数摘要。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleTrackerCounts {
    /// 牌库剩余张数。
    pub deck: i64,
    /// 手牌张数。
    pub hand: i64,
    /// 是否有幸运币。
    pub has_coin: bool,
    /// 对局是否已开始。
    pub game_started: bool,
}

/// 我方记牌器面板。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OraclePlayerTracker {
    /// `"zone_groups"` 或 `"flat"`。
    pub mode: String,
    /// 分区模式分组（`flat` 时为 `None`）。
    pub groups: Option<OracleCardZoneGroups>,
    /// 平铺行列表。
    pub cards: Vec<OracleCardRow>,
    /// 牌库顶已知卡。
    pub top: Vec<OraclePositionalCardRow>,
    /// 牌库底已知卡。
    pub bottom: Vec<OraclePositionalCardRow>,
    /// 备牌组。
    pub sideboards: Vec<OracleSideboard>,
    /// 高弗雷的监控关联行。
    pub godfrey_cards: Vec<OracleCardRow>,
    /// 计数摘要。
    pub counts: OracleTrackerCounts,
}

/// 对手记牌器面板（`related_cards` 属阶段 3，反序列化时经显式 `IgnoredAny` 字段流式跳过）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleOpponentTracker {
    /// 平铺行列表。
    pub cards: Vec<OracleCardRow>,
    /// 分区模式分组。
    pub groups: Option<OracleCardZoneGroups>,
    /// 构筑下恒为 `[]`。
    pub package_cards: Vec<OracleCardRow>,
    /// 构筑下恒为 `""`。
    pub package_label: String,
    /// 高弗雷的监控关联行。
    pub godfrey_cards: Vec<OracleCardRow>,
    /// 计数摘要。
    pub counts: OracleTrackerCounts,
    /// 阶段 3 面板（投影清单 `opponent_tracker.related_cards`），显式以 `IgnoredAny` 放行。
    #[serde(default, skip_serializing, rename = "related_cards")]
    _related_cards: IgnoredField,
}

/// 对手手牌单张（全部 8 个字段）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleOpponentHandCard {
    /// 实体 id。
    pub id: i64,
    /// 手牌位置（1-based）。
    pub zone_pos: i64,
    /// 规范化 `card_id`（未知为空串）。
    pub card_id: String,
    /// 手牌标记（如 `"NONE"` / `"MULLIGANED"` / `"CREATED"`）。
    pub card_mark: String,
    /// 入手回合。
    pub turn: i64,
    /// 是否衍生。
    pub created: bool,
    /// 衍生来源 `card_id`。
    pub creator_card_id: Option<String>,
    /// 费用减免值。
    pub cost_reduction: i64,
}

/// 已摘除的阶段 3 投影的值（`--unexclude` / `--stage 3-full` / `PHASE3_UNEXCLUDED`）。
///
/// 按 `PHASE2_EXCLUDED` 表内顺序存 `(投影路径, JSON 值)`；未摘除的投影不出现。
/// 默认口径下为空，Oracle 解析走原来的 `IgnoredAny` 快路径、零额外分配。
/// 引擎投影里缺某一项即视为「尚未实现」，对账时按 `null` 报 Diff。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stage3Panels(pub Vec<(&'static str, PanelValue)>);

/// 一项阶段 3 投影的值。
#[derive(Debug, Clone, PartialEq)]
pub enum PanelValue {
    /// 通用 JSON。
    Json(serde_json::Value),
    /// `counters`（条目多，走强类型）。
    Counters(OracleCounters),
    /// `secrets`（强类型，免得为它逐条再解析一遍）。
    Secrets(OracleSecrets),
}

impl PanelValue {
    /// 转成 JSON（定位差异用）。
    pub fn to_json(&self) -> Cow<'_, serde_json::Value> {
        match self {
            Self::Json(v) => Cow::Borrowed(v),
            Self::Counters(c) => {
                Cow::Owned(serde_json::to_value(c).unwrap_or(serde_json::Value::Null))
            }
            Self::Secrets(s) => {
                Cow::Owned(serde_json::to_value(s).unwrap_or(serde_json::Value::Null))
            }
        }
    }
}

impl From<serde_json::Value> for PanelValue {
    fn from(v: serde_json::Value) -> Self {
        Self::Json(v)
    }
}

// JSON 值里没有 NaN（serde_json 不产出非有限浮点），`PartialEq` 是自反的。
impl Eq for Stage3Panels {}

impl Stage3Panels {
    /// 取某个投影的值。
    pub fn get(&self, panel: &str) -> Option<&PanelValue> {
        self.0.iter().find(|(p, _)| *p == panel).map(|(_, v)| v)
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// 单个采样点的阶段 2 状态投影。
///
/// 阶段 3 面板（`secrets` / `counters` / `active_effects` / `highlights` / `related_cards` /
/// `opponent_tracker.related_cards`）默认在反序列化时通过 `IgnoredAny` 跳过；摘除后的值放在
/// [`OracleState::stage3`]（见 [`parse_oracle_jsonl_with_panels`]）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleState {
    /// 分段号（0-based）。
    pub segment: u32,
    /// 当前回合数。
    pub turn: i64,
    /// 当前 `Step` 枚举名（大写）。
    pub step: String,
    /// 全部实体快照（按 `id` 升序）。
    pub entities: Vec<OracleEntity>,
    /// 对手手牌快照（按 `(zone_pos, id)` 升序）。
    pub opponent_hand: Vec<OracleOpponentHandCard>,
    /// 我方记牌器。
    pub player_tracker: OraclePlayerTracker,
    /// 对手记牌器（不含 `related_cards`）。
    pub opponent_tracker: OracleOpponentTracker,
    /// 已摘除的阶段 3 投影（默认为空；不参与 JSON 序列化）。
    #[serde(skip)]
    pub stage3: Stage3Panels,
}

/// 状态快照的定位元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleSampleMeta {
    /// 采样点种类。
    pub kind: SampleKind,
    /// 源文件 1-based 行号。
    pub line_no: u32,
    /// 源文件名（如 `"Power.log"` 或 `"2026-10-05-g7-rewind.log"`）。
    pub source_file: String,
    /// 分段号。
    pub segment: u32,
}

/// `kind = "game_end_summary"` 记录。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleGameEndSummary {
    /// `STATE=COMPLETE` 行号。
    pub line_no: u32,
    /// 分段号。
    pub segment: u32,
    /// 胜负结果（如 `"WIN"` / `"LOSS"` / `"DRAW"`）。
    pub result: String,
    /// 是否投降。
    pub was_conceded: bool,
    /// 总回合数。
    pub turns: i64,
}

/// `kind = "rewind"` 标记记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleRewind {
    /// 分段号。
    pub segment: u32,
    /// 回溯起点 `BLOCK_START BlockType=PLAY` 的行号。
    pub play_line_no: u32,
    /// 触发回溯的行号。
    pub rewind_line_no: u32,
}

/// 解析后的单条 Oracle JSONL 记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OracleRecord {
    /// 文件首行 `header`。
    Header(OracleHeader),
    /// 6 种状态快照记录。
    State {
        /// 定位元数据。
        meta: OracleSampleMeta,
        /// 状态内容。
        state: Box<OracleState>,
    },
    /// 局末总结。
    GameEndSummary(OracleGameEndSummary),
    /// Rewind 标记。
    Rewind(OracleRewind),
}

/// 整份 Oracle JSONL 文件（1 条 header + 若干后续记录）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleGame {
    /// 首行 header。
    pub header: OracleHeader,
    /// 除 header 外的全部记录，保持文件顺序。
    pub records: Vec<OracleRecord>,
}

/// 仅含定位元数据的轻量记录（供无引擎结构自洽测试跳过全部大字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OracleMetaRecord {
    /// `header`。
    Header,
    /// 状态快照定位点。
    State {
        /// 采样点种类。
        kind: SampleKind,
        /// 分段号。
        segment: u32,
        /// 行号。
        line_no: u32,
        /// 源文件名。
        source_file: String,
    },
    /// `game_end_summary`。
    GameEndSummary {
        /// 分段号。
        segment: u32,
        /// 行号。
        line_no: u32,
    },
    /// `rewind` 标记。
    Rewind(OracleRewind),
}

/// 单层扁平反序列化载体：不缓冲、流式跳过阶段 3 大字段，且严格拒绝任何未建模字段。
///
/// `C` / `S` 是 `counters` / `secrets` 的类型：没摘除时用 `IgnoredAny` 跳过，摘除后直接读成强类型。
#[derive(Deserialize)]
#[serde(
    deny_unknown_fields,
    bound = "C: Deserialize<'de>, S: Deserialize<'de>"
)]
struct RawRecord<C, S> {
    kind: String,
    // header 字段
    #[serde(default)]
    schema_version: Option<String>,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    build_number: Option<i64>,
    #[serde(default)]
    game_type: Option<String>,
    #[serde(default)]
    format_type: Option<String>,
    #[serde(default)]
    player_id: Option<i64>,
    #[serde(default)]
    opponent_id: Option<i64>,
    #[serde(default)]
    deck_bound: Option<bool>,
    #[serde(default)]
    variant: Option<String>,
    #[serde(default)]
    player_deck: Option<OraclePlainDeck>,
    // 公共定位字段
    #[serde(default)]
    segment: Option<u32>,
    #[serde(default)]
    line_no: Option<u32>,
    #[serde(default)]
    source_file: Option<String>,
    // state 阶段 2 字段
    #[serde(default)]
    turn: Option<i64>,
    #[serde(default)]
    step: Option<String>,
    #[serde(default)]
    entities: Option<Vec<OracleEntity>>,
    #[serde(default)]
    opponent_hand: Option<Vec<OracleOpponentHandCard>>,
    #[serde(default)]
    player_tracker: Option<OraclePlayerTracker>,
    #[serde(default)]
    opponent_tracker: Option<OracleOpponentTracker>,
    // game_end_summary 字段
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    was_conceded: Option<bool>,
    #[serde(default)]
    turns: Option<i64>,
    // rewind 字段
    #[serde(default)]
    play_line_no: Option<u32>,
    #[serde(default)]
    rewind_line_no: Option<u32>,
    // 阶段 3 / 永久排除面板：显式流式跳过（零堆分配）
    #[serde(default, rename = "queued_action_count")]
    _queued_action_count: Option<IgnoredAny>,
    #[serde(default)]
    secrets: Option<S>,
    #[serde(default)]
    counters: Option<C>,
    #[serde(default, rename = "active_effects")]
    _active_effects: Option<IgnoredAny>,
    #[serde(default, rename = "highlights")]
    _highlights: Option<IgnoredAny>,
    #[serde(default, rename = "related_cards")]
    _related_cards: Option<IgnoredAny>,
}

/// 仅提取定位信息的轻量扁平反序列化载体。
#[derive(Deserialize)]
struct RawMetaRecord {
    kind: String,
    #[serde(default)]
    segment: Option<u32>,
    #[serde(default)]
    line_no: Option<u32>,
    #[serde(default)]
    source_file: Option<String>,
    #[serde(default)]
    play_line_no: Option<u32>,
    #[serde(default)]
    rewind_line_no: Option<u32>,
}

fn req<T>(v: Option<T>, kind: &str, field: &str, line_idx: usize) -> Result<T, OracleError> {
    v.ok_or_else(|| {
        OracleError::InvalidData(format!(
            "Oracle JSONL 第 {line_idx} 行（kind={kind}）缺少必要字段 {field}"
        ))
    })
}

/// 只取阶段 3 投影的第二遍反序列化载体（其余字段一律忽略；`counters` 与 `secrets` 在首遍就读出来了）。
#[derive(Default, Deserialize)]
struct RawStage3 {
    #[serde(default)]
    active_effects: Option<serde_json::Value>,
    #[serde(default)]
    highlights: Option<serde_json::Value>,
    #[serde(default)]
    related_cards: Option<serde_json::Value>,
    #[serde(default)]
    opponent_tracker: Option<RawStage3OpponentTracker>,
}

#[derive(Deserialize)]
struct RawStage3OpponentTracker {
    #[serde(default)]
    related_cards: Option<serde_json::Value>,
}

impl RawStage3 {
    fn take(&mut self, panel: &str) -> Option<serde_json::Value> {
        match panel {
            "active_effects" => self.active_effects.take(),
            "highlights" => self.highlights.take(),
            "related_cards" => self.related_cards.take(),
            "opponent_tracker.related_cards" => self
                .opponent_tracker
                .as_mut()
                .and_then(|t| t.related_cards.take()),
            _ => None,
        }
    }
}

/// 解析整份 Oracle JSONL 字节流（完整阶段 2 typed 反序列化，阶段 3 投影全部跳过）。
pub fn parse_oracle_jsonl(bytes: &[u8], context: &str) -> Result<OracleGame, OracleError> {
    parse_oracle_jsonl_with_panels(bytes, context, &[])
}

/// 同 [`parse_oracle_jsonl`]，另把 `panels` 里列出的阶段 3 投影（已摘除项）留在
/// [`OracleState::stage3`] 里供对账；`panels` 为空时与 [`parse_oracle_jsonl`] 完全相同。
///
/// `counters` 与 `secrets` 在首遍解析里直接读出；其余已摘除项对状态记录逐条再解析一遍（只取这几个字段）。
/// 某条状态记录缺这一项时记为 `null`。
pub fn parse_oracle_jsonl_with_panels(
    bytes: &[u8],
    context: &str,
    panels: &[&'static str],
) -> Result<OracleGame, OracleError> {
    let mut header: Option<OracleHeader> = None;
    let mut records = Vec::new();
    let want_counters = panels.contains(&COUNTERS_PANEL);
    let want_secrets = panels.contains(&SECRETS_PANEL);
    let want_extra = panels
        .iter()
        .any(|&p| p != COUNTERS_PANEL && p != SECRETS_PANEL);
    for (idx, raw_line) in bytes.split(|&b| b == b'\n').enumerate() {
        let line_idx = idx + 1;
        let line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        let json_error = |source| OracleError::Json {
            context: format!("{context}:{line_idx}"),
            source,
        };
        let typed = |c: Option<OracleCounters>, s: Option<OracleSecrets>| {
            (c.map(PanelValue::Counters), s.map(PanelValue::Secrets))
        };
        // 没摘除的一项用 `IgnoredAny` 跳过，不分配
        let (mut rec, (mut counters, mut secrets)) = match (want_counters, want_secrets) {
            (true, true) => {
                let (rec, c, s) = read_record(line, line_idx, json_error)?;
                (rec, typed(c, s))
            }
            (true, false) => {
                let (rec, c, _) = read_record::<_, IgnoredAny>(line, line_idx, json_error)?;
                (rec, typed(c, None))
            }
            (false, true) => {
                let (rec, _, s) = read_record::<IgnoredAny, _>(line, line_idx, json_error)?;
                (rec, typed(None, s))
            }
            (false, false) => {
                let (rec, ..) = read_record::<IgnoredAny, IgnoredAny>(line, line_idx, json_error)?;
                (rec, (None, None))
            }
        };
        if let OracleRecord::State { state, .. } = &mut rec
            && !panels.is_empty()
        {
            let mut extra: RawStage3 = if want_extra {
                serde_json::from_slice(line).map_err(json_error)?
            } else {
                RawStage3::default()
            };
            state.stage3 = Stage3Panels(
                panels
                    .iter()
                    .map(|&p| {
                        let v = match p {
                            COUNTERS_PANEL => counters.take(),
                            SECRETS_PANEL => secrets.take(),
                            _ => extra.take(p).map(PanelValue::Json),
                        };
                        (p, v.unwrap_or(PanelValue::Json(serde_json::Value::Null)))
                    })
                    .collect(),
            );
        }
        match rec {
            OracleRecord::Header(h) => {
                if header.is_some() {
                    return Err(OracleError::InvalidData(format!(
                        "{context}:{line_idx} 出现重复 header"
                    )));
                }
                header = Some(h);
            }
            other => {
                if header.is_none() {
                    return Err(OracleError::InvalidData(format!(
                        "{context}:{line_idx} 首行不是 header"
                    )));
                }
                records.push(other);
            }
        }
    }
    let header =
        header.ok_or_else(|| OracleError::InvalidData(format!("{context} 为空或缺少 header")))?;
    Ok(OracleGame { header, records })
}

/// 解析一行：记录本体，加上首遍就读出来的两项投影。
fn read_record<'a, C: Deserialize<'a>, S: Deserialize<'a>>(
    line: &'a [u8],
    line_idx: usize,
    json_error: impl FnOnce(serde_json::Error) -> OracleError,
) -> Result<(OracleRecord, Option<C>, Option<S>), OracleError> {
    let mut raw: RawRecord<C, S> = serde_json::from_slice(line).map_err(json_error)?;
    let (counters, secrets) = (raw.counters.take(), raw.secrets.take());
    Ok((convert_raw(raw, line_idx)?, counters, secrets))
}

fn convert_raw<C, S>(raw: RawRecord<C, S>, line_idx: usize) -> Result<OracleRecord, OracleError> {
    let k = raw.kind.as_str();
    match k {
        "header" => Ok(OracleRecord::Header(OracleHeader {
            schema_version: req(raw.schema_version, k, "schema_version", line_idx)?,
            slug: req(raw.slug, k, "slug", line_idx)?,
            build_number: req(raw.build_number, k, "build_number", line_idx)?,
            game_type: req(raw.game_type, k, "game_type", line_idx)?,
            format_type: req(raw.format_type, k, "format_type", line_idx)?,
            player_id: req(raw.player_id, k, "player_id", line_idx)?,
            opponent_id: req(raw.opponent_id, k, "opponent_id", line_idx)?,
            deck_bound: req(raw.deck_bound, k, "deck_bound", line_idx)?,
            variant: raw.variant,
            player_deck: raw.player_deck,
        })),
        "game_end_summary" => Ok(OracleRecord::GameEndSummary(OracleGameEndSummary {
            line_no: req(raw.line_no, k, "line_no", line_idx)?,
            segment: req(raw.segment, k, "segment", line_idx)?,
            result: req(raw.result, k, "result", line_idx)?,
            was_conceded: req(raw.was_conceded, k, "was_conceded", line_idx)?,
            turns: req(raw.turns, k, "turns", line_idx)?,
        })),
        "rewind" => Ok(OracleRecord::Rewind(OracleRewind {
            segment: req(raw.segment, k, "segment", line_idx)?,
            play_line_no: req(raw.play_line_no, k, "play_line_no", line_idx)?,
            rewind_line_no: req(raw.rewind_line_no, k, "rewind_line_no", line_idx)?,
        })),
        other => {
            let kind = SampleKind::from_kind_str(other).ok_or_else(|| {
                OracleError::InvalidData(format!(
                    "Oracle JSONL 第 {line_idx} 行出现未知 kind={other:?}"
                ))
            })?;
            let segment = req(raw.segment, k, "segment", line_idx)?;
            let line_no = req(raw.line_no, k, "line_no", line_idx)?;
            let source_file = req(raw.source_file, k, "source_file", line_idx)?;
            let state = OracleState {
                segment,
                turn: req(raw.turn, k, "turn", line_idx)?,
                step: req(raw.step, k, "step", line_idx)?,
                entities: req(raw.entities, k, "entities", line_idx)?,
                opponent_hand: req(raw.opponent_hand, k, "opponent_hand", line_idx)?,
                player_tracker: req(raw.player_tracker, k, "player_tracker", line_idx)?,
                opponent_tracker: req(raw.opponent_tracker, k, "opponent_tracker", line_idx)?,
                stage3: Stage3Panels::default(),
            };
            Ok(OracleRecord::State {
                meta: OracleSampleMeta {
                    kind,
                    line_no,
                    source_file,
                    segment,
                },
                state: Box::new(state),
            })
        }
    }
}

/// 仅解析 Oracle JSONL 的记录定位元数据（供结构自洽测试快速跳过大字段）。
pub fn parse_oracle_meta(
    bytes: &[u8],
    context: &str,
) -> Result<Vec<OracleMetaRecord>, OracleError> {
    let mut out = Vec::new();
    for (idx, raw_line) in bytes.split(|&b| b == b'\n').enumerate() {
        let line_idx = idx + 1;
        let line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        let raw: RawMetaRecord =
            serde_json::from_slice(line).map_err(|source| OracleError::Json {
                context: format!("{context}:{line_idx}"),
                source,
            })?;
        let k = raw.kind.as_str();
        let rec = match k {
            "header" => OracleMetaRecord::Header,
            "game_end_summary" => OracleMetaRecord::GameEndSummary {
                segment: req(raw.segment, k, "segment", line_idx)?,
                line_no: req(raw.line_no, k, "line_no", line_idx)?,
            },
            "rewind" => OracleMetaRecord::Rewind(OracleRewind {
                segment: req(raw.segment, k, "segment", line_idx)?,
                play_line_no: req(raw.play_line_no, k, "play_line_no", line_idx)?,
                rewind_line_no: req(raw.rewind_line_no, k, "rewind_line_no", line_idx)?,
            }),
            other => {
                let kind = SampleKind::from_kind_str(other).ok_or_else(|| {
                    OracleError::InvalidData(format!("{context}:{line_idx} 未知 kind={other:?}"))
                })?;
                OracleMetaRecord::State {
                    kind,
                    segment: req(raw.segment, k, "segment", line_idx)?,
                    line_no: req(raw.line_no, k, "line_no", line_idx)?,
                    source_file: req(raw.source_file, k, "source_file", line_idx)?,
                }
            }
        };
        out.push(rec);
    }
    Ok(out)
}

/// 照抄 `GoldenOracleSerializer.swift:160-170`：将 `CREATED_BY_<base64 JSON>` 规范化为
/// `CREATED_BY_<按键排序且 tags 偶数整型数组按 pair 排序的紧凑 JSON>`。非 `CREATED_BY_` 原样返回。
pub fn stable_card_id(card_id: &str) -> Cow<'_, str> {
    const PREFIX: &str = "CREATED_BY_";
    let Some(rest) = card_id.strip_prefix(PREFIX) else {
        return Cow::Borrowed(card_id);
    };
    let Some(decoded) = decode_standard_base64(rest) else {
        return Cow::Borrowed(card_id);
    };
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&decoded) else {
        return Cow::Borrowed(card_id);
    };
    let canonical = canonicalize_json(val, None);
    match serde_json::to_string(&canonical) {
        Ok(text) => Cow::Owned(format!("{PREFIX}{text}")),
        Err(_) => Cow::Borrowed(card_id),
    }
}

fn canonicalize_json(val: serde_json::Value, key: Option<&str>) -> serde_json::Value {
    match val {
        serde_json::Value::Array(items) => {
            if key == Some("tags")
                && items.len().is_multiple_of(2)
                && items.iter().all(serde_json::Value::is_i64)
            {
                let mut pairs: Vec<(i64, i64)> = items
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| (c[0].as_i64().unwrap(), c[1].as_i64().unwrap()))
                    .collect();
                pairs.sort_unstable();
                let mut flat = Vec::with_capacity(items.len());
                for (k, v) in pairs {
                    flat.push(serde_json::Value::from(k));
                    flat.push(serde_json::Value::from(v));
                }
                return serde_json::Value::Array(flat);
            }
            serde_json::Value::Array(
                items
                    .into_iter()
                    .map(|item| canonicalize_json(item, None))
                    .collect(),
            )
        }
        serde_json::Value::Object(map) => {
            // serde_json 默认用 BTreeMap，键天然按字典序排序。
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                let cv = canonicalize_json(v, Some(k.as_str()));
                out.insert(k, cv);
            }
            serde_json::Value::Object(out)
        }
        other => other,
    }
}

fn decode_standard_base64(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let val = |b: u8| -> Option<u32> {
        Some(match b {
            b'A'..=b'Z' => u32::from(b - b'A'),
            b'a'..=b'z' => u32::from(b - b'a' + 26),
            b'0'..=b'9' => u32::from(b - b'0' + 52),
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (idx, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let is_last = (idx + 1) * 4 == bytes.len();
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' {
                return None;
            }
            let n = (a << 18) | (b << 12);
            out.push((n >> 16) as u8);
        } else if chunk[3] == b'=' {
            if !is_last {
                return None;
            }
            let c = val(chunk[2])?;
            let n = (a << 18) | (b << 12) | (c << 6);
            out.push((n >> 16) as u8);
            out.push(((n >> 8) & 0xff) as u8);
        } else {
            let c = val(chunk[2])?;
            let d = val(chunk[3])?;
            let n = (a << 18) | (b << 12) | (c << 6) | d;
            out.push((n >> 16) as u8);
            out.push(((n >> 8) & 0xff) as u8);
            out.push((n & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_b64(bytes: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for chunk in bytes.chunks(3) {
            let mut b = [0u8; 3];
            b[..chunk.len()].copy_from_slice(chunk);
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    s.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    #[test]
    fn stable_card_id_canonicalizes_keys_and_tags() {
        assert_eq!(stable_card_id("CS2_231"), "CS2_231");
        assert_eq!(
            stable_card_id("CREATED_BY_not-base64!"),
            "CREATED_BY_not-base64!"
        );

        let raw = r#"{"tags":[200,2,48,5,200,1],"originalCardId":"EX1_145","url":"a/b"}"#;
        let id = format!("CREATED_BY_{}", encode_b64(raw.as_bytes()));
        assert_eq!(
            stable_card_id(&id),
            r#"CREATED_BY_{"originalCardId":"EX1_145","tags":[48,5,200,1,200,2],"url":"a/b"}"#
        );
    }

    const SAMPLE_JSONL: &str = concat!(
        r#"{"kind":"header","schema_version":"1.0","slug":"s","build_number":1,"game_type":"GT_RANKED","format_type":"FT_WILD","player_id":1,"opponent_id":2,"deck_bound":false,"variant":null,"player_deck":null}"#,
        "\n",
        r#"{"kind":"setup","line_no":10,"source_file":"Power.log","segment":0,"turn":0,"step":"INVALID","queued_action_count":99,"secrets":{"active":[{"entity_id":7,"card_class":null,"candidates":["EX1_289"]}],"secret_list":[]},"counters":{"player":[{"id":"X"}]},"active_effects":{"player":[]},"highlights":[{"source_card_id":"A"}],"related_cards":{"by_entity":[]},"entities":[{"id":1,"card_id":"CS2_231","latest_card_id":"CS2_231","zone":"DECK","zone_pos":0,"controller":1,"original_zone":null,"original_controller":1,"created":false,"was_shuffled_into_deck":false,"was_set_aside_at_setup":false,"hidden":false,"discarded":false,"extra_info":{"kind":"incindius","turn_played":4,"counter":2}}],"opponent_hand":[],"player_tracker":{"mode":"zone_groups","groups":{"deck":[],"hand":[],"played":[]},"cards":[],"top":[],"bottom":[],"sideboards":[],"godfrey_cards":[],"counts":{"deck":30,"hand":0,"has_coin":false,"game_started":true}},"opponent_tracker":{"cards":[],"groups":null,"related_cards":[{"card_id":"IGNORED"}],"package_cards":[],"package_label":"","godfrey_cards":[],"counts":{"deck":30,"hand":0,"has_coin":false,"game_started":true}}}"#,
        "\n",
        r#"{"kind":"rewind","segment":0,"play_line_no":20,"rewind_line_no":30}"#,
        "\n",
        r#"{"kind":"game_end_summary","line_no":40,"segment":0,"result":"WIN","was_conceded":false,"turns":5}"#,
        "\n"
    );

    #[test]
    fn parses_all_record_kinds_and_skips_phase3_panels() {
        let jsonl = SAMPLE_JSONL;
        let parsed = parse_oracle_jsonl(jsonl.as_bytes(), "test").unwrap();
        assert_eq!(parsed.header.slug, "s");
        if let OracleRecord::State { state, .. } = &parsed.records[0] {
            assert!(state.stage3.is_empty(), "默认口径不保留阶段 3 投影");
        }
        assert_eq!(parsed.records.len(), 3);
        match &parsed.records[0] {
            OracleRecord::State { meta, state } => {
                assert_eq!(meta.kind, SampleKind::Setup);
                assert_eq!(meta.line_no, 10);
                assert_eq!(
                    state.entities[0].extra_info,
                    Some(OracleExtraInfo::Incindius {
                        turn_played: 4,
                        counter: 2
                    })
                );
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(
            parsed.records[1],
            OracleRecord::Rewind(OracleRewind {
                segment: 0,
                play_line_no: 20,
                rewind_line_no: 30,
            })
        );
        assert_eq!(
            parsed.records[2],
            OracleRecord::GameEndSummary(OracleGameEndSummary {
                line_no: 40,
                segment: 0,
                result: "WIN".to_owned(),
                was_conceded: false,
                turns: 5,
            })
        );
    }

    #[test]
    fn rejects_unknown_fields_in_top_level_and_nested_records() {
        let header = r#"{"kind":"header","schema_version":"1.0","slug":"s","build_number":1,"game_type":"GT_RANKED","format_type":"FT_WILD","player_id":1,"opponent_id":2,"deck_bound":false,"variant":null,"player_deck":null}"#;

        let bad_top = format!(
            "{header}\n{{\"kind\":\"rewind\",\"segment\":0,\"play_line_no\":1,\"rewind_line_no\":2,\"unmodeled_field\":123}}\n"
        );
        assert!(
            matches!(
                parse_oracle_jsonl(bad_top.as_bytes(), "bad_top"),
                Err(OracleError::Json { .. })
            ),
            "顶层未建模字段必须被 deny_unknown_fields 拒绝"
        );

        let bad_opp = format!(
            "{header}\n{{\"kind\":\"setup\",\"line_no\":10,\"source_file\":\"Power.log\",\"segment\":0,\"turn\":0,\"step\":\"INVALID\",\"entities\":[],\"opponent_hand\":[],\"player_tracker\":{{\"mode\":\"flat\",\"groups\":null,\"cards\":[],\"top\":[],\"bottom\":[],\"sideboards\":[],\"godfrey_cards\":[],\"counts\":{{\"deck\":30,\"hand\":0,\"has_coin\":false,\"game_started\":true}}}},\"opponent_tracker\":{{\"cards\":[],\"groups\":null,\"related_cards\":[],\"package_cards\":[],\"package_label\":\"\",\"godfrey_cards\":[],\"counts\":{{\"deck\":30,\"hand\":0,\"has_coin\":false,\"game_started\":true}},\"surprise\":true}}}}\n"
        );
        assert!(
            matches!(
                parse_oracle_jsonl(bad_opp.as_bytes(), "bad_opp"),
                Err(OracleError::Json { .. })
            ),
            "opponent_tracker 中除 related_cards 外的未知字段必须被拒绝"
        );
    }

    #[test]
    fn counters_are_read_typed_in_the_first_pass() {
        let with = |counters: &str| {
            let (header, rest) = SAMPLE_JSONL.split_once('\n').unwrap();
            let state = rest.lines().next().unwrap();
            let mut v: serde_json::Value = serde_json::from_str(state).unwrap();
            let m = v.as_object_mut().unwrap();
            m.remove("counters");
            if !counters.is_empty() {
                m.insert("counters".into(), serde_json::from_str(counters).unwrap());
            }
            parse_oracle_jsonl_with_panels(
                format!("{header}\n{v}\n").as_bytes(),
                "t",
                &[COUNTERS_PANEL],
            )
        };
        let panel = |g: OracleGame| match &g.records[0] {
            OracleRecord::State { state, .. } => state.stage3.get(COUNTERS_PANEL).cloned(),
            _ => panic!("首条应为状态记录"),
        };
        let entry = r#"{"id":"FatigueCounter","visible":true,"has_value":true,"value":"2","sort_value":1,"cards_to_display":[]}"#;
        let json = format!(r#"{{"player":[{entry}],"opponent":[]}}"#);
        let got = panel(with(&json).unwrap()).unwrap();
        assert!(matches!(got, PanelValue::Counters(_)), "走强类型");
        assert_eq!(
            *got.to_json(),
            serde_json::from_str::<serde_json::Value>(&json).unwrap()
        );
        // 整项缺失记为 null，对账时照样报差异。
        assert_eq!(
            panel(with("").unwrap()),
            Some(serde_json::Value::Null.into())
        );
        // 没见过的计数器、多出来的字段都不能悄悄放过。
        assert!(with(&json.replace("FatigueCounter", "BogusCounter")).is_err());
        assert!(with(&json.replace("\"visible\"", "\"x\":1,\"visible\"")).is_err());
    }

    #[test]
    fn keeps_unexcluded_stage3_panels_only() {
        let base = parse_oracle_jsonl(SAMPLE_JSONL.as_bytes(), "t").unwrap();
        // 空清单与默认解析逐字段相同。
        assert_eq!(
            parse_oracle_jsonl_with_panels(SAMPLE_JSONL.as_bytes(), "t", &[]).unwrap(),
            base
        );
        let kept = parse_oracle_jsonl_with_panels(
            SAMPLE_JSONL.as_bytes(),
            "t",
            &[
                "secrets",
                "active_effects",
                "opponent_tracker.related_cards",
            ],
        )
        .unwrap();
        let OracleRecord::State { state, .. } = &kept.records[0] else {
            panic!("首条应为状态记录");
        };
        // 奥秘走强类型
        let secrets = state.stage3.get("secrets").unwrap();
        assert!(matches!(secrets, PanelValue::Secrets(s) if s.active[0].entity_id == 7));
        assert_eq!(
            *secrets.to_json(),
            serde_json::json!({
                "active": [{"entity_id": 7, "card_class": null, "candidates": ["EX1_289"]}],
                "secret_list": [],
            })
        );
        assert_eq!(
            state.stage3.get("active_effects"),
            Some(&serde_json::json!({"player": []}).into())
        );
        assert_eq!(
            state.stage3.get("opponent_tracker.related_cards"),
            Some(&serde_json::json!([{"card_id": "IGNORED"}]).into())
        );
        assert_eq!(state.stage3.get("counters"), None, "没摘除的投影不保留");
        // 阶段 2 部分不受影响。
        let OracleRecord::State { state: b, .. } = &base.records[0] else {
            unreachable!()
        };
        let mut stripped = (**state).clone();
        stripped.stage3 = Stage3Panels::default();
        assert_eq!(&stripped, &**b);
        assert_eq!(kept.records[1..], base.records[1..]);
    }
}
