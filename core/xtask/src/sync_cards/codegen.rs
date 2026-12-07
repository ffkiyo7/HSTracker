//! 生成 `hs-carddb/src/generated/` 下的 Rust 源码（入库，`--check` 校验新鲜度）。
//!
//! 输出只取决于输入，逐字节确定；格式按 rustfmt 默认风格手写，并在 `mod.rs` 里对子模块加
//! `#[rustfmt::skip]`，防止有人跑 `cargo fmt` 改动生成物导致新鲜度校验失败。

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

use super::cards::Card;
use super::swift::{SwiftEnum, SwiftEnums};

const HEADER: &str = "// 由 `scripts/build-rust.sh xtask sync-cards` 生成，勿手改；`xtask sync-cards --check` 校验新鲜度。\n";

/// Rust 严格与保留关键字（标识符冲突时用 `r#`；`self` 等不能用 `r#` 的直接报错）。
const KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "else", "enum", "extern", "false", "fn", "for", "if",
    "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "static",
    "struct", "trait", "true", "type", "unsafe", "use", "where", "while", "async", "await", "dyn",
    "abstract", "become", "box", "do", "final", "macro", "override", "priv", "typeof", "unsized",
    "virtual", "yield", "try", "gen",
];
const NOT_RAW: &[&str] = &["self", "Self", "super", "crate", "_"];

fn camel(snake: &str) -> String {
    let mut out = String::new();
    for part in snake.split('_').filter(|p| !p.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

/// Swift case 名 → Rust 变体名（检查重名与 `Other` 冲突）。
fn variant_names(e: &SwiftEnum) -> Result<Vec<String>, String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (name, _) in &e.cases {
        let v = camel(name);
        if v.is_empty() || v.starts_with(|c: char| c.is_ascii_digit()) || v == "Other" {
            return Err(format!("{}.{name} 无法转成 Rust 变体名（{v}）", e.name));
        }
        if !seen.insert(v.clone()) {
            return Err(format!("{}.{name} 转成 Rust 变体名后重名：{v}", e.name));
        }
        out.push(v);
    }
    Ok(out)
}

fn value_u32(e: &SwiftEnum, name: &str, v: i64) -> Result<u32, String> {
    u32::try_from(v).map_err(|_| format!("{}.{name} = {v} 不在 u32 范围", e.name))
}

fn gen_simple_enum(
    out: &mut String,
    rust: &str,
    e: &SwiftEnum,
    doc: &str,
    log_names: bool,
) -> Result<(), String> {
    let names = variant_names(e)?;
    let values: Vec<u32> = e
        .cases
        .iter()
        .map(|(n, v)| value_u32(e, n, *v))
        .collect::<Result<_, _>>()?;
    let _ = writeln!(out, "/// {doc}");
    out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n");
    let _ = writeln!(out, "pub enum {rust} {{");
    for n in &names {
        let _ = writeln!(out, "    {n},");
    }
    out.push_str(
        "    /// Swift 枚举里没有的值（新数据兜底，不打断编译）。\n    Other(u32),\n}\n\n",
    );
    let _ = writeln!(out, "impl {rust} {{");
    out.push_str("    /// 按值取枚举；未知值落到 `Other`。\n");
    out.push_str("    pub const fn from_u32(v: u32) -> Self {\n        match v {\n");
    for (n, v) in names.iter().zip(&values) {
        let _ = writeln!(out, "            {v} => Self::{n},");
    }
    out.push_str("            _ => Self::Other(v),\n        }\n    }\n\n");
    out.push_str(
        "    /// 枚举值。\n    pub const fn to_u32(self) -> u32 {\n        match self {\n",
    );
    for (n, v) in names.iter().zip(&values) {
        let _ = writeln!(out, "            Self::{n} => {v},");
    }
    out.push_str("            Self::Other(v) => v,\n        }\n    }\n\n");
    out.push_str("    /// Swift case 名；`Other` 返回 `None`。\n    pub const fn swift_name(self) -> Option<&'static str> {\n        match self {\n");
    for (n, (s, _)) in names.iter().zip(&e.cases) {
        let _ = writeln!(out, "            Self::{n} => Some(\"{s}\"),");
    }
    out.push_str("            Self::Other(_) => None,\n        }\n    }\n");
    if log_names {
        gen_log_name_lookup(out, rust, e, &names)?;
    }
    out.push_str("}\n\n");
    Ok(())
}

/// 日志名查找用的哈希：FNV-1a（32 位）作用于 ASCII 小写后的字节，再折叠高 16 位。
/// 生成器与生成代码（[`LOG_NAME_HASH_FN`]）必须逐位一致。
fn log_name_hash(name: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.bytes() {
        h ^= u32::from(b.to_ascii_lowercase());
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^ (h >> 16)
}

/// 生成代码里的同一个哈希函数（每个生成文件各放一份）。
const LOG_NAME_HASH_FN: &str =
    "/// 日志名查找用的哈希：FNV-1a（32 位）作用于 ASCII 小写后的字节，再折叠高 16 位。
#[inline]
fn log_name_hash(name: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in name.as_bytes() {
        h ^= b.to_ascii_lowercase() as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^ (h >> 16)
}
";

/// `from_log_name`：照抄 Swift `init?(rawString:)` 的按名部分（`rawString.lowercased()` 等于
/// `"\(case)"`）。开放寻址哈希表在生成期建好，运行期一次哈希加一次比较，不分配内存。
/// Swift case 名里带大写字母的永远匹配不上（输入已被小写），这里同样不收。
fn gen_log_name_lookup(
    out: &mut String,
    rust: &str,
    e: &SwiftEnum,
    names: &[String],
) -> Result<(), String> {
    let entries: Vec<(&str, &str)> = e
        .cases
        .iter()
        .zip(names)
        .filter(|((s, _), _)| !s.bytes().any(|b| b.is_ascii_uppercase()))
        .map(|((s, _), n)| (s.as_str(), n.as_str()))
        .collect();
    let size = (entries.len() * 4).next_power_of_two().max(16);
    let mask = size - 1;
    let mut slots = vec![0u16; size];
    for (i, (s, _)) in entries.iter().enumerate() {
        let mut h = log_name_hash(s) as usize & mask;
        while slots[h] != 0 {
            h = (h + 1) & mask;
        }
        slots[h] = u16::try_from(i + 1).map_err(|_| format!("{} 的 case 太多", e.name))?;
    }
    let upper = rust_const_name(rust);
    out.push_str("\n    /// 按日志里的名字取枚举，语义同 Swift `init?(rawString:)` 的按名部分：ASCII 小写后\n");
    out.push_str(
        "    /// 等于 Swift case 名。只认名字；数字退回由调用方按 `from_u32` 判断是否已知值。\n",
    );
    let _ = writeln!(
        out,
        "    pub fn from_log_name(name: &str) -> Option<Self> {{"
    );
    let _ = writeln!(
        out,
        "        const NAMES: [(&str, {rust}); {}] = [",
        entries.len()
    );
    for (s, n) in &entries {
        let _ = writeln!(out, "            (\"{s}\", {rust}::{n}),");
    }
    out.push_str("        ];\n");
    let _ = writeln!(out, "        const {upper}_SLOTS: [u16; {size}] = [");
    for chunk in slots.chunks(16) {
        let row: Vec<String> = chunk.iter().map(u16::to_string).collect();
        let _ = writeln!(out, "            {},", row.join(", "));
    }
    out.push_str("        ];\n");
    let _ = writeln!(
        out,
        "        let mut h = log_name_hash(name) as usize & {mask};"
    );
    out.push_str("        loop {\n");
    let _ = writeln!(out, "            let slot = {upper}_SLOTS[h] as usize;");
    out.push_str("            if slot == 0 {\n                return None;\n            }\n");
    out.push_str("            let (case, value) = NAMES[slot - 1];\n");
    out.push_str("            if case.eq_ignore_ascii_case(name) {\n                return Some(value);\n            }\n");
    let _ = writeln!(out, "            h = (h + 1) & {mask};");
    out.push_str("        }\n    }\n");
    Ok(())
}

/// `GameTag` → `GAME_TAG`
fn rust_const_name(rust: &str) -> String {
    let mut s = String::new();
    for (i, c) in rust.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            s.push('_');
        }
        s.push(c.to_ascii_uppercase());
    }
    s
}

fn gen_card_set(out: &mut String, enums: &SwiftEnums) -> Result<(), String> {
    let cs = &enums.card_set;
    let names = variant_names(cs)?;
    // CardSet case 名 → CARD_SET 标签值（经 CardSetInt 同名 case）
    let ids: Vec<Option<u32>> = cs
        .cases
        .iter()
        .map(|(n, _)| match enums.card_set_int.value_of(n) {
            Ok(v) => value_u32(&enums.card_set_int, n, v).map(Some),
            Err(_) => Ok(None),
        })
        .collect::<Result<_, _>>()?;
    out.push_str("/// Swift `CardSet`（`HSTracker/Logging/Enums/CardSet.swift`）。数值是 `CARD_SET` 标签值，\n/// 即同名 `CardSetInt` 的 rawValue；`All` 等没有同名 `CardSetInt` 的 case 没有数值。\n");
    out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\npub enum CardSet {\n");
    for n in &names {
        let _ = writeln!(out, "    {n},");
    }
    out.push_str("    /// 不在 Swift `CardSet` 里的 `CARD_SET` 值（旧版会整张丢弃这类卡）。\n    Other(u32),\n}\n\n");
    out.push_str("impl CardSet {\n");
    out.push_str("    /// 按 `CARD_SET` 标签值取系列；不在 Swift `CardSet` 里的值落到 `Other`。\n");
    out.push_str("    pub const fn from_db_id(v: u32) -> Self {\n        match v {\n");
    for (n, id) in names.iter().zip(&ids) {
        if let Some(id) = id {
            let _ = writeln!(out, "            {id} => Self::{n},");
        }
    }
    out.push_str("            _ => Self::Other(v),\n        }\n    }\n\n");
    out.push_str("    /// `CARD_SET` 标签值；没有同名 `CardSetInt` 的 case 返回 `None`。\n");
    out.push_str("    pub const fn db_id(self) -> Option<u32> {\n        match self {\n");
    for (n, id) in names.iter().zip(&ids) {
        match id {
            Some(id) => {
                let _ = writeln!(out, "            Self::{n} => Some({id}),");
            }
            None => {
                let _ = writeln!(out, "            Self::{n} => None,");
            }
        }
    }
    out.push_str("            Self::Other(v) => Some(v),\n        }\n    }\n\n");
    out.push_str("    /// Swift case 名；`Other` 返回 `None`。\n    pub const fn swift_name(self) -> Option<&'static str> {\n        match self {\n");
    for (n, (s, _)) in names.iter().zip(&cs.cases) {
        let _ = writeln!(out, "            Self::{n} => Some(\"{s}\"),");
    }
    out.push_str("            Self::Other(_) => None,\n        }\n    }\n\n");
    for (fname, list, doc) in [
        ("is_wild_set", &enums.wild_sets, "CardSet.wildSets"),
        ("is_classic_set", &enums.classic_sets, "CardSet.classicSets"),
    ] {
        let members: Vec<&String> = names
            .iter()
            .zip(&cs.cases)
            .filter(|(_, (s, _))| list.contains(s))
            .map(|(n, _)| n)
            .collect();
        if members.len() != list.len() {
            return Err(format!("{doc} 里有不在 CardSet 的项"));
        }
        let _ = writeln!(out, "    /// 是否在旧版 `{doc}` 里。");
        let _ = writeln!(out, "    pub const fn {fname}(self) -> bool {{");
        let pat: Vec<String> = members.iter().map(|n| format!("Self::{n}")).collect();
        let _ = writeln!(
            out,
            "        matches!(\n            self,\n            {}\n        )",
            pat.join("\n                | ")
        );
        out.push_str("    }\n\n");
    }
    // 去掉最后一个方法后的空行
    out.truncate(out.trim_end().len());
    out.push_str("\n}\n\n");
    Ok(())
}

/// `generated/enums.rs`
pub(crate) fn enums_rs(
    enums: &SwiftEnums,
    mechanics: &BTreeMap<i64, &'static str>,
) -> Result<String, String> {
    let mut out = String::from(HEADER);
    out.push_str("//\n// 来源：`HSTracker/Logging/Enums/*.swift` 与 `Database.swift` 的 `mechanics` 表。\n\n");
    let simple: [(&str, &SwiftEnum, &str); 7] = [
        (
            "GameTag",
            &enums.game_tag,
            "Swift `GameTag`（`GameTag.swift`），值 = rawValue。",
        ),
        (
            "CardType",
            &enums.card_type,
            "Swift `CardType`（`CardType.swift`），值 = rawValue。",
        ),
        (
            "CardClass",
            &enums.card_class,
            "Swift `CardClass`（`CardClass.swift`），值 = `allCases` 下标（= `CLASS` 标签值）。",
        ),
        (
            "Race",
            &enums.race,
            "Swift `Race`（`Race.swift`），值 = `allCases` 下标（= `CARDRACE` 标签值）。",
        ),
        (
            "Rarity",
            &enums.rarity,
            "Swift `Rarity`（`Rarity.swift`），值 = `allCases` 下标（= `RARITY` 标签值）。",
        ),
        (
            "SpellSchool",
            &enums.spell_school,
            "Swift `SpellSchool`（`SpellSchool.swift`），值 = rawValue。",
        ),
        (
            "MultiClassGroup",
            &enums.multi_class_group,
            "Swift `MultiClassGroup`（`MultiClassGroup.swift`），值 = rawValue。",
        ),
    ];
    for (rust, e, doc) in simple {
        // 日志里按名解析的只有 `GameTag`（`tag=`）与 `CardType`（`CARDTYPE` 的 `value=`）。
        let log_names = matches!(rust, "GameTag" | "CardType");
        gen_simple_enum(&mut out, rust, e, doc, log_names)?;
    }
    gen_card_set(&mut out, enums)?;
    out.push_str("/// 旧版 `Database.mechanics`：机制标签号 → 机制名，按标签号升序。\n");
    out.push_str("pub const MECHANIC_NAMES: &[(u32, &str)] = &[\n");
    for (id, name) in mechanics {
        let _ = writeln!(out, "    ({id}, \"{name}\"),");
    }
    out.push_str("];\n\n");
    out.push_str(LOG_NAME_HASH_FN);
    Ok(out)
}

/// `hs-model/src/generated/log_enums.rs`：日志 `value=` 按名解析用的领域枚举。
pub(crate) fn log_enums_rs(enums: &[SwiftEnum]) -> Result<String, String> {
    let mut out = String::from(HEADER);
    out.push_str("//\n// 来源：`HSTracker/Logging/Enums/{Zone,Step,PlayState,Mulligan,State,TagClass}.swift`。\n// 旧版 `TagChangeHandler.parseTag` 按这些枚举的 `init?(rawString:)` 解析对应标签的 `value=`。\n\n");
    for e in enums {
        let doc = format!("Swift `{0}`（`{0}.swift`），值 = rawValue。", e.name);
        gen_simple_enum(&mut out, &e.name, e, &doc, true)?;
    }
    out.truncate(out.trim_end().len());
    out.push_str("\n\n");
    out.push_str(LOG_NAME_HASH_FN);
    Ok(out)
}

fn ident(card_id: &str) -> Result<String, String> {
    let valid = card_id
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && card_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid || NOT_RAW.contains(&card_id) {
        return Err(format!(
            "cardId `{card_id}` 不是合法的 Rust 标识符，需扩展命名规则"
        ));
    }
    if KEYWORDS.contains(&card_id) {
        Ok(format!("r#{card_id}"))
    } else {
        Ok(card_id.to_owned())
    }
}

fn doc_text(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

/// `generated/cards.rs`
pub(crate) fn cards_rs(cards: &[Card]) -> Result<String, String> {
    let mut out = String::with_capacity(cards.len() * 100);
    out.push_str(HEADER);
    out.push_str("//\n// 卡牌常量：每张卡一个 `CardIdx`，以永不改动的 `cardId` 命名（blueprint §5.1），\n// doc comment 写中文名 / 英文名。\n\n");
    out.push_str("#![allow(non_upper_case_globals)]\n\nuse crate::CardIdx;\n");
    let mut seen = HashSet::new();
    for (i, c) in cards.iter().enumerate() {
        if !seen.insert(c.card_id.as_str()) {
            return Err(format!("cardId `{}` 重复，无法生成常量", c.card_id));
        }
        let _ = write!(
            out,
            "\n/// {} / {}\npub const {}: CardIdx = CardIdx({i});\n",
            doc_text(&c.name_zh),
            doc_text(&c.name_en),
            ident(&c.card_id)?
        );
    }
    Ok(out)
}

/// `generated/mod.rs`
pub(crate) fn mod_rs(build: u32, card_count: usize, bin_sha256: &str) -> String {
    format!(
        "{HEADER}
#[rustfmt::skip]
pub mod cards;
#[rustfmt::skip]
pub mod enums;

/// 生成时的客户端 build。
pub(crate) const BUILD: u32 = {build};
/// 卡牌数。
pub(crate) const CARD_COUNT: u32 = {card_count};
/// 生成时 `CardDefs.bin` 的 sha256。
pub(crate) const CARD_DEFS_SHA256: &str =
    \"{bin_sha256}\";
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idents_and_names() {
        assert_eq!(camel("physical_combat"), "PhysicalCombat");
        assert_eq!(camel("race_27"), "Race27");
        assert_eq!(camel("class"), "Class");
        assert_eq!(ident("CS2_231").unwrap(), "CS2_231");
        assert_eq!(ident("type").unwrap(), "r#type");
        assert!(ident("self").is_err());
        assert!(ident("1abc").is_err());
        assert!(ident("A-B").is_err());
        assert_eq!(rust_const_name("GameTag"), "GAME_TAG");
        assert_eq!(rust_const_name("Zone"), "ZONE");
    }

    #[test]
    fn log_name_hash_is_case_insensitive() {
        assert_eq!(
            log_name_hash("ZONE_POSITION"),
            log_name_hash("zone_position")
        );
        assert_ne!(log_name_hash("zone"), log_name_hash("step"));
    }
}
