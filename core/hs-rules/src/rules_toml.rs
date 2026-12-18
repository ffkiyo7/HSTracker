//! 仓库根 `rules/*.toml` 的受限 TOML 子集解析，以及 `rules/static_pools.toml` 的第一级护栏 ①②
//! （blueprint §5.3：引用不存在的卡、同一源卡重复注册直接失败）和「源卡集合 = 盘点 L1 卡集合」一致性检查。
//!
//! 只用 `std`：`hs-rules` 以 `pub mod rules_toml` 导出（`hs-oracle` 的按层过滤口径读盘点用），
//! `xtask sync-cards` 经 `#[path]` 引入同一份文件（xtask 不依赖任何 workspace crate），烘焙与测试共用一套校验。
//!
//! 子集：`#` 注释、`[[name]]` 数组表头、`key = "字符串"`、`key = true|false`、
//! `key = ["字符串", …]`（可跨行、可带尾逗号、元素之间可夹 `#` 注释）。超出子集一律报错。

use std::collections::{BTreeMap, BTreeSet};

/// 一个值。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// 字符串。
    Str(String),
    /// 字符串数组。
    Arr(Vec<String>),
    /// 布尔。
    Bool(bool),
}

/// 一张 `[[name]]` 表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// 表名（`[[pool]]` 的 `pool`）。
    pub header: String,
    /// 表头所在行（1 起）。
    pub line: usize,
    /// 键 → (所在行, 值)。
    pub kv: BTreeMap<String, (usize, Value)>,
}

impl Table {
    /// 字符串键。
    pub fn str(&self, key: &str) -> Result<&str, String> {
        match self.kv.get(key) {
            Some((_, Value::Str(s))) => Ok(s),
            Some((l, _)) => Err(format!("第 {l} 行：{key} 应为字符串")),
            None => Err(format!(
                "第 {} 行起的 [[{}]]：缺少 {key}",
                self.line, self.header
            )),
        }
    }

    /// 字符串数组键。
    pub fn arr(&self, key: &str) -> Result<&[String], String> {
        match self.kv.get(key) {
            Some((_, Value::Arr(a))) => Ok(a),
            Some((l, _)) => Err(format!("第 {l} 行：{key} 应为字符串数组")),
            None => Err(format!(
                "第 {} 行起的 [[{}]]：缺少 {key}",
                self.line, self.header
            )),
        }
    }

    /// 某个键所在行（没有这个键时取表头行）。
    pub fn line_of(&self, key: &str) -> usize {
        self.kv.get(key).map_or(self.line, |(l, _)| *l)
    }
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

fn only_comment(rest: &str, line: usize) -> Result<(), String> {
    let rest = rest.trim();
    if rest.is_empty() || rest.starts_with('#') {
        Ok(())
    } else {
        Err(format!("第 {line} 行：值后面有多余内容 {rest:?}"))
    }
}

/// 数组的解析状态：跨行时逐行续读。
#[derive(Debug)]
struct OpenArray {
    key: String,
    line: usize,
    items: Vec<String>,
    /// 上一个元素后面还没见到逗号。
    need_comma: bool,
}

/// 续读数组的一行；读到 `]` 返回 `Ok(true)`。
fn feed_array(arr: &mut OpenArray, mut rest: &str, line: usize) -> Result<bool, String> {
    loop {
        rest = rest.trim_start();
        if rest.is_empty() || rest.starts_with('#') {
            return Ok(false);
        }
        if let Some(after) = rest.strip_prefix(']') {
            only_comment(after, line)?;
            return Ok(true);
        }
        if let Some(after) = rest.strip_prefix(',') {
            if !arr.need_comma {
                return Err(format!("第 {line} 行：数组里多了一个逗号"));
            }
            arr.need_comma = false;
            rest = after;
            continue;
        }
        if arr.need_comma {
            return Err(format!("第 {line} 行：数组元素之间要用逗号分隔"));
        }
        let (s, after) = parse_string(rest, line)?;
        arr.items.push(s);
        arr.need_comma = true;
        rest = after;
    }
}

/// 解析受限 TOML 子集，按出现顺序返回各表。
pub fn parse(text: &str) -> Result<Vec<Table>, String> {
    let mut tables: Vec<Table> = Vec::new();
    let mut open: Option<OpenArray> = None;
    for (idx, raw) in text.lines().enumerate() {
        let line = idx + 1;
        if let Some(arr) = open.as_mut() {
            if feed_array(arr, raw, line)? {
                let arr = open.take().expect("正在读数组");
                let table = tables.last_mut().expect("数组属于某张表");
                table.kv.insert(arr.key, (arr.line, Value::Arr(arr.items)));
            }
            continue;
        }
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
            return Err(format!("第 {line} 行：只支持 [[name]] 数组表"));
        }
        let Some((k, v)) = t.split_once('=') else {
            return Err(format!("第 {line} 行：应为 key = value"));
        };
        let key = k.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("第 {line} 行：非法键名 {key:?}"));
        }
        let Some(table) = tables.last_mut() else {
            return Err(format!("第 {line} 行：键值对必须写在 [[name]] 表头之下"));
        };
        if table.kv.contains_key(key) {
            return Err(format!("第 {line} 行：键 {key} 重复"));
        }
        let v = v.trim_start();
        let value = if v.starts_with('"') {
            let (s, rest) = parse_string(v, line)?;
            only_comment(rest, line)?;
            Value::Str(s)
        } else if let Some(rest) = v.strip_prefix('[') {
            let mut arr = OpenArray {
                key: key.to_owned(),
                line,
                items: Vec::new(),
                need_comma: false,
            };
            if feed_array(&mut arr, rest, line)? {
                Value::Arr(arr.items)
            } else {
                open = Some(arr);
                continue;
            }
        } else if let Some(rest) = v.strip_prefix("true") {
            only_comment(rest, line)?;
            Value::Bool(true)
        } else if let Some(rest) = v.strip_prefix("false") {
            only_comment(rest, line)?;
            Value::Bool(false)
        } else {
            return Err(format!(
                "第 {line} 行：不支持的值 {v:?}（只支持字符串、字符串数组、布尔）"
            ));
        };
        table.kv.insert(key.to_owned(), (line, value));
    }
    if let Some(arr) = open {
        return Err(format!("第 {} 行：数组 {} 没有闭合", arr.line, arr.key));
    }
    Ok(tables)
}

/// 盘点 `rules/inventory.toml` 里 `layer` 为给定层的卡：卡 id → 登记它的 Swift 文件。
///
/// 只认 `[[rule]]` 的 `card_ids`（`unknown_card_ids` 是卡库里查不到的 id，不进任何层的卡表）。
/// 盘点本身的完整校验在 `hs-rules/tests/inventory.rs`，这里只取数。
pub fn inventory_layer_cards(text: &str, layer: &str) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for t in parse(text)? {
        if t.header != "rule" || t.str("layer")? != layer {
            continue;
        }
        let file = t.str("file")?;
        for id in t.arr("card_ids")? {
            if out.insert(id.clone(), file.to_owned()).is_some() {
                return Err(format!("第 {} 行：卡 id {id} 在盘点里重复登记", t.line));
            }
        }
    }
    Ok(out)
}

/// 旧版取卡方式：决定目标卡在当前卡库里能不能取到（取不到就是一个 `nil` 槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// `Cards.any(byId:)`：卡库里有就取到。
    Any,
    /// `Cards.by(cardId:)`：英雄技能、英雄皮肤取不到。
    By,
}

impl Lookup {
    /// `static_pools.toml` 里的写法。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::By => "by",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "any" => Some(Self::Any),
            "by" => Some(Self::By),
            _ => None,
        }
    }
}

/// `static_pools.toml` 的一条 `[[pool]]`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolDecl {
    /// 表头所在行。
    pub line: usize,
    /// 源卡 `CardId`（旧版 `getCardId()`）。
    pub source: String,
    /// 旧版 Swift 类名。
    pub class: String,
    /// 旧版 Swift 文件（相对仓库根）。
    pub file: String,
    /// 取卡方式。
    pub lookup: Lookup,
    /// 关联卡，保持旧版顺序、不去重（重复即多张同名卡槽位）。
    pub targets: Vec<String>,
}

const POOL_KEYS: &[&str] = &["source", "class", "file", "lookup", "targets"];

/// 解析 `rules/static_pools.toml`（只做语法与字段形状检查，不查卡库）。
pub fn parse_static_pools(text: &str) -> Result<Vec<PoolDecl>, Vec<String>> {
    let tables = parse(text).map_err(|e| vec![e])?;
    let mut errs = Vec::new();
    let mut out = Vec::new();
    for t in &tables {
        if t.header != "pool" {
            errs.push(format!("第 {} 行：不认识的表 [[{}]]", t.line, t.header));
            continue;
        }
        for (k, (l, _)) in &t.kv {
            if !POOL_KEYS.contains(&k.as_str()) {
                errs.push(format!("第 {l} 行：[[pool]] 不认识的键 {k}"));
            }
        }
        let fields = (
            t.str("source"),
            t.str("class"),
            t.str("file"),
            t.str("lookup"),
            t.arr("targets"),
        );
        let (Ok(source), Ok(class), Ok(file), Ok(lookup), Ok(targets)) = fields else {
            let (a, b, c, d, e) = fields;
            errs.extend(
                [a.err(), b.err(), c.err(), d.err(), e.err()]
                    .into_iter()
                    .flatten(),
            );
            continue;
        };
        let Some(lookup) = Lookup::parse(lookup) else {
            errs.push(format!(
                "第 {} 行：lookup 只能是 \"any\"（Cards.any(byId:)）或 \"by\"（Cards.by(cardId:)），不是 {lookup:?}",
                t.line_of("lookup")
            ));
            continue;
        };
        out.push(PoolDecl {
            line: t.line,
            source: source.to_owned(),
            class: class.to_owned(),
            file: file.to_owned(),
            lookup,
            targets: targets.to_vec(),
        });
    }
    if errs.is_empty() { Ok(out) } else { Err(errs) }
}

/// 一致性检查的统计（B1 证据）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PoolCheck {
    /// `static_pools.toml` 的源卡数。
    pub sources: usize,
    /// 盘点 L1 卡数。
    pub inventory_l1: usize,
    /// 关联卡槽位总数（含重复）。
    pub targets: usize,
}

/// 第一级护栏 ①②与盘点一致性：
/// - ① 源卡 / 关联卡不在卡库里；
/// - ② 同一源卡重复注册；
/// - 源卡集合必须等于盘点 L1 卡集合（多一张、少一张都失败），且登记的 Swift 文件与盘点一致；
/// - 关联卡列表不能为空（旧版空列表会落到实体存的卡上，不是静态卡池）。
pub fn check_static_pools(
    pools: &[PoolDecl],
    inventory_l1: &BTreeMap<String, String>,
    card_exists: &dyn Fn(&str) -> bool,
) -> Result<PoolCheck, Vec<String>> {
    let mut errs = Vec::new();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut targets = 0;
    for p in pools {
        if let Some(prev) = seen.insert(&p.source, p.line) {
            errs.push(format!(
                "第 {} 行：源卡 {} 重复注册（首次在第 {prev} 行）",
                p.line, p.source
            ));
        }
        if !card_exists(&p.source) {
            errs.push(format!("第 {} 行：源卡 {} 不在卡库里", p.line, p.source));
        }
        if p.targets.is_empty() {
            errs.push(format!(
                "第 {} 行：源卡 {} 的 targets 为空",
                p.line, p.source
            ));
        }
        for t in &p.targets {
            targets += 1;
            if !card_exists(t) {
                errs.push(format!(
                    "第 {} 行：源卡 {} 的关联卡 {t} 不在卡库里",
                    p.line, p.source
                ));
            }
        }
        match inventory_l1.get(&p.source) {
            None => errs.push(format!(
                "第 {} 行：源卡 {} 不是盘点 rules/inventory.toml 里的 L1 卡",
                p.line, p.source
            )),
            Some(f) if *f != p.file => errs.push(format!(
                "第 {} 行：源卡 {} 登记在 {}，盘点里是 {f}",
                p.line, p.source, p.file
            )),
            Some(_) => {}
        }
    }
    let have: BTreeSet<&str> = seen.keys().copied().collect();
    for (id, file) in inventory_l1 {
        if !have.contains(id.as_str()) {
            errs.push(format!(
                "盘点 L1 卡 {id}（{file}）没有写进 rules/static_pools.toml"
            ));
        }
    }
    if errs.is_empty() {
        Ok(PoolCheck {
            sources: have.len(),
            inventory_l1: inventory_l1.len(),
            targets,
        })
    } else {
        Err(errs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INVENTORY: &str = r#"
[[rule]]
file = "A.swift"
kind = "card"
card_ids = ["SRC_A", "SRC_B"]
layer = "L1"
protocols = []
fields = ["related_cards"]
reason = "x"
uncertain = true

[[rule]]
file = "C.swift"
kind = "card"
card_ids = ["SRC_C"]
layer = "L2"
protocols = []
fields = []
reason = "y"
"#;

    const POOLS: &str = r#"
# 注释
[[pool]]
source = "SRC_A"
class = "A"
file = "A.swift"
lookup = "any"
targets = ["T1", "T1"]

[[pool]]
source = "SRC_B"   # 行尾注释
class = "B"
file = "A.swift"
lookup = "by"
targets = [
    "T2", # 跨行
    "T1",
]
"#;

    fn exists(id: &str) -> bool {
        matches!(id, "SRC_A" | "SRC_B" | "SRC_C" | "T1" | "T2")
    }

    fn check(pools: &str) -> Result<PoolCheck, Vec<String>> {
        let l1 = inventory_layer_cards(INVENTORY, "L1").unwrap();
        check_static_pools(&parse_static_pools(pools)?, &l1, &exists)
    }

    fn fails_with(pools: &str, needle: &str) {
        let errs = check(pools).expect_err("应当失败");
        assert!(
            errs.iter().any(|e| e.contains(needle)),
            "错误里应有 {needle:?}：{errs:?}"
        );
    }

    #[test]
    fn parses_subset_with_multiline_arrays() {
        let pools = parse_static_pools(POOLS).unwrap();
        assert_eq!(pools.len(), 2);
        assert_eq!(pools[0].targets, ["T1", "T1"]);
        assert_eq!(pools[1].lookup, Lookup::By);
        assert_eq!(pools[1].targets, ["T2", "T1"]);
        assert_eq!(
            check(POOLS).unwrap(),
            PoolCheck {
                sources: 2,
                inventory_l1: 2,
                targets: 4
            }
        );
    }

    #[test]
    fn inventory_layers() {
        let l1 = inventory_layer_cards(INVENTORY, "L1").unwrap();
        assert_eq!(l1.keys().collect::<Vec<_>>(), ["SRC_A", "SRC_B"]);
        assert_eq!(l1["SRC_A"], "A.swift");
        let l2 = inventory_layer_cards(INVENTORY, "L2").unwrap();
        assert_eq!(l2.keys().collect::<Vec<_>>(), ["SRC_C"]);
        assert!(inventory_layer_cards(INVENTORY, "L3").unwrap().is_empty());
    }

    /// B2：源卡不存在。
    #[test]
    fn unknown_source_fails() {
        let bad = POOLS.replace("source = \"SRC_B\"", "source = \"NOPE_1\"");
        fails_with(&bad, "源卡 NOPE_1 不在卡库里");
        // 换掉以后 SRC_B 也就少了
        fails_with(&bad, "盘点 L1 卡 SRC_B");
    }

    /// B2：关联卡不存在。
    #[test]
    fn unknown_target_fails() {
        fails_with(
            &POOLS.replace("\"T2\", # 跨行", "\"NOPE_2\","),
            "关联卡 NOPE_2 不在卡库里",
        );
    }

    /// B2：同一源卡重复注册。
    #[test]
    fn duplicate_source_fails() {
        let dup = format!(
            "{POOLS}\n[[pool]]\nsource = \"SRC_A\"\nclass = \"A2\"\nfile = \"A.swift\"\nlookup = \"any\"\ntargets = [\"T1\"]\n"
        );
        fails_with(&dup, "源卡 SRC_A 重复注册");
    }

    /// B2：删掉一张 L1 卡。
    #[test]
    fn missing_l1_card_fails() {
        let cut = POOLS.split("[[pool]]\nsource = \"SRC_B\"").next().unwrap();
        fails_with(cut, "盘点 L1 卡 SRC_B（A.swift）没有写进");
    }

    #[test]
    fn non_l1_source_and_wrong_file_fail() {
        let extra = format!(
            "{POOLS}\n[[pool]]\nsource = \"SRC_C\"\nclass = \"C\"\nfile = \"C.swift\"\nlookup = \"any\"\ntargets = [\"T1\"]\n"
        );
        fails_with(&extra, "源卡 SRC_C 不是盘点");
        fails_with(
            &POOLS.replace(
                "class = \"B\"\nfile = \"A.swift\"",
                "class = \"B\"\nfile = \"B.swift\"",
            ),
            "登记在 B.swift",
        );
    }

    #[test]
    fn shape_errors() {
        fails_with(
            &POOLS.replace("lookup = \"by\"", "lookup = \"maybe\""),
            "lookup 只能是",
        );
        fails_with(
            &POOLS.replace("targets = [\"T1\", \"T1\"]", "targets = []"),
            "targets 为空",
        );
        fails_with(&POOLS.replace("class = \"A\"\n", ""), "缺少 class");
        fails_with(
            &POOLS.replace("class = \"A\"", "klass = \"A\""),
            "不认识的键 klass",
        );
        fails_with(
            &POOLS.replace("[[pool]]", "[[pools]]"),
            "不认识的表 [[pools]]",
        );
        assert!(parse("[[a]]\nx = [\"a\"\n").is_err(), "未闭合数组");
        assert!(parse("[[a]]\nx = [\"a\" \"b\"]\n").is_err(), "缺逗号");
        assert!(parse("[[a]]\nx = [\"a\",,]\n").is_err(), "多逗号");
        assert!(parse("[[a]]\nx = 3\n").is_err(), "数字不在子集里");
        assert!(parse("x = \"a\"\n").is_err(), "键值对要在表下");
        assert!(parse("[[a]]\nx = \"a\"\nx = \"b\"\n").is_err(), "重复键");
    }
}
