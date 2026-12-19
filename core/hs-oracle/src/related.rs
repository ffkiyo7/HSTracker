//! 关联卡投影（T3-02）与按源卡所属层过滤的临时对账口径 `--related-layer`。
//!
//! - [`project_related_cards`]：`hs_rules::related::RelatedCards` → Oracle `related_cards` 的 JSON 写法
//!   （`GoldenOracleExportTests.swift` `relatedEntry` / `relatedCards`）。
//! - [`RelatedLayer`]：只比源卡在给定层的条目。层的归属**只**看 `rules/inventory.toml`
//!   （编译期 `include_str!`），不看任何规则实现。L1 / L2 / L3 分批落地期间用，T3-06 删除。
//!   `related_cards` 的源卡是 `effect_card_id`（旧版拿它调 `getRelatedCards`），
//!   `opponent_tracker.related_cards` 的源卡是行的 `card_id`。

use std::collections::BTreeSet;

use hs_rules::related::{RelatedCards, RelatedEntry, RelatedSource};
use serde_json::{Map, Value};

use crate::project::oracle_card_id;
use crate::record::{OracleGame, OracleRecord, PanelValue};

/// `--related-layer` 涉及的两项投影（打开即摘除）。
pub const RELATED_PANELS: [&str; 2] = ["related_cards", "opponent_tracker.related_cards"];

/// 盘点原文（编译期读入，改了盘点会触发重编）。
const INVENTORY_TOML: &str = include_str!("../../../rules/inventory.toml");

/// 按源卡所属层过滤关联卡条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedLayer {
    /// 层名（`L1` / `L2` / `L3`）。
    pub layer: String,
    /// 该层的卡 id。
    pub cards: BTreeSet<String>,
}

impl RelatedLayer {
    /// 由仓库的 `rules/inventory.toml` 建立。
    pub fn load(layer: &str) -> Result<Self, String> {
        Self::from_inventory(INVENTORY_TOML, layer)
    }

    /// 由盘点原文建立。
    pub fn from_inventory(text: &str, layer: &str) -> Result<Self, String> {
        if !matches!(layer, "L1" | "L2" | "L3") {
            return Err(format!(
                "未知 --related-layer 值：{layer}（可选：L1、L2、L3）"
            ));
        }
        let cards = hs_rules::rules_toml::inventory_layer_cards(text, layer)
            .map_err(|e| format!("rules/inventory.toml：{e}"))?;
        Ok(Self {
            layer: layer.to_owned(),
            cards: cards.into_keys().collect(),
        })
    }

    fn keeps(&self, entry: &Value, key: &str) -> bool {
        entry
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|id| self.cards.contains(id))
    }

    /// 就地过滤一项投影，返回留下的条目数。不是数组 / 对象的值（缺项为 `null`）原样不动。
    pub fn filter(&self, panel: &str, value: &mut Value) -> u64 {
        let mut kept = 0u64;
        let mut retain = |arr: &mut Vec<Value>, key: &str| {
            arr.retain(|e| self.keeps(e, key));
            kept += arr.len() as u64;
        };
        match (panel, value) {
            ("related_cards", Value::Object(m)) => {
                for list in ["by_entity", "by_tracker_row"] {
                    if let Some(Value::Array(arr)) = m.get_mut(list) {
                        retain(arr, "effect_card_id");
                    }
                }
            }
            ("opponent_tracker.related_cards", Value::Array(arr)) => retain(arr, "card_id"),
            _ => {}
        }
        kept
    }
}

/// `--related-layer` 过滤后 Oracle 侧留下的条目数（B3 证据：不能为 0）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct RelatedKept {
    /// `related_cards.by_entity` + `by_tracker_row`。
    pub related_cards: u64,
    /// `opponent_tracker.related_cards`。
    pub opponent_tracker: u64,
}

impl std::ops::AddAssign for RelatedKept {
    fn add_assign(&mut self, o: Self) {
        self.related_cards += o.related_cards;
        self.opponent_tracker += o.opponent_tracker;
    }
}

/// 过滤一整份 Oracle 的两项关联卡投影（须已按摘除口径解析，见 `parse_oracle_jsonl_with_panels`）。
pub fn filter_oracle_game(game: &mut OracleGame, layer: &RelatedLayer) -> RelatedKept {
    let mut kept = RelatedKept::default();
    for rec in &mut game.records {
        let OracleRecord::State { state, .. } = rec else {
            continue;
        };
        for (panel, value) in &mut state.stage3.0 {
            let PanelValue::Json(value) = value else {
                continue;
            };
            let n = layer.filter(panel, value);
            match *panel {
                "related_cards" => kept.related_cards += n,
                "opponent_tracker.related_cards" => kept.opponent_tracker += n,
                _ => {}
            }
        }
    }
    kept
}

fn side_name(side: hs_model::Side) -> &'static str {
    match side {
        hs_model::Side::Player => "player",
        hs_model::Side::Opponent => "opponent",
    }
}

fn entry_json(e: &RelatedEntry) -> (Value, (String, String, String)) {
    let db = hs_carddb::db();
    let ids: Vec<String> = e
        .related
        .iter()
        .map(|&i| db.card(i).card_id().as_str().to_owned())
        .collect();
    let mut sorted = ids.clone();
    sorted.sort();
    let card_id = oracle_card_id(&e.card);
    let effect_card_id = oracle_card_id(&e.effect_card);
    let mut m = Map::new();
    if let Some(id) = e.entity_id {
        m.insert("entity_id".into(), id.into());
    }
    m.insert("side".into(), side_name(e.side).into());
    match e.source {
        RelatedSource::Hand => {
            m.insert("source".into(), "hand".into());
        }
        RelatedSource::Objective => {
            m.insert("source".into(), "objective".into());
        }
        RelatedSource::TrackerRow => {}
    }
    m.insert("card_id".into(), card_id.clone().into());
    m.insert("effect_card_id".into(), effect_card_id.clone().into());
    m.insert("related_card_ids".into(), ids.into());
    m.insert("related_card_ids_sorted".into(), sorted.into());
    m.insert("pool_stats".into(), pool_stats_json(e.pool_stats.as_ref()));
    // 关键词百分比依赖 HSReplay 数据，离线恒为 null；大卡池提示只有统计卡才有。
    m.insert("summary".into(), Value::Null);
    m.insert("has_large_pool".into(), false.into());
    (
        Value::Object(m),
        (side_name(e.side).to_owned(), card_id, effect_card_id),
    )
}

fn bars_json(bars: &[hs_rules::pool_stats::StatBar]) -> Value {
    bars.iter()
        .map(|b| {
            serde_json::json!({
                "label": b.label, "count": b.count, "max_count": b.max_count, "is_median": b.is_median
            })
        })
        .collect()
}

fn pool_stats_json(s: Option<&hs_rules::pool_stats::PoolStats>) -> Value {
    let Some(s) = s else { return Value::Null };
    serde_json::json!({
        "median_cost_x10": s.median_cost_x10,
        "median_attack_x10": s.median_attack_x10,
        "median_health_x10": s.median_health_x10,
        "cost_bars": bars_json(&s.cost_bars),
        "attack_bars": s.attack_bars.as_deref().map(bars_json),
        "health_bars": s.health_bars.as_deref().map(bars_json),
    })
}

/// Oracle `related_cards`：`by_entity` 按实体 id、`by_tracker_row` 按 `(side, card_id, effect_card_id)` 排序。
pub fn project_related_cards(r: &RelatedCards) -> Value {
    let by_entity: Vec<Value> = r.by_entity.iter().map(|e| entry_json(e).0).collect();
    let mut rows: Vec<(Value, (String, String, String))> =
        r.by_tracker_row.iter().map(entry_json).collect();
    rows.sort_by(|a, b| a.1.cmp(&b.1));
    serde_json::json!({
        "by_entity": by_entity,
        "by_tracker_row": rows.into_iter().map(|(v, _)| v).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn layer_comes_from_inventory_only() {
        let l1 = RelatedLayer::load("L1").unwrap();
        assert!(l1.cards.contains("CAP_805"), "灵质泥浆是 L1");
        assert!(!l1.cards.contains("CS2_231"));
        assert!(RelatedLayer::load("L4").is_err());
        let text =
            "[[rule]]\nfile = \"a\"\nkind = \"card\"\ncard_ids = [\"X\", \"Y\"]\nlayer = \"L2\"\n";
        let l2 = RelatedLayer::from_inventory(text, "L2").unwrap();
        assert_eq!(l2.cards.len(), 2);
        assert!(
            RelatedLayer::from_inventory(text, "L1")
                .unwrap()
                .cards
                .is_empty()
        );
    }

    #[test]
    fn filter_keeps_only_layer_sources() {
        let l1 = RelatedLayer::load("L1").unwrap();
        let mut v = json!({
            "by_entity": [{"effect_card_id": "CAP_805"}, {"effect_card_id": "CS2_231"}],
            "by_tracker_row": [{"effect_card_id": "EDR_840", "card_id": "CS2_231"}, {"card_id": "CAP_805"}],
        });
        assert_eq!(l1.filter("related_cards", &mut v), 2);
        assert_eq!(v["by_entity"].as_array().unwrap().len(), 1);
        assert_eq!(v["by_tracker_row"][0]["effect_card_id"], "EDR_840");
        let mut opp = json!([{"card_id": "CAP_805"}, {"card_id": "CS2_231"}]);
        assert_eq!(l1.filter("opponent_tracker.related_cards", &mut opp), 1);
        let mut null = Value::Null;
        assert_eq!(l1.filter("related_cards", &mut null), 0);
        assert!(null.is_null());
    }
}
