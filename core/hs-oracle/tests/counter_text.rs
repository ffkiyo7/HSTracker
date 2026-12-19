//! 计数器中文渲染用的译文与 `Localizable.xcstrings` 的 zh-Hans 逐条一致（只读，不改 xcstrings）。
//!
//! 放在这里而不是 `hs-rules`：`hs-rules` 没有 JSON 依赖。

use std::path::Path;

use hs_carddb::{Race, SpellSchool};
use hs_rules::counters::{CounterValue, MINION_TYPES, text};

#[test]
fn terms_match_the_xcstrings() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("仓库根");
    let read = |rel: &str| {
        std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("读 {rel}：{e}"))
    };
    let catalog: serde_json::Value =
        serde_json::from_str(&read("Translations/macOS/Localizable.xcstrings")).expect("JSON");
    assert!(text::TERMS.is_sorted_by(|a, b| a.0 < b.0), "按 key 二分");
    for (key, zh) in text::TERMS {
        let unit = &catalog["strings"][*key]["localizations"]["zh-Hans"]["stringUnit"]["value"];
        assert_eq!(unit.as_str(), Some(*zh), "{key}");
    }
    // 反过来：旧计数器 `valueToShow` 里写死的 key 都在表里（名字那一条除外，归界面）
    let dir = "HSTracker/Hearthstone/CounterSystem/Counters";
    let mut used = 0;
    for entry in std::fs::read_dir(root.join(dir)).expect("读目录") {
        let path = entry.unwrap().path();
        let code = std::fs::read_to_string(&path).unwrap();
        let mut in_name = false;
        for line in code.lines() {
            if line.contains("override var ") || line.contains("func ") {
                in_name = line.contains("var localizedName");
            }
            let Some((_, rest)) = line.split_once("String.localizedString(\"") else {
                continue;
            };
            let key = rest.split('"').next().unwrap();
            if !in_name {
                assert!(
                    text::TERMS.iter().any(|(k, _)| *k == key),
                    "{path:?}：{key}"
                );
                used += 1;
            }
        }
    }
    assert_eq!(used, 10, "旧代码里数值文字用到的 key");
}

#[test]
fn every_minion_type_and_spell_school_has_a_name() {
    for r in MINION_TYPES.into_iter().chain([Race::All]) {
        assert!(!text::race_name(r).is_empty(), "{r:?}");
    }
    let schools = (1..=8).fold(0u16, |m, v| m | 1 << v);
    let all = text::render(&CounterValue::SpellSchools(schools));
    assert_eq!(all.split(", ").count(), 8, "{all}");
    let frost = 1 << SpellSchool::Frost.to_u32();
    assert_eq!(text::render(&CounterValue::SpellSchools(frost)), "冰霜");
}
