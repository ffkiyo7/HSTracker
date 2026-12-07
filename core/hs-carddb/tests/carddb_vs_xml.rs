//! `hs-carddb` 对照 `CardDefs.xml` 独立解析（见 `support/`）与 78 份 Golden Oracle。
//!
//! - 逐卡对照：XML 里每个 `<Entity>` 用参照实现算出“旧版会不会留下、留下的话各字段是多少”，
//!   和卡库逐卡逐字段比较。覆盖全部 23k+ 张（规格要求 500 张抽样 + 全部可收藏，这里取全集）。
//! - Oracle：全部 Oracle 里出现过的 card_id 都要查得到，查不到的必须逐个列在
//!   `tests/data/oracle_missing_card_ids.txt` 且确实是旧版也会丢的卡。GM7 未挂载时 skip 并警告。
//!
//! 找不到本地 `CardDefs.xml`（gitignored）时 skip 并警告。

mod support;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use hs_carddb::{CardIdx, db};
use support::{Expected, Swift, XEntity};

struct Reference {
    entities: Vec<XEntity>,
    swift: Swift,
}

fn reference() -> Option<&'static Reference> {
    static R: OnceLock<Option<Reference>> = OnceLock::new();
    R.get_or_init(|| {
        let build = db().build();
        let Some(path) = support::find_card_defs_xml(build) else {
            support::warn_skip(&format!(
                "找不到 build {build} 的 downloaded-frameworks/cards/{build}/CardDefs.xml（本仓库与主仓库都没有）"
            ));
            return None;
        };
        let xml = std::fs::read_to_string(&path).expect("读 CardDefs.xml");
        Some(Reference {
            entities: support::parse_xml(&xml),
            swift: Swift::load(),
        })
    })
    .as_ref()
}

#[test]
fn every_card_matches_independent_xml_parse() {
    let Some(r) = reference() else { return };
    let db = db();
    let kept: Vec<Expected> = r
        .entities
        .iter()
        .filter_map(|e| support::expected(&r.swift, e))
        .collect();
    assert_eq!(db.len(), kept.len(), "卡库卡数与参照实现不一致");

    let mut mismatches = Vec::new();
    for (i, want) in kept.iter().enumerate() {
        let got = support::actual(&db.card(CardIdx(i as u32)));
        if got != *want {
            mismatches.push(format!("#{i}\n  want {want:?}\n  got  {got:?}"));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} 张卡不一致，前 5 张：\n{}",
        mismatches.len(),
        mismatches[..mismatches.len().min(5)].join("\n")
    );

    // 被丢的卡在卡库里查不到（和旧版一样）
    let dropped: Vec<&XEntity> = r
        .entities
        .iter()
        .filter(|e| support::expected(&r.swift, e).is_none())
        .collect();
    for e in &dropped {
        assert_eq!(
            db.by_card_id(&e.card_id),
            None,
            "被丢的 {} 不应查得到",
            e.card_id
        );
    }

    let collectible = kept.iter().filter(|c| c.bools["collectible"]).count();
    assert_eq!(db.collectible().count(), collectible);
    // 覆盖面自检：确实比到了每个字段的非默认值
    let distinct = |f: &dyn Fn(&Expected) -> bool| kept.iter().filter(|c| f(c)).count();
    for (what, n) in [
        ("races", distinct(&|c| !c.races.is_empty())),
        ("race_tags", distinct(&|c| !c.race_tags.is_empty())),
        ("mechanics", distinct(&|c| !c.mechanics.is_empty())),
        ("faction", distinct(&|c| c.faction.is_some())),
        ("tourist", distinct(&|c| c.ints["tourist"] != 0)),
        (
            "zilliax_functional",
            distinct(&|c| c.bools["zilliax_functional"]),
        ),
        (
            "zilliax_cosmetic",
            distinct(&|c| c.bools["zilliax_cosmetic"]),
        ),
        ("hide_stats", distinct(&|c| c.bools["hide_stats"])),
        ("spell_school", distinct(&|c| c.ints["spell_school"] != 0)),
        (
            "multi_class_group",
            distinct(&|c| c.ints["multi_class_group"] != 0),
        ),
        ("is_standard", distinct(&|c| c.bools["is_standard"])),
        ("overload", distinct(&|c| c.ints["overload"] != 0)),
        ("name_zh=unknown", distinct(&|c| c.name_zh == "unknown")),
    ] {
        assert!(n > 0, "参照数据里没有任何卡带 {what}，对照没覆盖到该字段");
    }
    eprintln!(
        "逐卡对照：XML {} 个 Entity，卡库 {} 张全部一致（可收藏 {}），旧版同样丢弃 {} 张",
        r.entities.len(),
        kept.len(),
        collectible,
        dropped.len()
    );
}

// ------------------------------------------------------------ Oracle ----

fn is_card_key(k: &str) -> bool {
    k == "card_id"
        || k.ends_with("_card_id")
        || k.ends_with("_card_ids")
        || k.ends_with("_card_ids_sorted")
        || k == "cards_to_display"
        || k == "candidates"
}

fn unescape_json(raw: &[u8]) -> String {
    let s = std::str::from_utf8(raw).expect("Oracle 不是 UTF-8");
    if !s.contains('\\') {
        return s.to_owned();
    }
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next().expect("转义截断") {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'u' => {
                let hex: String = it.by_ref().take(4).collect();
                let cp = u32::from_str_radix(&hex, 16).expect("\\u");
                // 卡牌 id 不含代理对；碰到就用替换字符，不影响判断
                out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
            }
            other => out.push(other),
        }
    }
    out
}

/// 逐字节扫 JSONL：收集键名像卡牌 id 的字符串值（含数组里的）。
fn scan_card_ids(data: &[u8], out: &mut BTreeSet<String>) {
    // 容器栈：true = 数组；数组同时记录它的键是否像卡牌 id
    let mut stack: Vec<(bool, bool)> = Vec::new();
    let mut key_is_card = false;
    let mut i = 0;
    while i < data.len() {
        match data[i] {
            b'"' => {
                let start = i + 1;
                let mut j = start;
                while data[j] != b'"' {
                    j += if data[j] == b'\\' { 2 } else { 1 };
                }
                let raw = &data[start..j];
                i = j + 1;
                while i < data.len() && data[i].is_ascii_whitespace() {
                    i += 1;
                }
                let in_object = matches!(stack.last(), Some((false, _)));
                if in_object && i < data.len() && data[i] == b':' {
                    key_is_card = is_card_key(std::str::from_utf8(raw).unwrap_or(""));
                    i += 1;
                    continue;
                }
                let card = match stack.last() {
                    Some(&(true, card_list)) => card_list,
                    _ => key_is_card,
                };
                if card && !raw.is_empty() {
                    out.insert(unescape_json(raw));
                }
                continue;
            }
            b'[' => {
                let card_list = matches!(stack.last(), Some((false, _))) && key_is_card;
                stack.push((true, card_list));
            }
            b'{' => {
                stack.push((false, false));
                key_is_card = false;
            }
            b']' | b'}' => {
                stack.pop();
                key_is_card = false;
            }
            b'\n' => {
                stack.clear();
                key_is_card = false;
            }
            _ => {}
        }
        i += 1;
    }
}

/// Oracle 导出器给“由某卡生成”的实体写的合成 id：`CREATED_BY_{"originalCardId":"X",...}`。
/// 它本身不是卡（旧版 `Cards.by(cardId:)` 同样查不到），改查里面的 originalCardId。
fn resolve_synthetic(id: &str) -> Option<String> {
    let Some(json) = id.strip_prefix("CREATED_BY_") else {
        return Some(id.to_owned());
    };
    let key = "\"originalCardId\":\"";
    let at = json.find(key)? + key.len();
    let end = json[at..].find('"')? + at;
    let inner = &json[at..end];
    (!inner.is_empty()).then(|| inner.to_owned())
}

fn oracle_dir() -> PathBuf {
    std::env::var_os("HSTRACKER_ORACLE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Volumes/GM7/hstracker-corpus/oracle"))
}

#[test]
#[ignore = "全量档：扫描 78 份 Oracle（933 MB），由 scripts/test.sh 执行"]
fn every_oracle_card_id_resolves() {
    let dir = oracle_dir().join("games");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        support::warn_skip(&format!(
            "GM7 未挂载或 Oracle 语料缺失（{}），Oracle card_id 覆盖测试未运行",
            dir.display()
        ));
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 78, "Oracle 应有 78 份 JSONL");

    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = files.len().div_ceil(threads);
    let ids: BTreeSet<String> = std::thread::scope(|s| {
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    let mut set = BTreeSet::new();
                    for f in part {
                        let data = std::fs::read(f).expect("读 Oracle");
                        scan_card_ids(&data, &mut set);
                    }
                    set
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("扫描线程"))
            .collect()
    });
    let resolved: BTreeSet<String> = ids.iter().filter_map(|id| resolve_synthetic(id)).collect();
    assert!(
        resolved.len() > 1000,
        "Oracle 只扫到 {} 个 card_id，扫描器可能坏了",
        resolved.len()
    );

    let db = db();
    let missing: BTreeSet<&str> = resolved
        .iter()
        .filter(|id| db.by_card_id(id).is_none())
        .map(String::as_str)
        .collect();

    let listed_text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/oracle_missing_card_ids.txt"),
    )
    .expect("读 oracle_missing_card_ids.txt");
    let listed: BTreeMap<&str, i32> = listed_text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut cols = l.split('\t');
            (
                cols.next().unwrap(),
                cols.next().unwrap().parse().expect("CARD_SET 列"),
            )
        })
        .collect();
    let listed_ids: BTreeSet<&str> = listed.keys().copied().collect();
    assert_eq!(
        missing, listed_ids,
        "Oracle 里查不到的 card_id 与 tests/data/oracle_missing_card_ids.txt 不一致"
    );

    // 列表里的每一张都必须是旧版也会丢的卡
    if let Some(r) = reference() {
        let by_id: HashSet<&str> = listed_ids.iter().copied().collect();
        let mut seen = 0;
        for e in r
            .entities
            .iter()
            .filter(|e| by_id.contains(e.card_id.as_str()))
        {
            seen += 1;
            assert!(
                support::expected(&r.swift, e).is_none(),
                "{} 列为“旧版也查不到”，但参照实现会保留它",
                e.card_id
            );
            let set = e
                .tags
                .iter()
                .find(|&&(id, _, refd)| !refd && i64::from(id) == r.swift.tag["card_set"])
                .map(|t| t.1);
            assert_eq!(
                set,
                Some(listed[e.card_id.as_str()]),
                "{} 的 CARD_SET 列不对",
                e.card_id
            );
        }
        assert_eq!(seen, listed_ids.len(), "列表里有 XML 中不存在的卡");
    }
    eprintln!(
        "Oracle：{} 份语料，{} 个不同 card_id（合成 CREATED_BY_ 已展开为 originalCardId），查不到 {} 个且均已登记",
        files.len(),
        resolved.len(),
        missing.len()
    );
}

#[test]
fn json_scanner_handles_nesting_and_escapes() {
    let mut set = BTreeSet::new();
    scan_card_ids(
        br#"{"card_id":"A_1","name":"B_2","related":{"related_card_ids":["C_3","D_4"],"x":["E_5"]},"latest_card_id":"CREATED_BY_{\"originalCardId\":\"F_6\",\"tags\":[]}","candidates":[],"cards_to_display":["G_7"],"n":{"card_id":""}}
{"zone":"HAND","creator_card_id":"H_8"}"#,
        &mut set,
    );
    let got: Vec<&str> = set.iter().map(String::as_str).collect();
    assert_eq!(
        got,
        [
            "A_1",
            "CREATED_BY_{\"originalCardId\":\"F_6\",\"tags\":[]}",
            "C_3",
            "D_4",
            "G_7",
            "H_8"
        ]
    );
    assert_eq!(resolve_synthetic(got[1]).as_deref(), Some("F_6"));
}
