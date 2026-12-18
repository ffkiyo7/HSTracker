//! T3-01 盘点校验：`rules/inventory.toml` 与 `HSTracker/Hearthstone/` 下实际 `.swift` 文件逐个比对。
//!
//! - 合成数据的抓错单测（删一条 / 多一条 / 重复 / 非法 `layer` / 不存在的卡 id……）留在快档；
//! - 真实目录树 + `CardDefs.bin` 的全量比对标 `#[ignore]`，经 `scripts/test.sh` 第 3 步
//!   （`scripts/build-rust.sh test -- --ignored`）执行，不占快档 3 s 预算。
//!
//! 工作区没有 TOML 解析库（不新增依赖），这里手写一个受限子集：`#` 注释、`[[rule]]` / `[[aux]]` 表头、
//! `key = "字符串"` / `key = ["字符串", …]`（单行）/ `key = true|false`。超出子集一律报错。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// 盘点范围：关联卡系统逐文件归层。
const RULE_ROOT: &str = "HSTracker/Hearthstone/RelatedCardsSystem";
/// 盘点范围：只列文件级清单、不归层。
const AUX_ROOTS: &[&str] = &[
    "HSTracker/Hearthstone/CounterSystem",
    "HSTracker/Hearthstone/Secrets",
    "HSTracker/Hearthstone/EffectSystem",
];

const RULE_KINDS: &[&str] = &["card", "base", "infra"];
const LAYERS: &[&str] = &["L1", "L2", "L3", "infra"];
const RULE_FIELDS: &[&str] = &[
    "related_cards",
    "highlights",
    "opponent_tracker.related_cards",
    "secrets",
];
const PROTOCOLS: &[&str] = &[
    "ICard",
    "ICardWithRelatedCards",
    "ICardWithHighlight",
    "ICardGenerator",
    "ISpellSchoolTutor",
    "ICardWithRelatedCardsSummary",
    "ICardWithDynamicRelatedCardsSummary",
];
const AUX_KINDS: &[&str] = &["counter", "skip", "secret", "effect", "infra"];
const AUX_FIELDS: &[&str] = &["counters", "secrets", "active_effects"];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Str(String),
    Arr(Vec<String>),
    Bool(bool),
}

#[derive(Debug, Clone)]
struct Table {
    header: String,
    line: usize,
    kv: BTreeMap<String, (usize, Value)>,
}

fn parse_string(s: &str, line: usize) -> Result<(String, &str), String> {
    let mut chars = s.char_indices();
    match chars.next() {
        Some((_, '"')) => {}
        _ => return Err(format!("第 {line} 行：字符串必须以 \" 开头")),
    }
    let mut out = String::new();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Ok((out, &s[i + 1..])),
            '\\' => match chars.next() {
                Some((_, '"')) => out.push('"'),
                Some((_, '\\')) => out.push('\\'),
                Some((_, 'n')) => out.push('\n'),
                Some((_, 't')) => out.push('\t'),
                _ => return Err(format!("第 {line} 行：不支持的转义")),
            },
            c => out.push(c),
        }
    }
    Err(format!("第 {line} 行：字符串没有闭合"))
}

fn strip_comment(rest: &str, line: usize) -> Result<(), String> {
    let rest = rest.trim();
    if rest.is_empty() || rest.starts_with('#') {
        Ok(())
    } else {
        Err(format!("第 {line} 行：值后面有多余内容 {rest:?}"))
    }
}

fn parse_value(raw: &str, line: usize) -> Result<Value, String> {
    let raw = raw.trim_start();
    if raw.starts_with('"') {
        let (s, rest) = parse_string(raw, line)?;
        strip_comment(rest, line)?;
        return Ok(Value::Str(s));
    }
    if let Some(mut rest) = raw.strip_prefix('[') {
        let mut items = Vec::new();
        loop {
            rest = rest.trim_start();
            if let Some(after) = rest.strip_prefix(']') {
                strip_comment(after, line)?;
                return Ok(Value::Arr(items));
            }
            let (s, after) = parse_string(rest, line)?;
            items.push(s);
            let after = after.trim_start();
            if let Some(a) = after.strip_prefix(',') {
                rest = a;
            } else if after.starts_with(']') {
                rest = after;
            } else {
                return Err(format!(
                    "第 {line} 行：数组元素之间要用逗号分隔（只支持单行字符串数组）"
                ));
            }
        }
    }
    for (lit, b) in [("true", true), ("false", false)] {
        if let Some(rest) = raw.strip_prefix(lit) {
            strip_comment(rest, line)?;
            return Ok(Value::Bool(b));
        }
    }
    Err(format!(
        "第 {line} 行：不支持的值 {raw:?}（只支持字符串、字符串数组、布尔）"
    ))
}

fn parse_toml_subset(text: &str) -> Result<Vec<Table>, String> {
    let mut tables: Vec<Table> = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = idx + 1;
        let t = raw.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(h) = t.strip_prefix("[[") {
            let Some(name) = h.strip_suffix("]]") else {
                return Err(format!("第 {line} 行：表头格式应为 [[name]]"));
            };
            tables.push(Table {
                header: name.trim().to_owned(),
                line,
                kv: BTreeMap::new(),
            });
            continue;
        }
        if t.starts_with('[') {
            return Err(format!("第 {line} 行：只支持 [[rule]] / [[aux]] 数组表"));
        }
        let Some((k, v)) = t.split_once('=') else {
            return Err(format!("第 {line} 行：应为 key = value"));
        };
        let key = k.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("第 {line} 行：非法键名 {key:?}"));
        }
        let Some(table) = tables.last_mut() else {
            return Err(format!(
                "第 {line} 行：键值对必须写在 [[rule]] / [[aux]] 之下"
            ));
        };
        let value = parse_value(v, line)?;
        if table.kv.insert(key.to_owned(), (line, value)).is_some() {
            return Err(format!("第 {line} 行：键 {key} 重复"));
        }
    }
    Ok(tables)
}

/// 盘点校验的结果统计。
#[derive(Debug, Default, PartialEq, Eq)]
struct Summary {
    rule_files: usize,
    by_layer: BTreeMap<String, usize>,
    by_kind: BTreeMap<String, usize>,
    card_ids: usize,
    unknown_card_ids: usize,
    uncertain: usize,
    aux_files: usize,
    aux_by_kind: BTreeMap<String, usize>,
}

fn get_str<'a>(t: &'a Table, key: &str, errs: &mut Vec<String>) -> Option<&'a str> {
    match t.kv.get(key) {
        Some((_, Value::Str(s))) => Some(s),
        Some((l, _)) => {
            errs.push(format!("第 {l} 行：{key} 应为字符串"));
            None
        }
        None => {
            errs.push(format!("第 {} 行起的 [[{}]]：缺少 {key}", t.line, t.header));
            None
        }
    }
}

fn get_arr<'a>(t: &'a Table, key: &str, errs: &mut Vec<String>) -> Option<&'a [String]> {
    match t.kv.get(key) {
        Some((_, Value::Arr(a))) => Some(a),
        Some((l, _)) => {
            errs.push(format!("第 {l} 行：{key} 应为字符串数组"));
            None
        }
        None => {
            errs.push(format!("第 {} 行起的 [[{}]]：缺少 {key}", t.line, t.header));
            None
        }
    }
}

fn check_allowed(t: &Table, key: &str, items: &[String], allowed: &[&str], errs: &mut Vec<String>) {
    let line = t.kv.get(key).map_or(t.line, |(l, _)| *l);
    let mut seen = BTreeSet::new();
    for it in items {
        if !allowed.contains(&it.as_str()) {
            errs.push(format!(
                "第 {line} 行：{key} 含非法取值 {it:?}（可选：{}）",
                allowed.join(" / ")
            ));
        }
        if !seen.insert(it) {
            errs.push(format!("第 {line} 行：{key} 重复列出 {it:?}"));
        }
    }
}

/// 把清单与实际文件集合逐个比对；`card_exists` 判断卡 id 是否在 `CardDefs.bin` 里。
fn check_inventory(
    text: &str,
    rule_files: &BTreeSet<String>,
    aux_files: &BTreeSet<String>,
    card_exists: &dyn Fn(&str) -> bool,
) -> Result<Summary, Vec<String>> {
    let tables = parse_toml_subset(text).map_err(|e| vec![e])?;
    let mut errs = Vec::new();
    let mut sum = Summary::default();
    let mut seen_rule: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_aux: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_ids: BTreeMap<String, usize> = BTreeMap::new();

    for t in &tables {
        match t.header.as_str() {
            "rule" => {
                const KEYS: &[&str] = &[
                    "file",
                    "kind",
                    "card_ids",
                    "unknown_card_ids",
                    "layer",
                    "protocols",
                    "fields",
                    "reason",
                    "uncertain",
                ];
                for (k, (l, _)) in &t.kv {
                    if !KEYS.contains(&k.as_str()) {
                        errs.push(format!("第 {l} 行：[[rule]] 不认识的键 {k}"));
                    }
                }
                let file = get_str(t, "file", &mut errs);
                let kind = get_str(t, "kind", &mut errs);
                let layer = get_str(t, "layer", &mut errs);
                let ids = get_arr(t, "card_ids", &mut errs);
                let unknown: &[String] = match t.kv.get("unknown_card_ids") {
                    None => &[],
                    Some((_, Value::Arr(a))) => a,
                    Some((l, _)) => {
                        errs.push(format!("第 {l} 行：unknown_card_ids 应为字符串数组"));
                        &[]
                    }
                };
                let protocols = get_arr(t, "protocols", &mut errs);
                let fields = get_arr(t, "fields", &mut errs);
                let reason = get_str(t, "reason", &mut errs);
                match t.kv.get("uncertain") {
                    None => {}
                    Some((_, Value::Bool(true))) => sum.uncertain += 1,
                    Some((l, _)) => {
                        errs.push(format!("第 {l} 行：uncertain 只能写 true（或省略）"))
                    }
                }
                if let Some(f) = file {
                    if let Some(prev) = seen_rule.insert(f.to_owned(), t.line) {
                        errs.push(format!(
                            "第 {} 行：文件 {f} 重复登记（首次在第 {prev} 行）",
                            t.line
                        ));
                    }
                    if !f.starts_with(&format!("{RULE_ROOT}/")) || !f.ends_with(".swift") {
                        errs.push(format!(
                            "第 {} 行：{f} 不在 {RULE_ROOT}/ 下或不是 .swift",
                            t.line
                        ));
                    }
                }
                if let Some(l) = layer {
                    if LAYERS.contains(&l) {
                        *sum.by_layer.entry(l.to_owned()).or_default() += 1;
                    } else {
                        errs.push(format!(
                            "第 {} 行：layer 取值非法 {l:?}（可选：{}）",
                            t.line,
                            LAYERS.join(" / ")
                        ));
                    }
                }
                if let Some(k) = kind {
                    if RULE_KINDS.contains(&k) {
                        *sum.by_kind.entry(k.to_owned()).or_default() += 1;
                    } else {
                        errs.push(format!(
                            "第 {} 行：kind 取值非法 {k:?}（可选：{}）",
                            t.line,
                            RULE_KINDS.join(" / ")
                        ));
                    }
                    if let Some(l) = layer
                        && ((k == "infra") != (l == "infra"))
                    {
                        errs.push(format!(
                            "第 {} 行：kind = \"infra\" 与 layer = \"infra\" 必须同时出现",
                            t.line
                        ));
                    }
                    if let Some(ids) = ids {
                        if k == "card" && ids.is_empty() && unknown.is_empty() {
                            errs.push(format!(
                                "第 {} 行：kind = \"card\" 但 card_ids 为空",
                                t.line
                            ));
                        }
                        if k != "card" && !(ids.is_empty() && unknown.is_empty()) {
                            errs.push(format!(
                                "第 {} 行：kind = {k:?} 不注册卡，card_ids 必须为空",
                                t.line
                            ));
                        }
                    }
                }
                if let Some(ids) = ids {
                    for id in ids {
                        sum.card_ids += 1;
                        if let Some(prev) = seen_ids.insert(id.clone(), t.line) {
                            errs.push(format!(
                                "第 {} 行：卡 id {id} 重复注册（首次在第 {prev} 行）",
                                t.line
                            ));
                        }
                        if !card_exists(id) {
                            errs.push(format!("第 {} 行：卡 id {id} 不在 CardDefs.bin 里", t.line));
                        }
                    }
                }
                for id in unknown {
                    if let Some(prev) = seen_ids.insert(id.clone(), t.line) {
                        errs.push(format!(
                            "第 {} 行：卡 id {id} 重复注册（首次在第 {prev} 行）",
                            t.line
                        ));
                    }
                    if card_exists(id) {
                        errs.push(format!(
                            "第 {} 行：unknown_card_ids 里的 {id} 已在 CardDefs.bin 里，挪回 card_ids",
                            t.line
                        ));
                    }
                    sum.unknown_card_ids += 1;
                }
                if let Some(p) = protocols {
                    check_allowed(t, "protocols", p, PROTOCOLS, &mut errs);
                }
                if let Some(f) = fields {
                    check_allowed(t, "fields", f, RULE_FIELDS, &mut errs);
                }
                if let Some(r) = reason
                    && r.trim().is_empty()
                {
                    errs.push(format!("第 {} 行：reason 不能为空", t.line));
                }
            }
            "aux" => {
                for (k, (l, _)) in &t.kv {
                    if !["file", "kind", "fields"].contains(&k.as_str()) {
                        errs.push(format!(
                            "第 {l} 行：[[aux]] 不认识的键 {k}（文件级清单不归层）"
                        ));
                    }
                }
                let file = get_str(t, "file", &mut errs);
                let kind = get_str(t, "kind", &mut errs);
                let fields = get_arr(t, "fields", &mut errs);
                if let Some(f) = file
                    && let Some(prev) = seen_aux.insert(f.to_owned(), t.line)
                {
                    errs.push(format!(
                        "第 {} 行：文件 {f} 重复登记（首次在第 {prev} 行）",
                        t.line
                    ));
                }
                if let Some(k) = kind {
                    if AUX_KINDS.contains(&k) {
                        *sum.aux_by_kind.entry(k.to_owned()).or_default() += 1;
                    } else {
                        errs.push(format!(
                            "第 {} 行：kind 取值非法 {k:?}（可选：{}）",
                            t.line,
                            AUX_KINDS.join(" / ")
                        ));
                    }
                }
                if let Some(f) = fields {
                    check_allowed(t, "fields", f, AUX_FIELDS, &mut errs);
                }
            }
            other => errs.push(format!("第 {} 行：不认识的表 [[{other}]]", t.line)),
        }
    }

    for f in rule_files {
        if !seen_rule.contains_key(f) {
            errs.push(format!("清单缺文件：{f}"));
        }
    }
    for (f, line) in &seen_rule {
        if !rule_files.contains(f) {
            errs.push(format!("第 {line} 行：清单多出不存在的文件 {f}"));
        }
    }
    for f in aux_files {
        if !seen_aux.contains_key(f) {
            errs.push(format!("文件级清单缺文件：{f}"));
        }
    }
    for (f, line) in &seen_aux {
        if !aux_files.contains(f) {
            errs.push(format!("第 {line} 行：文件级清单多出不存在的文件 {f}"));
        }
    }

    sum.rule_files = seen_rule.len();
    sum.aux_files = seen_aux.len();
    if errs.is_empty() { Ok(sum) } else { Err(errs) }
}

fn collect_swift(repo: &Path, rel_root: &str, out: &mut BTreeSet<String>) {
    let mut stack = vec![repo.join(rel_root)];
    while let Some(dir) = stack.pop() {
        let entries =
            std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("读目录 {}：{e}", dir.display()));
        for entry in entries {
            let path = entry.expect("目录项").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "swift") {
                let rel = path.strip_prefix(repo).expect("仓库内路径");
                out.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("core/hs-rules 的上两级是仓库根")
        .to_path_buf()
}

/// 全量档：真实目录树 + `CardDefs.bin`。
#[test]
#[ignore = "全量档：扫 Swift 目录树并加载 CardDefs.bin（scripts/test.sh 第 3 步）"]
fn inventory_matches_swift_tree_and_card_db() {
    let repo = repo_root();
    let text = std::fs::read_to_string(repo.join("rules/inventory.toml"))
        .expect("读 rules/inventory.toml");
    let mut rule_files = BTreeSet::new();
    collect_swift(&repo, RULE_ROOT, &mut rule_files);
    let mut aux_files = BTreeSet::new();
    for root in AUX_ROOTS {
        collect_swift(&repo, root, &mut aux_files);
    }
    let db = hs_carddb::db();
    let exists = |id: &str| db.by_card_id(id).is_some();
    match check_inventory(&text, &rule_files, &aux_files, &exists) {
        Ok(sum) => {
            eprintln!(
                "inventory --check：RelatedCardsSystem {} 个 .swift 全部登记（L1 {} / L2 {} / L3 {} / infra {}；\
                 kind card {} / base {} / infra {}；卡 id {} 个全部在 CardDefs.bin，另有 {} 个登记为查不到；\
                 uncertain {}）；\
                 文件级清单 {} 个（{:?}）",
                sum.rule_files,
                sum.by_layer.get("L1").copied().unwrap_or(0),
                sum.by_layer.get("L2").copied().unwrap_or(0),
                sum.by_layer.get("L3").copied().unwrap_or(0),
                sum.by_layer.get("infra").copied().unwrap_or(0),
                sum.by_kind.get("card").copied().unwrap_or(0),
                sum.by_kind.get("base").copied().unwrap_or(0),
                sum.by_kind.get("infra").copied().unwrap_or(0),
                sum.card_ids,
                sum.unknown_card_ids,
                sum.uncertain,
                sum.aux_files,
                sum.aux_by_kind,
            );
            assert_eq!(sum.rule_files, rule_files.len());
        }
        Err(errs) => panic!(
            "rules/inventory.toml 校验失败（{} 条）：\n{}",
            errs.len(),
            errs.join("\n")
        ),
    }
}

// ---- A2：合成数据上的抓错单测（快档） ----

const R: &str = "HSTracker/Hearthstone/RelatedCardsSystem";

fn sample_text() -> String {
    format!(
        r#"# 合成样例
[[rule]]
file = "{R}/ICard.swift"
kind = "infra"
card_ids = []
layer = "infra"
protocols = []
fields = []
reason = "协议"

[[rule]]
file = "{R}/Cards/Neutral/A.swift"
kind = "card"
card_ids = ["AAA_001", "AAA_002"]
layer = "L1"
protocols = ["ICard", "ICardWithRelatedCards"]
fields = ["related_cards"]
reason = "写死列表" # 行尾注释

[[rule]]
file = "{R}/Cards/Pools/B.swift"
kind = "base"
card_ids = []
layer = "L2"
protocols = ["ICard", "ICardWithRelatedCards"]
fields = []
reason = "抽象基类"
uncertain = true

[[aux]]
file = "HSTracker/Hearthstone/Secrets/S.swift"
kind = "secret"
fields = ["secrets"]
"#
    )
}

fn sample_rule_files() -> BTreeSet<String> {
    [
        format!("{R}/ICard.swift"),
        format!("{R}/Cards/Neutral/A.swift"),
        format!("{R}/Cards/Pools/B.swift"),
    ]
    .into_iter()
    .collect()
}

fn sample_aux_files() -> BTreeSet<String> {
    BTreeSet::from(["HSTracker/Hearthstone/Secrets/S.swift".to_owned()])
}

fn known(id: &str) -> bool {
    matches!(id, "AAA_001" | "AAA_002" | "AAA_003")
}

fn run(text: &str) -> Result<Summary, Vec<String>> {
    check_inventory(text, &sample_rule_files(), &sample_aux_files(), &known)
}

fn expect_err(text: &str, needle: &str) {
    match run(text) {
        Ok(sum) => panic!("应当失败（期望含 {needle:?}），却通过：{sum:?}"),
        Err(errs) => assert!(
            errs.iter().any(|e| e.contains(needle)),
            "错误里没有 {needle:?}：{errs:?}"
        ),
    }
}

#[test]
fn sample_inventory_passes() {
    let sum = run(&sample_text()).expect("合成样例应当通过");
    assert_eq!(sum.rule_files, 3);
    assert_eq!(sum.card_ids, 2);
    assert_eq!(sum.uncertain, 1);
    assert_eq!(sum.by_layer.get("L1"), Some(&1));
    assert_eq!(sum.by_layer.get("infra"), Some(&1));
    assert_eq!(sum.aux_files, 1);
}

#[test]
fn deleting_an_entry_fails() {
    let text = sample_text().replace(
        &format!(
            "[[rule]]\nfile = \"{R}/Cards/Pools/B.swift\"\nkind = \"base\"\ncard_ids = []\nlayer = \"L2\"\n\
             protocols = [\"ICard\", \"ICardWithRelatedCards\"]\nfields = []\nreason = \"抽象基类\"\nuncertain = true\n"
        ),
        "",
    );
    assert_ne!(text, sample_text(), "替换应当删掉一条");
    expect_err(&text, "清单缺文件");
}

#[test]
fn extra_entry_fails() {
    let text = format!(
        "{}\n[[rule]]\nfile = \"{R}/Cards/Neutral/Ghost.swift\"\nkind = \"card\"\ncard_ids = [\"AAA_003\"]\n\
         layer = \"L1\"\nprotocols = []\nfields = []\nreason = \"多出来的\"\n",
        sample_text()
    );
    expect_err(&text, "多出不存在的文件");
}

#[test]
fn duplicate_entry_fails() {
    let text = format!(
        "{}\n[[rule]]\nfile = \"{R}/ICard.swift\"\nkind = \"infra\"\ncard_ids = []\nlayer = \"infra\"\n\
         protocols = []\nfields = []\nreason = \"重复\"\n",
        sample_text()
    );
    expect_err(&text, "重复登记");
}

#[test]
fn illegal_layer_fails() {
    expect_err(
        &sample_text().replace("layer = \"L1\"", "layer = \"L4\""),
        "layer 取值非法",
    );
}

#[test]
fn unknown_card_id_fails() {
    expect_err(
        &sample_text().replace("\"AAA_002\"", "\"ZZZ_999\""),
        "不在 CardDefs.bin 里",
    );
}

#[test]
fn unknown_card_ids_must_really_be_unknown() {
    let text = sample_text().replace(
        "card_ids = [\"AAA_001\", \"AAA_002\"]",
        "card_ids = [\"AAA_001\"]\nunknown_card_ids = [\"ZZZ_404\"]",
    );
    run(&text).expect("查不到的 id 登记在 unknown_card_ids 里应当通过");
    let moved = sample_text().replace(
        "card_ids = [\"AAA_001\", \"AAA_002\"]",
        "card_ids = [\"AAA_001\"]\nunknown_card_ids = [\"AAA_002\"]",
    );
    expect_err(&moved, "挪回 card_ids");
}

#[test]
fn duplicate_card_id_fails() {
    expect_err(
        &sample_text().replace("\"AAA_002\"", "\"AAA_001\""),
        "重复注册",
    );
}

#[test]
fn illegal_field_or_kind_fails() {
    expect_err(
        &sample_text().replace("fields = [\"related_cards\"]", "fields = [\"counters\"]"),
        "fields 含非法取值",
    );
    expect_err(
        &sample_text().replace("kind = \"base\"", "kind = \"pool\""),
        "kind 取值非法",
    );
    expect_err(
        &sample_text().replace("kind = \"secret\"", "kind = \"rule\""),
        "kind 取值非法",
    );
}

#[test]
fn missing_aux_file_fails() {
    let text = sample_text().replace("[[aux]]\nfile = \"HSTracker/Hearthstone/Secrets/S.swift\"\nkind = \"secret\"\nfields = [\"secrets\"]\n", "");
    expect_err(&text, "文件级清单缺文件");
}

#[test]
fn aux_entries_cannot_carry_a_layer() {
    let text = sample_text().replace("kind = \"secret\"", "kind = \"secret\"\nlayer = \"L2\"");
    expect_err(&text, "不归层");
}

#[test]
fn parser_rejects_out_of_subset_syntax() {
    for bad in [
        "[rule]\nfile = \"x\"\n",
        "[[rule]]\nfile = 'x'\n",
        "[[rule]]\ncard_ids = [\n",
        "[[rule]]\nfile = \"x\" extra\n",
        "file = \"x\"\n",
        "[[rule]]\nfile = \"x\"\nfile = \"y\"\n",
        "[[rule]]\nn = 3\n",
    ] {
        assert!(parse_toml_subset(bad).is_err(), "应当拒绝：{bad:?}");
    }
    let ok =
        parse_toml_subset("[[rule]]\nreason = \"a \\\"b\\\" # c\" # 注释\nids = [\"x\", \"y\",]\n")
            .unwrap();
    assert_eq!(ok[0].kv["reason"].1, Value::Str("a \"b\" # c".to_owned()));
    assert_eq!(
        ok[0].kv["ids"].1,
        Value::Arr(vec!["x".to_owned(), "y".to_owned()])
    );
}
