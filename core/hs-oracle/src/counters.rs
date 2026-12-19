//! 计数器投影（T3-03）：`hs_engine::views::counters` → Oracle `counters` 的写法
//! （`GoldenOracleExportTests.swift:779-802`）。
//!
//! 每个采样点有双方 × 66 条，一轮全量对账两边各 200 万条，所以用强类型而不是通用 JSON 值：
//! Oracle 侧在首遍解析里直接读出来，相等时不产生 JSON；不等时才转成 JSON 走通用的逐字段定位。

use hs_rules::counters::{CounterId, CounterView, text};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::project::oracle_card_id;
use crate::record::{OracleGame, OracleRecord, PanelValue};

/// 投影名。
pub const COUNTERS_PANEL: &str = "counters";

/// `counters`：双方的计数器，各按 `counterId` 升序。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleCounters {
    /// 我方。
    pub player: Vec<OracleCounter>,
    /// 对手。
    pub opponent: Vec<OracleCounter>,
}

/// 一个计数器。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OracleCounter {
    /// `counterId`（类名）；注册表里没有的直接算解析失败。
    #[serde(serialize_with = "write_id", deserialize_with = "read_id")]
    pub id: CounterId,
    /// 自动判断的可见性。
    pub visible: bool,
    /// 有没有值。
    pub has_value: bool,
    /// 界面文字；没有值时为 `null`。
    pub value: Option<String>,
    /// 排序用的数值。
    pub sort_value: i64,
    /// 要列的卡，按 id 排序；没有值时为空。
    pub cards_to_display: Vec<String>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde 要求的签名
fn write_id<S: Serializer>(id: &CounterId, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(id.spec().id)
}

fn read_id<'de, D: Deserializer<'de>>(d: D) -> Result<CounterId, D::Error> {
    struct Id;
    impl serde::de::Visitor<'_> for Id {
        type Value = CounterId;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("计数器 id")
        }
        fn visit_str<E: serde::de::Error>(self, id: &str) -> Result<CounterId, E> {
            CounterId::from_id(id).ok_or_else(|| E::custom(format_args!("注册表里没有计数器 {id}")))
        }
    }
    d.deserialize_str(Id)
}

/// 引擎侧投影。
pub fn project_counters([player, opponent]: &[Vec<CounterView>; 2]) -> OracleCounters {
    let side = |views: &[CounterView]| views.iter().map(project_counter).collect();
    OracleCounters {
        player: side(player),
        opponent: side(opponent),
    }
}

/// 没有值时 `value` 为 `null`、不列卡（即使可见），同旧版导出口径。
fn project_counter(v: &CounterView) -> OracleCounter {
    let mut cards: Vec<String> = if v.has_value {
        v.cards.iter().map(oracle_card_id).collect()
    } else {
        Vec::new()
    };
    cards.sort_unstable();
    OracleCounter {
        id: v.counter,
        visible: v.visible,
        has_value: v.has_value,
        value: v.has_value.then(|| text::render(&v.value)),
        sort_value: v.sort_value,
        cards_to_display: cards,
    }
}

/// 参与对账的计数器条目数（Oracle 侧）：两个数都不该为 0，为 0 说明没真的在比。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct CountersCompared {
    /// 条目总数（采样点 × 双方 × 66）。
    pub entries: u64,
    /// 其中 `has_value` 为真的。
    pub with_value: u64,
}

impl std::ops::AddAssign for CountersCompared {
    fn add_assign(&mut self, o: Self) {
        self.entries += o.entries;
        self.with_value += o.with_value;
    }
}

/// 数一份 Oracle 里参与对账的计数器条目（须已按摘除口径解析）。
pub fn count_compared(game: &OracleGame) -> CountersCompared {
    let mut out = CountersCompared::default();
    for rec in &game.records {
        if let OracleRecord::State { state, .. } = rec
            && let Some(PanelValue::Counters(c)) = state.stage3.get(COUNTERS_PANEL)
        {
            for e in c.player.iter().chain(&c.opponent) {
                out.entries += 1;
                out.with_value += u64::from(e.has_value);
            }
        }
    }
    out
}
