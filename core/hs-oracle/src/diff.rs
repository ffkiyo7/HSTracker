//! typed 相等快路径 + 失配时转 `serde_json::Value` 定位首差异或全差异路径（`T2-04.md` §3.6 / §3.8）。

use serde::Serialize;
use serde_json::Value;

use crate::counters::COUNTERS_PANEL;
use crate::project::DiffScope;
use crate::record::{
    OracleCardRow, OracleCardZoneGroups, OracleEntity, OracleGameEndSummary, OracleHeader,
    OracleOpponentTracker, OracleRewind, OracleState, OracleTrackerCounts, PanelValue,
};

/// 单条字段级差异。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldDiff {
    /// 所属分段号。
    pub segment: u32,
    /// 记录种类（`"header"` / `"setup"` / `"block_end"` / `"game_end_summary"` / `"rewind"` 等）。
    pub kind: String,
    /// 源日志文件名。
    pub source_file: String,
    /// 源日志 1-based 行号（`header` 为 0）。
    pub line_no: u32,
    /// 差异字段路径（如 `entities[5].zone`、`header.build_number`、`entities.len`）。
    pub field_path: String,
    /// Oracle 值（紧凑 JSON）。
    pub oracle_val: String,
    /// Rust 引擎投影值（紧凑 JSON）。
    pub rust_val: String,
    /// 对应源日志行原文（若有）。
    pub log_line: Option<String>,
}

/// 差异定位上下文。
#[derive(Debug, Clone, Copy)]
pub struct DiffLocation<'a> {
    /// 分段号。
    pub segment: u32,
    /// 记录种类。
    pub kind: &'a str,
    /// 源文件名。
    pub source_file: &'a str,
    /// 行号。
    pub line_no: u32,
}

/// T2-05 (`2-core`) 的实体基础 8 字段视图。
#[derive(Serialize)]
struct CoreEntityRef<'a> {
    id: i64,
    zone: &'a str,
    zone_pos: i64,
    controller: i64,
    original_zone: Option<&'a str>,
    original_controller: i64,
    was_shuffled_into_deck: bool,
    was_set_aside_at_setup: bool,
}

impl<'a> From<&'a OracleEntity> for CoreEntityRef<'a> {
    fn from(e: &'a OracleEntity) -> Self {
        Self {
            id: e.id,
            zone: &e.zone,
            zone_pos: e.zone_pos,
            controller: e.controller,
            original_zone: e.original_zone.as_deref(),
            original_controller: e.original_controller,
            was_shuffled_into_deck: e.was_shuffled_into_deck,
            was_set_aside_at_setup: e.was_set_aside_at_setup,
        }
    }
}

/// `opponent_tracker` 除 `package_cards` / `package_label` 外的常规比对视图
/// （`package_cards` / `package_label` 按 README §4.1「构筑下恒为 `[]` / `""`，直接断言」单独判定）。
#[derive(Serialize)]
struct OpponentTrackerBodyRef<'a> {
    cards: &'a [OracleCardRow],
    groups: Option<&'a OracleCardZoneGroups>,
    godfrey_cards: &'a [OracleCardRow],
    counts: &'a OracleTrackerCounts,
}

impl<'a> From<&'a OracleOpponentTracker> for OpponentTrackerBodyRef<'a> {
    fn from(t: &'a OracleOpponentTracker) -> Self {
        Self {
            cards: &t.cards,
            groups: t.groups.as_ref(),
            godfrey_cards: &t.godfrey_cards,
            counts: &t.counts,
        }
    }
}

fn opponent_tracker_body_eq(a: &OracleOpponentTracker, b: &OracleOpponentTracker) -> bool {
    a.cards == b.cards
        && a.groups == b.groups
        && a.godfrey_cards == b.godfrey_cards
        && a.counts == b.counts
}

fn opponent_tracker_packages_empty(a: &OracleOpponentTracker, b: &OracleOpponentTracker) -> bool {
    a.package_cards.is_empty()
        && a.package_label.is_empty()
        && b.package_cards.is_empty()
        && b.package_label.is_empty()
}

fn core_entity_eq(a: &OracleEntity, b: &OracleEntity) -> bool {
    a.id == b.id
        && a.zone == b.zone
        && a.zone_pos == b.zone_pos
        && a.controller == b.controller
        && a.original_zone == b.original_zone
        && a.original_controller == b.original_controller
        && a.was_shuffled_into_deck == b.was_shuffled_into_deck
        && a.was_set_aside_at_setup == b.was_set_aside_at_setup
}

/// 比对 `header` 记录（快路径直接 typed `==`，不等时才转 `Value`）。
pub fn compare_header(
    oracle: &OracleHeader,
    rust: &OracleHeader,
    scope: &DiffScope,
    loc: DiffLocation<'_>,
    all: bool,
    out: &mut Vec<FieldDiff>,
) {
    if !scope.includes_section("header") {
        return;
    }
    if oracle == rust {
        return;
    }
    let ov = serde_json::to_value(oracle).unwrap_or(Value::Null);
    let rv = serde_json::to_value(rust).unwrap_or(Value::Null);
    diff_values("header", &ov, &rv, scope, loc, all, out);
}

/// 比对状态快照记录（按 `scope` 只比对受管面板；快路径零 `Value` 分配）。
pub fn compare_state(
    oracle: &OracleState,
    rust: &OracleState,
    scope: &DiffScope,
    loc: DiffLocation<'_>,
    all: bool,
    out: &mut Vec<FieldDiff>,
) {
    compare_state_with(oracle, rust, None, scope, loc, all, out);
}

/// 同 [`compare_state`]；`counters` 有值时代替 `rust` 的计数器投影（登记过的偏差已经放行过的那份）。
pub(crate) fn compare_state_with(
    oracle: &OracleState,
    rust: &OracleState,
    counters: Option<&PanelValue>,
    scope: &DiffScope,
    loc: DiffLocation<'_>,
    all: bool,
    out: &mut Vec<FieldDiff>,
) {
    let rust_panel = |panel: &str| {
        counters
            .filter(|_| panel == COUNTERS_PANEL)
            .or_else(|| rust.stage3.get(panel))
    };
    // 1. 快速 typed 相等判定：完全相等直接返回。
    let mut all_eq = true;
    if scope.includes_section("segment") && oracle.segment != rust.segment {
        all_eq = false;
    }
    if all_eq && scope.includes_section("turn") && oracle.turn != rust.turn {
        all_eq = false;
    }
    if all_eq && scope.includes_section("step") && oracle.step != rust.step {
        all_eq = false;
    }
    if all_eq && scope.includes_section("entities") {
        let entities_eq = if scope.entity_core_only() {
            oracle.entities.len() == rust.entities.len()
                && oracle
                    .entities
                    .iter()
                    .zip(&rust.entities)
                    .all(|(a, b)| core_entity_eq(a, b))
        } else {
            oracle.entities == rust.entities
        };
        if !entities_eq {
            all_eq = false;
        }
    }
    if all_eq
        && scope.includes_section("opponent_hand")
        && oracle.opponent_hand != rust.opponent_hand
    {
        all_eq = false;
    }
    if all_eq
        && scope.includes_section("player_tracker")
        && oracle.player_tracker != rust.player_tracker
    {
        all_eq = false;
    }
    if all_eq
        && scope.includes_section("opponent_tracker")
        && (!opponent_tracker_body_eq(&oracle.opponent_tracker, &rust.opponent_tracker)
            || !opponent_tracker_packages_empty(&oracle.opponent_tracker, &rust.opponent_tracker))
    {
        all_eq = false;
    }
    let stage3 = scope.unexcluded_panels();
    if all_eq
        && stage3
            .iter()
            .any(|&p| scope.compares_stage3_panel(p) && oracle.stage3.get(p) != rust_panel(p))
    {
        all_eq = false;
    }
    if all_eq {
        return;
    }

    // 2. 慢路径：按字典序逐面板转 Value 定位差异（只在字段不等的面板上序列化）。
    let start_len = out.len();
    let stop = |out: &[FieldDiff]| !all && out.len() > start_len;

    if scope.includes_section("entities") && !stop(out) {
        let eq = if scope.entity_core_only() {
            oracle.entities.len() == rust.entities.len()
                && oracle
                    .entities
                    .iter()
                    .zip(&rust.entities)
                    .all(|(a, b)| core_entity_eq(a, b))
        } else {
            oracle.entities == rust.entities
        };
        if !eq {
            let (ov, rv) = if scope.entity_core_only() {
                let oa: Vec<CoreEntityRef<'_>> = oracle.entities.iter().map(Into::into).collect();
                let ra: Vec<CoreEntityRef<'_>> = rust.entities.iter().map(Into::into).collect();
                (
                    serde_json::to_value(oa).unwrap_or(Value::Null),
                    serde_json::to_value(ra).unwrap_or(Value::Null),
                )
            } else {
                (
                    serde_json::to_value(&oracle.entities).unwrap_or(Value::Null),
                    serde_json::to_value(&rust.entities).unwrap_or(Value::Null),
                )
            };
            diff_values("entities", &ov, &rv, scope, loc, all, out);
        }
    }

    if scope.includes_section("opponent_hand")
        && !stop(out)
        && oracle.opponent_hand != rust.opponent_hand
    {
        let ov = serde_json::to_value(&oracle.opponent_hand).unwrap_or(Value::Null);
        let rv = serde_json::to_value(&rust.opponent_hand).unwrap_or(Value::Null);
        diff_values("opponent_hand", &ov, &rv, scope, loc, all, out);
    }

    if scope.includes_section("opponent_tracker") && !stop(out) {
        if !opponent_tracker_body_eq(&oracle.opponent_tracker, &rust.opponent_tracker) {
            let ov = serde_json::to_value(OpponentTrackerBodyRef::from(&oracle.opponent_tracker))
                .unwrap_or(Value::Null);
            let rv = serde_json::to_value(OpponentTrackerBodyRef::from(&rust.opponent_tracker))
                .unwrap_or(Value::Null);
            diff_values("opponent_tracker", &ov, &rv, scope, loc, all, out);
        }
        // README §4.1：构筑下 opponent_tracker.package_cards / package_label 恒为 [] / ""，直接断言。
        if !stop(out)
            && (!oracle.opponent_tracker.package_cards.is_empty()
                || !rust.opponent_tracker.package_cards.is_empty())
        {
            let ov = if oracle.opponent_tracker.package_cards.is_empty() {
                "[]".to_owned()
            } else {
                format!(
                    "[] (oracle 违反构筑不变式: {})",
                    compact_json(
                        &serde_json::to_value(&oracle.opponent_tracker.package_cards)
                            .unwrap_or(Value::Null)
                    )
                )
            };
            let rv = compact_json(
                &serde_json::to_value(&rust.opponent_tracker.package_cards).unwrap_or(Value::Null),
            );
            push_diff(
                "opponent_tracker.package_cards".to_owned(),
                ov,
                rv,
                scope,
                loc,
                out,
            );
        }
        if !stop(out)
            && (!oracle.opponent_tracker.package_label.is_empty()
                || !rust.opponent_tracker.package_label.is_empty())
        {
            let ov = if oracle.opponent_tracker.package_label.is_empty() {
                "\"\"".to_owned()
            } else {
                format!(
                    "\"\" (oracle 违反构筑不变式: {})",
                    compact_json(&Value::from(oracle.opponent_tracker.package_label.as_str()))
                )
            };
            let rv = compact_json(&Value::from(rust.opponent_tracker.package_label.as_str()));
            push_diff(
                "opponent_tracker.package_label".to_owned(),
                ov,
                rv,
                scope,
                loc,
                out,
            );
        }
    }

    if scope.includes_section("player_tracker")
        && !stop(out)
        && oracle.player_tracker != rust.player_tracker
    {
        let ov = serde_json::to_value(&oracle.player_tracker).unwrap_or(Value::Null);
        let rv = serde_json::to_value(&rust.player_tracker).unwrap_or(Value::Null);
        diff_values("player_tracker", &ov, &rv, scope, loc, all, out);
    }

    if scope.includes_section("segment") && !stop(out) && oracle.segment != rust.segment {
        let ov = Value::from(oracle.segment);
        let rv = Value::from(rust.segment);
        diff_values("segment", &ov, &rv, scope, loc, all, out);
    }

    if scope.includes_section("step") && !stop(out) && oracle.step != rust.step {
        let ov = Value::from(oracle.step.as_str());
        let rv = Value::from(rust.step.as_str());
        diff_values("step", &ov, &rv, scope, loc, all, out);
    }

    if scope.includes_section("turn") && !stop(out) && oracle.turn != rust.turn {
        let ov = Value::from(oracle.turn);
        let rv = Value::from(rust.turn);
        diff_values("turn", &ov, &rv, scope, loc, all, out);
    }

    // 3. 已摘除的阶段 3 投影（排在阶段 2 面板之后）：引擎没投影的项按 `null` 比。
    for panel in stage3 {
        if stop(out) || !scope.compares_stage3_panel(panel) {
            continue;
        }
        let (o, r) = (oracle.stage3.get(panel), rust_panel(panel));
        if o == r {
            continue;
        }
        let json = |v: Option<&PanelValue>| v.map_or(Value::Null, |v| v.to_json().into_owned());
        diff_values(panel, &json(o), &json(r), scope, loc, all, out);
    }
}

/// 比对 `game_end_summary` 记录。
pub fn compare_game_end_summary(
    oracle: &OracleGameEndSummary,
    rust: &OracleGameEndSummary,
    scope: &DiffScope,
    loc: DiffLocation<'_>,
    all: bool,
    out: &mut Vec<FieldDiff>,
) {
    if !scope.includes_section("game_end_summary") {
        return;
    }
    if oracle == rust {
        return;
    }
    let ov = serde_json::to_value(oracle).unwrap_or(Value::Null);
    let rv = serde_json::to_value(rust).unwrap_or(Value::Null);
    diff_values("game_end_summary", &ov, &rv, scope, loc, all, out);
}

/// 比对 `rewind` 标记与 `RewindEvent`。
pub fn compare_rewind(
    oracle: &OracleRewind,
    rust: &OracleRewind,
    scope: &DiffScope,
    loc: DiffLocation<'_>,
    all: bool,
    out: &mut Vec<FieldDiff>,
) {
    if !scope.includes_section("rewind") {
        return;
    }
    if oracle == rust {
        return;
    }
    let ov = serde_json::to_value(oracle).unwrap_or(Value::Null);
    let rv = serde_json::to_value(rust).unwrap_or(Value::Null);
    diff_values("rewind", &ov, &rv, scope, loc, all, out);
}

fn push_diff(
    path: String,
    ov: String,
    rv: String,
    scope: &DiffScope,
    loc: DiffLocation<'_>,
    out: &mut Vec<FieldDiff>,
) {
    if !scope.matches_field_path(&path) {
        return;
    }
    out.push(FieldDiff {
        segment: loc.segment,
        kind: loc.kind.to_owned(),
        source_file: loc.source_file.to_owned(),
        line_no: loc.line_no,
        field_path: path,
        oracle_val: ov,
        rust_val: rv,
        log_line: None,
    });
}

fn diff_values(
    path: &str,
    oracle: &Value,
    rust: &Value,
    scope: &DiffScope,
    loc: DiffLocation<'_>,
    all: bool,
    out: &mut Vec<FieldDiff>,
) {
    let start_len = out.len();
    if oracle == rust {
        return;
    }
    match (oracle, rust) {
        (Value::Object(oa), Value::Object(ra)) => {
            // serde_json::Map 使用 BTreeMap，键已排序；归并遍历两边所有键。
            let mut keys: Vec<&str> = oa.keys().chain(ra.keys()).map(String::as_str).collect();
            keys.sort_unstable();
            keys.dedup();
            for k in keys {
                if !all && out.len() > start_len {
                    return;
                }
                let child = format!("{path}.{k}");
                match (oa.get(k), ra.get(k)) {
                    (Some(a), Some(b)) => diff_values(&child, a, b, scope, loc, all, out),
                    (Some(a), None) => {
                        push_diff(
                            child,
                            compact_json(a),
                            "<missing>".to_owned(),
                            scope,
                            loc,
                            out,
                        );
                    }
                    (None, Some(b)) => {
                        push_diff(
                            child,
                            "<missing>".to_owned(),
                            compact_json(b),
                            scope,
                            loc,
                            out,
                        );
                    }
                    (None, None) => {}
                }
            }
        }
        (Value::Array(oa), Value::Array(ra)) => {
            let common = oa.len().min(ra.len());
            for i in 0..common {
                if !all && out.len() > start_len {
                    return;
                }
                if oa[i] != ra[i] {
                    let child = format!("{path}[{i}]");
                    diff_values(&child, &oa[i], &ra[i], scope, loc, all, out);
                }
            }
            if oa.len() != ra.len() && (all || out.len() == start_len) {
                let len_path = format!("{path}.len");
                push_diff(
                    len_path,
                    oa.len().to_string(),
                    ra.len().to_string(),
                    scope,
                    loc,
                    out,
                );
            }
        }
        _ => {
            push_diff(
                path.to_owned(),
                compact_json(oracle),
                compact_json(rust),
                scope,
                loc,
                out,
            );
        }
    }
}

fn compact_json(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "<serialize-error>".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::StagePreset;

    #[test]
    fn core_preset_ignores_non_core_entity_fields() {
        let mut o = OracleState::default();
        o.entities.push(OracleEntity {
            id: 1,
            card_id: "CS2_231".to_owned(),
            latest_card_id: "CS2_231".to_owned(),
            zone: "HAND".to_owned(),
            zone_pos: 1,
            controller: 1,
            original_zone: Some("DECK".to_owned()),
            original_controller: 1,
            created: true,
            hidden: true,
            ..Default::default()
        });
        let mut r = o.clone();
        r.entities[0].card_id = String::new();
        r.entities[0].created = false;
        r.entities[0].hidden = false;

        let loc = DiffLocation {
            segment: 0,
            kind: "block_end",
            source_file: "Power.log",
            line_no: 100,
        };
        let core = DiffScope {
            preset: StagePreset::Stage2Core,
            ..Default::default()
        };
        let mut diffs = Vec::new();
        compare_state(&o, &r, &core, loc, true, &mut diffs);
        assert!(diffs.is_empty(), "2-core 不应报非基础字段差异：{diffs:?}");

        let entities = DiffScope {
            preset: StagePreset::Stage2Entities,
            ..Default::default()
        };
        compare_state(&o, &r, &entities, loc, false, &mut diffs);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].field_path, "entities[0].card_id");
    }

    #[test]
    fn array_length_mismatch_reports_len_cleanly() {
        let mut o = OracleState::default();
        o.entities.push(OracleEntity {
            id: 1,
            ..Default::default()
        });
        o.entities.push(OracleEntity {
            id: 2,
            ..Default::default()
        });
        let r = OracleState::default();
        let loc = DiffLocation {
            segment: 0,
            kind: "setup",
            source_file: "Power.log",
            line_no: 10,
        };
        let mut diffs = Vec::new();
        compare_state(&o, &r, &DiffScope::full_phase2(), loc, false, &mut diffs);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].field_path, "entities.len");
        assert_eq!(diffs[0].oracle_val, "2");
        assert_eq!(diffs[0].rust_val, "0");
    }

    #[test]
    fn opponent_tracker_package_fields_are_asserted_empty_even_when_equal() {
        let mut s = OracleState::default();
        s.opponent_tracker.package_cards.push(OracleCardRow {
            card_id: "CS2_231".to_owned(),
            count: 1,
            ..Default::default()
        });
        s.opponent_tracker.package_label = "Package".to_owned();

        let loc = DiffLocation {
            segment: 0,
            kind: "setup",
            source_file: "Power.log",
            line_no: 10,
        };
        let mut diffs = Vec::new();
        // 即使两侧都填了相同非空值，直接断言构筑不变式 [] / "" 也必须报错。
        compare_state(&s, &s, &DiffScope::full_phase2(), loc, true, &mut diffs);
        assert_eq!(diffs.len(), 2, "期望同时报 package_cards 与 package_label");
        assert_eq!(diffs[0].field_path, "opponent_tracker.package_cards");
        assert_eq!(diffs[1].field_path, "opponent_tracker.package_label");

        // 仅 Rust 侧非空时，oracle_val 明确提示期望 [] / ""。
        let oracle_empty = OracleState::default();
        let mut rust_only = Vec::new();
        compare_state(
            &oracle_empty,
            &s,
            &DiffScope::full_phase2(),
            loc,
            true,
            &mut rust_only,
        );
        assert_eq!(rust_only.len(), 2);
        assert_eq!(rust_only[0].oracle_val, "[]");
        assert_eq!(rust_only[1].oracle_val, "\"\"");
    }

    #[test]
    fn stage3_panels_enter_the_diff_only_when_unexcluded() {
        use crate::record::Stage3Panels;
        use std::collections::BTreeSet;

        let loc = DiffLocation {
            segment: 0,
            kind: "block_end",
            source_file: "Power.log",
            line_no: 7,
        };
        // Oracle 一侧带上摘除后的值；引擎一侧没有投影 active_effects。
        let same = [
            (
                "secrets",
                serde_json::json!({"active": [], "secret_list": []}).into(),
            ),
            (
                "counters",
                serde_json::json!({"player": [], "opponent": []}).into(),
            ),
        ];
        let mut oracle_side = same.to_vec();
        oracle_side.push(("active_effects", serde_json::json!({"player": []}).into()));
        let o = OracleState {
            stage3: Stage3Panels(oracle_side),
            ..OracleState::default()
        };
        let r = OracleState {
            stage3: Stage3Panels(same.to_vec()),
            ..OracleState::default()
        };

        // 默认口径：阶段 3 投影里只比已摘除的，别的不在范围内，零差异。
        let mut diffs = Vec::new();
        compare_state(&o, &r, &DiffScope::full_phase2(), loc, true, &mut diffs);
        assert!(diffs.is_empty(), "默认口径不应比其余阶段 3 投影：{diffs:?}");

        // --unexclude：只有点名的进入对账，引擎缺项按 null 报。
        let effects = DiffScope {
            unexcluded: BTreeSet::from(["active_effects".to_owned()]),
            ..DiffScope::full_phase2()
        };
        let mut diffs = Vec::new();
        compare_state(&o, &r, &effects, loc, true, &mut diffs);
        assert_eq!(diffs.len(), 1, "{diffs:?}");
        assert_eq!(diffs[0].field_path, "active_effects");
        assert_eq!(diffs[0].rust_val, "null");

        // 3-full：全部已摘除投影都比；值相等时不报。
        let full3 = DiffScope {
            preset: StagePreset::Stage3Full,
            ..DiffScope::default()
        };
        let mut diffs = Vec::new();
        compare_state(&o, &r, &full3, loc, true, &mut diffs);
        let paths: Vec<&str> = diffs.iter().map(|d| d.field_path.as_str()).collect();
        assert_eq!(paths, vec!["active_effects"]);
        let mut diffs = Vec::new();
        compare_state(&o, &o.clone(), &full3, loc, true, &mut diffs);
        assert!(diffs.is_empty());
    }

    /// T3-03 C3：默认口径下，计数器投影缺失、任一字段不同都必须报出来。
    #[test]
    fn counters_diffs_are_reported_in_the_default_scope() {
        use crate::record::Stage3Panels;
        use serde_json::{Value, json};

        let loc = DiffLocation {
            segment: 0,
            kind: "block_end",
            source_file: "Power.log",
            line_no: 7,
        };
        let state = |v: Value| OracleState {
            stage3: Stage3Panels(vec![(
                "counters",
                PanelValue::Counters(serde_json::from_value(v).expect("计数器 JSON")),
            )]),
            ..OracleState::default()
        };
        let good = json!({
            "player": [{
                "id": "FatigueCounter", "visible": true, "has_value": true,
                "value": "2", "sort_value": 1, "cards_to_display": ["RLK_110"],
            }],
            "opponent": [],
        });
        let run = |rust: &OracleState| {
            let mut diffs = Vec::new();
            let scope = DiffScope::full_phase2();
            compare_state(&state(good.clone()), rust, &scope, loc, true, &mut diffs);
            diffs
        };
        assert!(run(&state(good.clone())).is_empty());

        let missing = run(&OracleState::default());
        assert_eq!(missing.len(), 1, "{missing:?}");
        assert_eq!(missing[0].field_path, "counters");
        assert_eq!(missing[0].rust_val, "null");

        for (field, wrong) in [
            ("id", json!("ColossusCounter")),
            ("visible", json!(false)),
            ("has_value", json!(false)),
            ("value", json!("3")),
            ("sort_value", json!(2)),
            ("cards_to_display", json!(["ONY_034"])),
        ] {
            let mut bad = good.clone();
            bad["player"][0][field] = wrong;
            let diffs = run(&state(bad));
            assert_eq!(diffs.len(), 1, "{field}：{diffs:?}");
            assert!(
                diffs[0]
                    .field_path
                    .starts_with(&format!("counters.player[0].{field}")),
                "{}",
                diffs[0].field_path
            );
        }

        // 少一个计数器也要报。
        let mut short = good.clone();
        short["player"] = json!([]);
        assert!(!run(&state(short)).is_empty());
    }

    /// T3-04 S3：默认口径下，奥秘投影缺失、任一字段不同都必须报出来。
    #[test]
    fn secret_diffs_are_reported_in_the_default_scope() {
        use crate::record::Stage3Panels;
        use serde_json::{Value, json};

        let loc = DiffLocation {
            segment: 0,
            kind: "block_end",
            source_file: "Power.log",
            line_no: 7,
        };
        let state = |v: Value| OracleState {
            stage3: Stage3Panels(vec![(
                "secrets",
                PanelValue::Secrets(serde_json::from_value(v).expect("奥秘 JSON")),
            )]),
            ..OracleState::default()
        };
        let good = json!({
            "active": [{
                "entity_id": 22, "card_class": "ROGUE", "candidates": ["LOOT_204", "LOOT_210"],
            }],
            "secret_list": [{
                "card_id": "LOOT_204", "count": 1, "cost": 2, "is_created": false,
                "zone_status": "none", "was_discarded": false, "highlight_in_hand": false,
                "jousted": false, "extra_info": null, "suffix": null,
            }],
        });
        let run = |rust: &OracleState| {
            let mut diffs = Vec::new();
            let scope = DiffScope::full_phase2();
            compare_state(&state(good.clone()), rust, &scope, loc, true, &mut diffs);
            diffs
        };
        assert!(run(&state(good.clone())).is_empty());

        let missing = run(&OracleState::default());
        assert_eq!(missing.len(), 1, "{missing:?}");
        assert_eq!(missing[0].field_path, "secrets");
        assert_eq!(missing[0].rust_val, "null");

        for (list, field, wrong) in [
            ("active", "entity_id", json!(23)),
            ("active", "card_class", Value::Null),
            ("active", "candidates", json!(["LOOT_204"])),
            ("active", "candidates", json!(["LOOT_210", "LOOT_204"])),
            ("secret_list", "card_id", json!("LOOT_210")),
            ("secret_list", "count", json!(2)),
            ("secret_list", "cost", json!(3)),
            ("secret_list", "is_created", json!(true)),
            ("secret_list", "zone_status", json!("burned")),
            ("secret_list", "highlight_in_hand", json!(true)),
            ("secret_list", "suffix", json!("(+1)")),
        ] {
            let mut bad = good.clone();
            bad[list][0][field] = wrong;
            let diffs = run(&state(bad));
            assert!(!diffs.is_empty(), "{list}.{field} 没报");
            assert!(
                diffs[0]
                    .field_path
                    .starts_with(&format!("secrets.{list}[0].{field}")),
                "{}",
                diffs[0].field_path
            );
        }

        // 少一个奥秘、少一行也要报。
        for list in ["active", "secret_list"] {
            let mut short = good.clone();
            short[list] = json!([]);
            let diffs = run(&state(short));
            assert_eq!(diffs[0].field_path, format!("secrets.{list}.len"));
        }
    }
}
