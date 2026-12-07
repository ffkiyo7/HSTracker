//! 测试用的**独立**参照实现：手写 XML 扫描器 + 直接从旧版 Swift 源码（枚举文件与
//! `Database.swift` 的 `apply(tag:)` switch）推导标签语义，不复用 xtask 的任何代码
//! （xtask 用 quick-xml 与手抄的分派表）。两边对上才算 `CardDefs.bin` 正确。

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(crate) fn warn_skip(what: &str) {
    eprintln!("\n⚠️⚠️⚠️  跳过：{what}  ⚠️⚠️⚠️\n");
}

/// 先查 GM7 `hstracker-corpus/carddefs/<build>/`，找不到再查本仓库或主仓库根目录
/// （worktree 时为 `git --git-common-dir` 的上级）下的 `downloaded-frameworks/cards/<build>/CardDefs.xml`。
pub(crate) fn find_card_defs_xml(build: u32) -> Option<PathBuf> {
    let gm7 = std::env::var_os("HSTRACKER_GM7_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Volumes/GM7"));
    let gm7_xml = gm7.join(format!("hstracker-corpus/carddefs/{build}/CardDefs.xml"));
    if gm7_xml.is_file() {
        return Some(gm7_xml);
    }
    let rel = format!("downloaded-frameworks/cards/{build}/CardDefs.xml");
    let local = repo_root().join(&rel);
    if local.is_file() {
        return Some(local);
    }
    let out = Command::new("git")
        .arg("-C")
        .arg(repo_root())
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()?;
    let common = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    let p = common.parent()?.join(&rel);
    p.is_file().then_some(p)
}

// ---------------------------------------------------------------- XML ----

#[derive(Debug, Clone, Default)]
pub(crate) struct XEntity {
    pub(crate) card_id: String,
    pub(crate) dbf_id: i32,
    /// (id, value, 是否 ReferencedTag)
    pub(crate) tags: Vec<(i32, i32, bool)>,
    /// (tag_id, zhCN, enUS)
    pub(crate) locs: Vec<(i32, Option<String>, Option<String>)>,
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let end = rest[i..].find(';').expect("实体没有 ;") + i;
        let name = &rest[i + 1..end];
        match name {
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "amp" => out.push('&'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let code = if let Some(h) = name.strip_prefix("#x") {
                    u32::from_str_radix(h, 16).expect("十六进制字符引用")
                } else {
                    name.strip_prefix('#')
                        .expect("未知实体")
                        .parse()
                        .expect("十进制字符引用")
                };
                out.push(char::from_u32(code).expect("非法字符"));
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn attrs(s: &str) -> HashMap<&str, String> {
    let mut m = HashMap::new();
    let mut rest = s;
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq].trim();
        let close = rest[eq + 2..].find('"').expect("属性没闭合") + eq + 2;
        let v = unescape(&rest[eq + 2..close]).replace(['\t', '\n', '\r'], " ");
        m.insert(key, v);
        rest = &rest[close + 1..];
    }
    m
}

/// 手写扫描器，语义同旧版 `CardDefsCompiler` 的 `Transcoder`。
pub(crate) fn parse_xml(xml: &str) -> Vec<XEntity> {
    let mut out = Vec::new();
    let mut cur = XEntity::default();
    let mut loc_open = false;
    let mut lang: Option<String> = None;
    let mut text = String::new();
    let mut pos = 0;
    let b = xml.as_bytes();
    while let Some(off) = xml[pos..].find('<') {
        let lt = pos + off;
        if lang.is_some() {
            text.push_str(&unescape(&xml[pos..lt]));
        }
        if xml[lt..].starts_with("<!--") {
            pos = xml[lt..].find("-->").expect("注释没闭合") + lt + 3;
            continue;
        }
        if xml[lt..].starts_with("<![CDATA[") {
            // 旧版不处理 foundCDATA：丢弃
            pos = xml[lt..].find("]]>").expect("CDATA 没闭合") + lt + 3;
            continue;
        }
        let gt = xml[lt..].find('>').expect("标签没闭合") + lt;
        pos = gt + 1;
        if b[lt + 1] == b'?' || b[lt + 1] == b'!' {
            continue;
        }
        let (closing, inner) = if b[lt + 1] == b'/' {
            (true, &xml[lt + 2..gt])
        } else {
            (false, &xml[lt + 1..gt])
        };
        let empty = !closing && inner.ends_with('/');
        let inner = inner.trim_end_matches('/');
        let name_end = inner
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(inner.len());
        let name = &inner[..name_end];
        if !closing {
            let a = attrs(&inner[name_end..]);
            let int = |k: &str| a.get(k).and_then(|v| v.parse::<i32>().ok());
            match name {
                "Entity" => {
                    cur = XEntity {
                        card_id: a.get("CardID").cloned().unwrap_or_default(),
                        dbf_id: int("ID").unwrap_or(0),
                        ..XEntity::default()
                    };
                }
                "Tag" => {
                    if let Some(id) = int("enumID") {
                        if a.get("type").map(String::as_str) == Some("LocString") {
                            cur.locs.push((id, None, None));
                            loc_open = true;
                        } else {
                            cur.tags.push((id, int("value").unwrap_or(0), false));
                        }
                    }
                }
                "ReferencedTag" => {
                    if let Some(id) = int("enumID") {
                        cur.tags.push((id, 0, true));
                    }
                }
                other => {
                    if loc_open {
                        lang = Some(other.to_owned());
                        text.clear();
                    }
                }
            }
        }
        if closing || empty {
            match name {
                "Entity" => out.push(std::mem::take(&mut cur)),
                "Tag" => loc_open = false,
                other => {
                    if lang.as_deref() == Some(other) {
                        let v = std::mem::take(&mut text);
                        if let Some(slot) = cur.locs.last_mut() {
                            match other {
                                "zhCN" if slot.1.is_none() => slot.1 = Some(v),
                                "enUS" if slot.2.is_none() => slot.2 = Some(v),
                                _ => {}
                            }
                        }
                        lang = None;
                    }
                }
            }
        }
    }
    out
}

// -------------------------------------------------------------- Swift ----

fn enum_body<'a>(src: &'a str, name: &str) -> (&'a str, &'a str) {
    let i = src.find(&format!("enum {name}:")).expect("找不到枚举");
    let decl_end = src[i..].find('{').unwrap() + i;
    let kind = src[i..decl_end]
        .split(':')
        .nth(1)
        .unwrap()
        .split(',')
        .next()
        .unwrap()
        .trim();
    (kind, &src[decl_end + 1..])
}

/// 声明顺序的 (case 名, 值)：Int 枚举为 rawValue，String 枚举为 allCases 下标。
pub(crate) fn swift_cases(src: &str, name: &str) -> Vec<(String, i64)> {
    let (kind, body) = enum_body(src, name);
    let mut out = Vec::new();
    let mut next = 0i64;
    for line in body.lines() {
        let code = line.split("//").next().unwrap().trim();
        if ["static", "init", "func", "var", "public", "private", "}"]
            .iter()
            .any(|s| code.starts_with(s))
        {
            break;
        }
        for item in code.trim_start_matches("case ").split(',') {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            let (n, v) = match item.split_once('=') {
                Some((n, v)) => (n.trim(), v.trim().parse::<i64>().unwrap()),
                None => (
                    item,
                    if kind == "Int" {
                        next
                    } else {
                        out.len() as i64
                    },
                ),
            };
            out.push((n.trim_matches('`').to_owned(), v));
            next = v + 1;
        }
    }
    out
}

fn bracket_items<'a>(src: &'a str, anchor: &str) -> Vec<&'a str> {
    let i = src
        .find(anchor)
        .unwrap_or_else(|| panic!("找不到 {anchor}"));
    let open = src[i..].find("= [").unwrap() + i + 3;
    let close = src[open..].find(']').unwrap() + open;
    src[open..close]
        .lines()
        .map(|l| l.split("//").next().unwrap())
        .collect::<Vec<_>>()
        .join(" ")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            // 借用回原串：找到第一次出现位置
            let at = src[open..close].find(s).unwrap() + open;
            &src[at..at + s.len()]
        })
        .collect()
}

/// 从旧版源码推导出的标签语义。
#[derive(Debug)]
pub(crate) struct Swift {
    pub(crate) tag: HashMap<String, i64>,
    pub(crate) card_set: Vec<String>,
    pub(crate) card_set_int: HashMap<i64, String>,
    pub(crate) wild: HashSet<String>,
    pub(crate) classic: HashSet<String>,
    pub(crate) rarity: Vec<String>,
    pub(crate) class: Vec<String>,
    pub(crate) race_len: usize,
    pub(crate) race_index: HashMap<String, i64>,
    pub(crate) card_type_raw: HashSet<i64>,
    pub(crate) mcg_raw: HashSet<i64>,
    pub(crate) spell_school_raw: HashSet<i64>,
    pub(crate) tag_race: HashMap<i64, i64>,
    pub(crate) mechanics: HashMap<i64, String>,
    pub(crate) brawl_heroes: HashMap<String, String>,
    /// `apply(tag:)`：标签号 → 被赋值的 Card 字段（Swift switch 先匹配先赢）
    pub(crate) dispatch: HashMap<i64, String>,
}

/// 战棋/佣兵专用、不迁的 `Card` 字段（xtask 注释里同样列出）。
pub(crate) const BG_MERC_ONLY_FIELDS: &[&str] = &[
    "techLevel",
    "battlegroundsPoolMinion",
    "isBaconDuosExclusive",
    "battlegroundsSkinParentId",
    "mercenariesAbilityCooldown",
    "isBaconPoolSpell",
    "baconTripleUpgradeMinionId",
    "isBaconBuddy",
    "baconTripledBaseMinionId",
    "onlyGoldInGuide",
    "baconEvolutionCardId",
    "baconSubsetRaces",
    "baconHeroPowerBaseHeroId",
];

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

impl Swift {
    pub(crate) fn load() -> Self {
        let en = "HSTracker/Logging/Enums/";
        let game_tag = read(&format!("{en}GameTag.swift"));
        let card_set_src = read(&format!("{en}CardSet.swift"));
        let race_src = read(&format!("{en}Race.swift"));
        let db_src = read("HSTracker/Database/Database.swift");

        let tag: HashMap<String, i64> = swift_cases(&game_tag, "GameTag").into_iter().collect();
        let t = |n: &str| *tag.get(n).unwrap_or_else(|| panic!("GameTag.{n}"));
        let gt_ref = |s: &str| -> i64 {
            let n = s
                .strip_prefix("GameTag.")
                .and_then(|s| s.strip_suffix(".rawValue"))
                .unwrap_or_else(|| panic!("看不懂 {s}"));
            t(n)
        };

        let race: Vec<(String, i64)> = swift_cases(&race_src, "Race");
        let race_index: HashMap<String, i64> = race.iter().cloned().collect();
        let mut tag_race = HashMap::new();
        for item in bracket_items(&race_src, "static let tagRaceMap") {
            let (k, v) = item.split_once(':').unwrap();
            let v = v.trim().strip_prefix("Race.").unwrap();
            tag_race.insert(k.trim().parse::<i64>().unwrap(), race_index[v]);
        }

        let mut mechanics = HashMap::new();
        for item in bracket_items(&db_src, "static let mechanics") {
            let (k, v) = item.split_once(':').unwrap();
            mechanics.insert(gt_ref(k.trim()), v.trim().trim_matches('"').to_owned());
        }
        let mut brawl_heroes = HashMap::new();
        for item in bracket_items(&db_src, "static let multiClassBrawlHeroes") {
            let (k, v) = item.split_once(':').unwrap();
            brawl_heroes.insert(
                k.trim().trim_matches('"').to_owned(),
                v.trim().trim_start_matches('.').to_owned(),
            );
        }

        // apply(tag:) 的 switch：按 case 顺序，先插入者优先
        let start = db_src.find("private func apply(tag id: Int").unwrap();
        let sw = db_src[start..].find("switch id {").unwrap() + start;
        let end = db_src[sw..].find("default:").unwrap() + sw;
        let mut dispatch = HashMap::new();
        let mut blocks: Vec<(String, String)> = Vec::new();
        let mut in_pattern = false;
        for line in db_src[sw..end].lines().skip(1) {
            let code = line.trim();
            if let Some(p) = code.strip_prefix("case ") {
                blocks.push((p.to_owned(), String::new()));
                in_pattern = !p.ends_with(':');
            } else if in_pattern {
                let last = blocks.last_mut().unwrap();
                last.0.push(' ');
                last.0.push_str(code);
                in_pattern = !code.ends_with(':');
            } else if let Some(last) = blocks.last_mut() {
                last.1.push_str(code);
                last.1.push('\n');
            }
        }
        for (pattern, body) in &blocks {
            // 第一个 `currentCard?.<字段> =` 或 `currentCard?.<字段>.append`
            let mut field = None;
            let mut rest = body.as_str();
            while let Some(i) = rest.find("currentCard?.") {
                let after = &rest[i + "currentCard?.".len()..];
                let name_len = after
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(after.len());
                let tail = after[name_len..].trim_start();
                if tail.starts_with("= ") || tail.starts_with(".append") {
                    field = Some(after[..name_len].to_owned());
                    break;
                }
                rest = &after[name_len..];
            }
            let field = field.unwrap_or_else(|| panic!("case {pattern} 没有字段赋值"));
            for item in pattern.trim_end_matches(':').split(',') {
                let item = item.trim();
                let id = item.parse::<i64>().unwrap_or_else(|_| gt_ref(item));
                dispatch.entry(id).or_insert_with(|| field.clone());
            }
        }

        let cases = |file: &str, name: &str| swift_cases(&read(&format!("{en}{file}")), name);
        Self {
            card_set: swift_cases(&card_set_src, "CardSet")
                .into_iter()
                .map(|(n, _)| n)
                .collect(),
            card_set_int: swift_cases(&card_set_src, "CardSetInt")
                .into_iter()
                .map(|(n, v)| (v, n))
                .collect(),
            wild: bracket_items(&card_set_src, "static let wildSets")
                .iter()
                .map(|s| s.trim_start_matches('.').to_owned())
                .collect(),
            classic: bracket_items(&card_set_src, "static let classicSets")
                .iter()
                .map(|s| s.trim_start_matches('.').to_owned())
                .collect(),
            rarity: cases("Rarity.swift", "Rarity")
                .into_iter()
                .map(|(n, _)| n)
                .collect(),
            class: cases("CardClass.swift", "CardClass")
                .into_iter()
                .map(|(n, _)| n)
                .collect(),
            race_len: race.len(),
            race_index,
            card_type_raw: cases("CardType.swift", "CardType")
                .into_iter()
                .map(|(_, v)| v)
                .collect(),
            mcg_raw: cases("MultiClassGroup.swift", "MultiClassGroup")
                .into_iter()
                .map(|(_, v)| v)
                .collect(),
            spell_school_raw: cases("SpellSchool.swift", "SpellSchool")
                .into_iter()
                .map(|(_, v)| v)
                .collect(),
            tag_race,
            mechanics,
            brawl_heroes,
            dispatch,
            tag,
        }
    }

    pub(crate) fn class_index(&self, name: &str) -> i64 {
        self.class.iter().position(|c| c == name).unwrap() as i64
    }
}

// ----------------------------------------------------------- 期望卡牌 ----

/// 参照实现算出的一张卡（字段与 `hs_carddb::Card` 访问器一一对应，枚举以数值比较）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Expected {
    pub(crate) card_id: String,
    pub(crate) dbf_id: u32,
    pub(crate) ints: BTreeMap<&'static str, i64>,
    pub(crate) bools: BTreeMap<&'static str, bool>,
    pub(crate) set: Option<u32>,
    pub(crate) faction: Option<u32>,
    pub(crate) races: Vec<u32>,
    pub(crate) race_tags: Vec<u32>,
    pub(crate) mechanics: Vec<u32>,
    pub(crate) name_zh: String,
    pub(crate) name_en: String,
    pub(crate) text_zh: String,
    pub(crate) text_en: String,
}

/// 旧版 `load` + `finish`。`None` = 整张被丢（系列不认识或不在 CardSet）。
pub(crate) fn expected(sw: &Swift, e: &XEntity) -> Option<Expected> {
    let idx_or_zero = |len: usize, v: i32| {
        if v >= 0 && (v as usize) < len {
            i64::from(v)
        } else {
            0
        }
    };
    let mut ints: BTreeMap<&'static str, i64> = [
        "cost",
        "attack",
        "health",
        "overload",
        "cost_blood",
        "cost_frost",
        "cost_unholy",
        "multiple_classes",
        "tourist",
        "hero_power_dbf_id",
        "card_type",
        "race",
        "multi_class_group",
        "spell_school",
    ]
    .into_iter()
    .map(|k| (k, 0))
    .collect();
    // Swift `Card` 默认值：rarity = .free，playerClass = .neutral
    ints.insert(
        "rarity",
        sw.rarity.iter().position(|r| r == "free").unwrap() as i64,
    );
    ints.insert("class", sw.class_index("neutral"));
    let mut bools: BTreeMap<&'static str, bool> = [
        "collectible",
        "is_standard",
        "hide_stats",
        "zilliax_functional",
        "zilliax_cosmetic",
        "is_old_god",
        "hide_cost",
    ]
    .into_iter()
    .map(|k| (k, false))
    .collect();
    let mut set = None;
    let mut faction = None;
    let (mut races, mut race_tags, mut mechanics) = (Vec::new(), Vec::new(), Vec::new());
    for &(id, v, referenced) in &e.tags {
        let id64 = i64::from(id);
        if referenced {
            if sw.mechanics.contains_key(&id64) {
                mechanics.push(id as u32);
            }
            continue;
        }
        let Some(field) = sw.dispatch.get(&id64) else {
            continue;
        };
        match field.as_str() {
            "health" => *ints.get_mut("health").unwrap() = v.into(),
            "attack" => *ints.get_mut("attack").unwrap() = v.into(),
            "cost" => *ints.get_mut("cost").unwrap() = v.into(),
            "overload" => *ints.get_mut("overload").unwrap() = v.into(),
            "costBlood" => *ints.get_mut("cost_blood").unwrap() = v.into(),
            "costFrost" => *ints.get_mut("cost_frost").unwrap() = v.into(),
            "costUnholy" => *ints.get_mut("cost_unholy").unwrap() = v.into(),
            "multipleClasses" => *ints.get_mut("multiple_classes").unwrap() = v.into(),
            "tourist" => *ints.get_mut("tourist").unwrap() = v.into(),
            "heroPowerDbfId" => *ints.get_mut("hero_power_dbf_id").unwrap() = v.into(),
            "rarity" => *ints.get_mut("rarity").unwrap() = idx_or_zero(sw.rarity.len(), v),
            "playerClass" => *ints.get_mut("class").unwrap() = idx_or_zero(sw.class.len(), v),
            "type" => {
                *ints.get_mut("card_type").unwrap() = if sw.card_type_raw.contains(&v.into()) {
                    v.into()
                } else {
                    0
                }
            }
            "multiClassGroup" => {
                *ints.get_mut("multi_class_group").unwrap() = if sw.mcg_raw.contains(&v.into()) {
                    v.into()
                } else {
                    0
                }
            }
            "spellSchool" => {
                *ints.get_mut("spell_school").unwrap() = if sw.spell_school_raw.contains(&v.into())
                {
                    v.into()
                } else {
                    0
                }
            }
            "race" => {
                let r = idx_or_zero(sw.race_len, v);
                *ints.get_mut("race").unwrap() = r;
                races.push(r as u32);
            }
            "races" => {
                if let Some(&r) = sw.tag_race.get(&id64) {
                    races.push(r as u32);
                    race_tags.push(id as u32);
                }
            }
            "mechanics" => {
                if sw.mechanics.contains_key(&id64) {
                    mechanics.push(id as u32);
                }
            }
            "collectible" => *bools.get_mut("collectible").unwrap() = v > 0,
            "hideStats" => *bools.get_mut("hide_stats").unwrap() = v > 0,
            "zilliaxCustomizableFunctionalModule" => {
                *bools.get_mut("zilliax_functional").unwrap() = v > 0
            }
            "zilliaxCustomizableCosmeticModule" => {
                *bools.get_mut("zilliax_cosmetic").unwrap() = v > 0
            }
            "isOldGod" => *bools.get_mut("is_old_god").unwrap() = v > 0,
            "hideCostTag" => *bools.get_mut("hide_cost").unwrap() = v == 1,
            "faction" => {
                if v > 0 {
                    faction = Some(id as u32);
                }
            }
            "set" => {
                let name = sw.card_set_int.get(&i64::from(v))?;
                if !sw.card_set.contains(name) {
                    return None;
                }
                set = Some(v as u32);
                *bools.get_mut("is_standard").unwrap() =
                    !sw.wild.contains(name) && !sw.classic.contains(name);
            }
            other => assert!(
                BG_MERC_ONLY_FIELDS.contains(&other),
                "Database.swift apply(tag:) 出现参照实现不认识的字段 `{other}`：要么迁移它，要么列入战棋/佣兵专用清单"
            ),
        }
    }
    let cardname = sw.tag["cardname"] as i32;
    let cardtext = sw.tag["cardtext"] as i32;
    let (mut name_zh, mut name_en) = ("unknown".to_owned(), String::new());
    let (mut text_zh, mut text_en) = (String::new(), String::new());
    for (tag_id, zh, en) in &e.locs {
        let (z, n) = if *tag_id == cardname {
            (&mut name_zh, &mut name_en)
        } else if *tag_id == cardtext {
            (&mut text_zh, &mut text_en)
        } else {
            continue;
        };
        if let Some(v) = zh {
            z.clone_from(v);
        }
        if let Some(v) = en {
            n.clone_from(v);
        }
    }
    if ints["class"] == sw.class_index("neutral")
        && let Some(cls) = sw.brawl_heroes.get(&e.card_id)
    {
        ints.insert("class", sw.class_index(cls));
    }
    Some(Expected {
        card_id: e.card_id.clone(),
        dbf_id: e.dbf_id as u32,
        ints,
        bools,
        set,
        faction,
        races,
        race_tags,
        mechanics,
        name_zh,
        name_en,
        text_zh,
        text_en,
    })
}

/// 把 `hs_carddb::Card` 转成同一形状，便于整体比较。
pub(crate) fn actual(c: &hs_carddb::Card) -> Expected {
    let ints: BTreeMap<&'static str, i64> = [
        ("cost", i64::from(c.cost())),
        ("attack", i64::from(c.attack())),
        ("health", i64::from(c.health())),
        ("overload", i64::from(c.overload())),
        ("cost_blood", i64::from(c.cost_blood())),
        ("cost_frost", i64::from(c.cost_frost())),
        ("cost_unholy", i64::from(c.cost_unholy())),
        ("multiple_classes", i64::from(c.multiple_classes())),
        ("tourist", i64::from(c.tourist())),
        ("hero_power_dbf_id", i64::from(c.hero_power_dbf_id())),
        ("card_type", i64::from(c.card_type().to_u32())),
        ("race", i64::from(c.race().to_u32())),
        (
            "multi_class_group",
            i64::from(c.multi_class_group().to_u32()),
        ),
        ("spell_school", i64::from(c.spell_school().to_u32())),
        ("rarity", i64::from(c.rarity().to_u32())),
        ("class", i64::from(c.class().to_u32())),
    ]
    .into_iter()
    .collect();
    let bools: BTreeMap<&'static str, bool> = [
        ("collectible", c.collectible()),
        ("is_standard", c.is_standard()),
        ("hide_stats", c.hide_stats()),
        ("zilliax_functional", c.zilliax_functional_module()),
        ("zilliax_cosmetic", c.zilliax_cosmetic_module()),
        ("is_old_god", c.is_old_god()),
        ("hide_cost", c.hide_cost()),
    ]
    .into_iter()
    .collect();
    Expected {
        card_id: c.card_id().as_str().to_owned(),
        dbf_id: c.dbf_id().0,
        ints,
        bools,
        set: c
            .set()
            .map(|s| s.db_id().expect("卡牌系列都有 CARD_SET 值")),
        faction: c.faction().map(|t| t.to_u32()),
        races: c.races().map(|r| r.to_u32()).collect(),
        race_tags: c.race_tags().map(|t| t.to_u32()).collect(),
        mechanics: c.mechanics().map(|t| t.to_u32()).collect(),
        name_zh: c.name_zh().to_owned(),
        name_en: c.name_en().to_owned(),
        text_zh: c.text_zh().to_owned(),
        text_en: c.text_en().to_owned(),
    }
}
