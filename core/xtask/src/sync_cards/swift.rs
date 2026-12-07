//! 解析旧版 Swift 枚举源码（`HSTracker/Logging/Enums/*.swift`），作为生成 Rust 枚举与解释卡牌标签的唯一来源。
//!
//! 只认这几个文件里实际出现的写法：`case a, b`、`case a = 1,` 换行续写、行尾 `//` 注释、反引号关键字。
//! 碰到看不懂的行直接报错，不猜。

use std::collections::{BTreeMap, BTreeSet};

/// 一个 Swift 枚举：按声明顺序的 `(case 名, 值)`。
///
/// 值的含义：`Int` 枚举是 rawValue（隐式值按 Swift 规则从 0 或上一个值 +1 递推）；
/// `String` 枚举是 `allCases` 下标（旧版 `Rarity.allCases[safeIndex:]` 等都按下标取）。
#[derive(Debug, Clone)]
pub(crate) struct SwiftEnum {
    pub(crate) name: String,
    pub(crate) cases: Vec<(String, i64)>,
}

impl SwiftEnum {
    pub(crate) fn value_of(&self, case: &str) -> Result<i64, String> {
        self.cases
            .iter()
            .find(|(n, _)| n == case)
            .map(|(_, v)| *v)
            .ok_or_else(|| format!("Swift 枚举 {} 里没有 case `{case}`", self.name))
    }

    pub(crate) fn name_of(&self, value: i64) -> Option<&str> {
        self.cases
            .iter()
            .find(|(_, v)| *v == value)
            .map(|(n, _)| n.as_str())
    }

    pub(crate) fn contains(&self, case: &str) -> bool {
        self.cases.iter().any(|(n, _)| n == case)
    }
}

/// `sync-cards` 用到的全部 Swift 枚举与常量表。
#[derive(Debug, Clone)]
pub(crate) struct SwiftEnums {
    pub(crate) game_tag: SwiftEnum,
    pub(crate) card_set: SwiftEnum,
    pub(crate) card_set_int: SwiftEnum,
    pub(crate) card_type: SwiftEnum,
    pub(crate) card_class: SwiftEnum,
    pub(crate) race: SwiftEnum,
    pub(crate) rarity: SwiftEnum,
    pub(crate) spell_school: SwiftEnum,
    pub(crate) multi_class_group: SwiftEnum,
    /// `CardSet.wildSets`
    pub(crate) wild_sets: BTreeSet<String>,
    /// `CardSet.classicSets`
    pub(crate) classic_sets: BTreeSet<String>,
    /// `RaceUtils.tagRaceMap`：标签号 → Race case 名。
    pub(crate) tag_race_map: BTreeMap<i64, String>,
}

/// 枚举源文件（相对仓库根），顺序固定，用于 lock 里的摘要。
pub(crate) const SOURCE_FILES: &[&str] = &[
    "HSTracker/Logging/Enums/GameTag.swift",
    "HSTracker/Logging/Enums/CardSet.swift",
    "HSTracker/Logging/Enums/CardType.swift",
    "HSTracker/Logging/Enums/CardClass.swift",
    "HSTracker/Logging/Enums/Race.swift",
    "HSTracker/Logging/Enums/Rarity.swift",
    "HSTracker/Logging/Enums/SpellSchool.swift",
    "HSTracker/Logging/Enums/MultiClassGroup.swift",
];

/// 日志取值枚举源文件（相对仓库根），顺序固定，用于 lock 里的摘要；生成到 `hs-model`。
///
/// 旧版 `TagChangeHandler.parseTag` 按这些枚举的 `init?(rawString:)` 解析 `value=`
/// （`CardType` 已在 [`SOURCE_FILES`] 里，生成在 `hs-carddb`）。
pub(crate) const LOG_ENUM_FILES: &[(&str, &str)] = &[
    ("HSTracker/Logging/Enums/Zone.swift", "Zone"),
    ("HSTracker/Logging/Enums/Step.swift", "Step"),
    ("HSTracker/Logging/Enums/PlayState.swift", "PlayState"),
    ("HSTracker/Logging/Enums/Mulligan.swift", "Mulligan"),
    ("HSTracker/Logging/Enums/State.swift", "State"),
    ("HSTracker/Logging/Enums/TagClass.swift", "TagClass"),
];

/// 解析 [`LOG_ENUM_FILES`]；`sources` 与之一一对应。只收 `Int` 枚举。
pub(crate) fn parse_log_enums(sources: &[String]) -> Result<Vec<SwiftEnum>, String> {
    if sources.len() != LOG_ENUM_FILES.len() {
        return Err(format!("需要 {} 个日志枚举源文件", LOG_ENUM_FILES.len()));
    }
    let mut out = Vec::new();
    for (src, (_, name)) in sources.iter().zip(LOG_ENUM_FILES) {
        if !find_enum(src, name)?.0 {
            return Err(format!("{name} 不是 Int 枚举"));
        }
        out.push(parse_enum(src, name)?);
    }
    Ok(out)
}

impl SwiftEnums {
    /// `sources` 与 [`SOURCE_FILES`] 一一对应。
    pub(crate) fn parse(sources: &[String]) -> Result<Self, String> {
        let [
            game_tag,
            card_set,
            card_type,
            card_class,
            race,
            rarity,
            spell_school,
            mcg,
        ] = sources
        else {
            return Err(format!("需要 {} 个 Swift 源文件", SOURCE_FILES.len()));
        };
        Ok(Self {
            game_tag: parse_enum(game_tag, "GameTag")?,
            card_set: parse_enum(card_set, "CardSet")?,
            card_set_int: parse_enum(card_set, "CardSetInt")?,
            card_type: parse_enum(card_type, "CardType")?,
            card_class: parse_enum(card_class, "CardClass")?,
            race: parse_enum(race, "Race")?,
            rarity: parse_enum(rarity, "Rarity")?,
            spell_school: parse_enum(spell_school, "SpellSchool")?,
            multi_class_group: parse_enum(mcg, "MultiClassGroup")?,
            wild_sets: parse_set_list(card_set, "wildSets")?,
            classic_sets: parse_set_list(card_set, "classicSets")?,
            tag_race_map: parse_tag_race_map(race)?,
        })
    }
}

fn strip_comment(line: &str) -> &str {
    match line.find("//") {
        Some(i) => &line[..i],
        None => line,
    }
}

/// 找到 `enum <name>:` 的声明，返回 (是否 Int 枚举, `{` 之后的正文)。
fn find_enum<'a>(src: &'a str, name: &str) -> Result<(bool, &'a str), String> {
    let needle = format!("enum {name}:");
    let start = src
        .find(&needle)
        .ok_or_else(|| format!("找不到 `{needle}`"))?;
    let decl_end = src[start..]
        .find('{')
        .ok_or_else(|| format!("`{needle}` 后面没有 `{{`"))?;
    let decl = &src[start + needle.len()..start + decl_end];
    let is_int = decl.split(',').next().map(str::trim) == Some("Int");
    let is_string = decl.split(',').next().map(str::trim) == Some("String");
    if !is_int && !is_string {
        return Err(format!("{name} 既不是 Int 也不是 String 枚举：`{decl}`"));
    }
    Ok((is_int, &src[start + decl_end + 1..]))
}

fn parse_enum(src: &str, name: &str) -> Result<SwiftEnum, String> {
    let (is_int, body) = find_enum(src, name)?;
    let mut items = String::new();
    for line in body.lines() {
        let code = strip_comment(line).trim();
        let stop = [
            "static ", "init", "func ", "var ", "public ", "private ", "}",
        ];
        if stop.iter().any(|s| code.starts_with(s)) {
            break;
        }
        // 新的 `case` 语句开头等于一个分隔符（上一行 `case all, invalid` 末尾没有逗号）
        if code.starts_with("case ") {
            items.push(',');
        }
        items.push_str(code);
        items.push(' ');
    }
    let mut cases = Vec::new();
    let mut next: i64 = 0;
    for raw in items.split(',') {
        let mut item = raw.trim();
        // `case` 可以出现在逗号分隔项的开头（多条 case 语句）
        while let Some(rest) = item.strip_prefix("case ") {
            item = rest.trim();
        }
        if item.is_empty() {
            continue;
        }
        let (case_name, value) = match item.split_once('=') {
            Some((n, v)) => {
                if !is_int {
                    return Err(format!("{name} 是 String 枚举，不应写显式值：`{item}`"));
                }
                let v: i64 = v
                    .trim()
                    .parse()
                    .map_err(|_| format!("{name} 的值不是整数：`{item}`"))?;
                (n.trim(), v)
            }
            None => (item, next),
        };
        let case_name = case_name.trim_matches('`');
        if case_name.is_empty()
            || !case_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(format!("{name} 有看不懂的 case：`{item}`"));
        }
        if cases.iter().any(|(n, _)| n == case_name) {
            return Err(format!("{name} 的 case 重名：{case_name}"));
        }
        if cases.iter().any(|(_, v)| *v == value) {
            return Err(format!("{name} 的值重复：{case_name} = {value}"));
        }
        cases.push((case_name.to_owned(), value));
        next = value + 1;
    }
    if cases.is_empty() {
        return Err(format!("{name} 没解析出任何 case"));
    }
    Ok(SwiftEnum {
        name: name.to_owned(),
        cases,
    })
}

/// `static let <name>: Set<CardSet> = [ .a, .b ]`
fn parse_set_list(src: &str, name: &str) -> Result<BTreeSet<String>, String> {
    let needle = format!("static let {name}");
    let start = src
        .find(&needle)
        .ok_or_else(|| format!("找不到 `{needle}`"))?;
    let rest = &src[start..];
    let open = rest
        .find("= [")
        .ok_or_else(|| format!("`{needle}` 没有 `= [`"))?
        + 2;
    let close = rest[open..]
        .find(']')
        .ok_or_else(|| format!("`{needle}` 没有 `]`"))?;
    let mut out = BTreeSet::new();
    for item in rest[open + 1..open + close].split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let case = item
            .strip_prefix('.')
            .ok_or_else(|| format!("`{needle}` 有看不懂的项：`{item}`"))?;
        out.insert(case.to_owned());
    }
    Ok(out)
}

/// `RaceUtils.tagRaceMap`：`2524: Race.bloodelf,`
fn parse_tag_race_map(src: &str) -> Result<BTreeMap<i64, String>, String> {
    let start = src
        .find("static let tagRaceMap")
        .ok_or("找不到 RaceUtils.tagRaceMap")?;
    let rest = &src[start..];
    let open = rest.find("= [").ok_or("tagRaceMap 没有 `= [`")? + 2;
    let close = rest[open..].find(']').ok_or("tagRaceMap 没有 `]`")?;
    let mut out = BTreeMap::new();
    for item in rest[open + 1..open + close].split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let (k, v) = item
            .split_once(':')
            .ok_or_else(|| format!("tagRaceMap 看不懂：`{item}`"))?;
        let k: i64 = k
            .trim()
            .parse()
            .map_err(|_| format!("tagRaceMap 键不是整数：`{item}`"))?;
        let v = v
            .trim()
            .strip_prefix("Race.")
            .ok_or_else(|| format!("tagRaceMap 值看不懂：`{item}`"))?;
        out.insert(k, v.to_owned());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_int_and_string_enums() {
        let src = "enum A: Int, CaseIterable {\n    case x = 1,\n    `class` = 5, // c\n    y\n\n    static var lookup = 1\n}\n\
                   enum B: String, CaseIterable {\n    case all, invalid // fake\n    case p,\n    q\n    static let wildSets: Set<B> = [ .p,\n .q ]\n}\n";
        let a = parse_enum(src, "A").unwrap();
        assert_eq!(
            a.cases,
            vec![("x".into(), 1), ("class".into(), 5), ("y".into(), 6)]
        );
        let b = parse_enum(src, "B").unwrap();
        let names: Vec<_> = b.cases.iter().map(|(n, v)| (n.as_str(), *v)).collect();
        assert_eq!(names, [("all", 0), ("invalid", 1), ("p", 2), ("q", 3)]);
        let wild = parse_set_list(src, "wildSets").unwrap();
        assert_eq!(wild.into_iter().collect::<Vec<_>>(), ["p", "q"]);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_enum("enum A: Int {\n case x = y\n}", "A").is_err());
        assert!(parse_enum("enum A: Int {\n case x = 1, z = 1\n}", "A").is_err());
        assert!(parse_enum("enum A: Double {\n case x\n}", "A").is_err());
    }
}
