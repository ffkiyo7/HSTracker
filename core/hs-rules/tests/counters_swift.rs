//! T3-03 计数器注册表与旧版 Swift 源码、盘点清单的核对（C1、C4、C7 的订阅表一半）。
//!
//! 只认得旧文件实际用到的几种写法，认不出来就失败，不跳过。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use hs_carddb::{CardIdx, GameTag, cards};
use hs_model::Side;
use hs_rules::counters::{COUNTER_COUNT, CounterId, Counters, Subscription};

const DIR: &str = "HSTracker/Hearthstone/CounterSystem/Counters/";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("core/hs-rules 的上两级是仓库根")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("读 {rel}：{e}"))
}

// ---- C1：注册表 = 盘点清单 ----

/// 盘点清单里的计数器（文件名去 `.swift` 即类名）。
fn inventory_counters() -> Vec<String> {
    read("rules/inventory.toml")
        .lines()
        .filter_map(|l| {
            l.strip_prefix("file = \"")?
                .strip_prefix(DIR)?
                .strip_suffix(".swift\"")
                .map(str::to_owned)
        })
        .collect()
}

fn registry_ids() -> Vec<String> {
    CounterId::ALL.map(|c| c.spec().id.to_owned()).to_vec()
}

fn check_registry(registry: &[String], inventory: &[String]) -> Result<usize, Vec<String>> {
    let mut errs = Vec::new();
    let mut unique = BTreeSet::new();
    for id in registry {
        if !unique.insert(id) {
            errs.push(format!("注册表重复：{id}"));
        }
    }
    let listed: BTreeSet<&String> = inventory.iter().collect();
    if listed.len() != inventory.len() {
        errs.push("盘点清单有重复".to_owned());
    }
    errs.extend(
        listed
            .difference(&unique)
            .map(|id| format!("注册表缺：{id}")),
    );
    errs.extend(
        unique
            .difference(&listed)
            .map(|id| format!("注册表多：{id}")),
    );
    if errs.is_empty() {
        Ok(unique.len())
    } else {
        Err(errs)
    }
}

#[test]
fn registry_matches_the_inventory() {
    let n = check_registry(&registry_ids(), &inventory_counters()).expect("注册表与盘点一致");
    eprintln!("计数器：注册表 {n} 种 = 盘点清单 {n} 种");
    assert_eq!(n, 66);
    assert_eq!(COUNTER_COUNT, 66);

    for (i, c) in CounterId::ALL.into_iter().enumerate() {
        assert_eq!(c as usize, i, "枚举序与 ALL 一致");
        assert_eq!(c.spec().counter, c, "SPECS 与枚举对得上");
        assert_eq!(CounterId::from_id(c.spec().id), Some(c));
    }
    let ids = registry_ids();
    assert!(
        ids.is_sorted(),
        "Oracle 按 counterId 升序，from_id 靠它二分"
    );
    assert_eq!(CounterId::from_id("NopeCounter"), None);
}

#[test]
fn registry_check_catches_missing_extra_and_duplicate() {
    let (real, inventory) = (registry_ids(), inventory_counters());
    let err = |ids: &[String], needle: &str| {
        let errs = check_registry(ids, &inventory).expect_err("应当失败");
        assert!(errs.iter().any(|e| e.contains(needle)), "{errs:?}");
    };
    err(&real[1..], "注册表缺：AbyssalCurseCounter");
    let mut extra = real.clone();
    extra.push("BogusCounter".to_owned());
    err(&extra, "注册表多：BogusCounter");
    let mut dup = real;
    dup.push("CthunCounter".to_owned());
    err(&dup, "注册表重复：CthunCounter");
}

// ---- C4：关联卡与图标卡 ----

/// `<ext>.<struct>.<name>` → CardId。
fn swift_card_ids() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let dir = repo_root().join("HSTracker/Logging/CardIds");
    for entry in std::fs::read_dir(&dir).expect("读 CardIds 目录") {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "swift") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let (mut ext, mut st) = ("", "");
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("extension CardIds.") {
                ext = rest.split(' ').next().unwrap();
            } else if let Some(rest) = line.strip_prefix("    struct ") {
                st = rest.split(' ').next().unwrap();
            } else if let Some((name, value)) = line
                .trim_start()
                .strip_prefix("static let ")
                .and_then(|r| r.split_once('='))
                && let Some(v) = value
                    .trim()
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
            {
                let name = name.split(':').next().unwrap().trim();
                out.insert(format!("{ext}.{st}.{name}"), v.to_owned());
            }
        }
    }
    out
}

/// 去掉整行注释与行尾注释（这些文件的字符串里没有 `//`）。
fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|l| l.split("//").next().unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `decl` 后面那对花括号里的内容。
fn body<'a>(text: &'a str, decl: &str) -> Result<&'a str, String> {
    let at = text.find(decl).ok_or_else(|| format!("没有 `{decl}`"))?;
    let rest = &text[at + decl.len()..];
    let rest = rest
        .trim_start()
        .strip_prefix('{')
        .ok_or_else(|| format!("`{decl}` 后面不是花括号"))?;
    let mut depth = 1;
    for (i, c) in rest.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Ok(rest[..i].trim());
        }
    }
    Err(format!("`{decl}` 的花括号没配对"))
}

type Ids = BTreeMap<String, String>;

/// 单个 `CardIds.x.y.z` 表达式。
fn card(expr: &str, ids: &Ids) -> Result<CardIdx, String> {
    let path = expr
        .trim()
        .strip_prefix("CardIds.")
        .ok_or_else(|| format!("不是 CardIds 表达式：{expr:?}"))?;
    let id = ids
        .get(path)
        .ok_or_else(|| format!("CardIds 里没有 {path}"))?;
    hs_carddb::db()
        .by_card_id(id)
        .ok_or_else(|| format!("卡库里没有 {id}"))
}

fn expression(body: &str) -> &str {
    body.strip_prefix("return").map_or(body, str::trim)
}

fn related_cards(text: &str, ids: &Ids) -> Result<Vec<CardIdx>, String> {
    let body = expression(body(text, "override var relatedCards: [String]")?);
    let list = body
        .strip_prefix('[')
        .and_then(|b| b.strip_suffix(']'))
        .ok_or_else(|| format!("relatedCards 不是数组字面量：{body:?}"))?;
    let mut items: Vec<&str> = list.split(',').map(str::trim).collect();
    if items.last().is_some_and(|i| i.is_empty()) {
        items.pop(); // 空数组，或末尾的逗号
    }
    items.into_iter().map(|i| card(i, ids)).collect()
}

/// 图标卡；`isHamuul ? A : B` 取没触发时的 B，并把 A 一起给出。
fn display_card(text: &str, ids: &Ids) -> Result<(CardIdx, Option<CardIdx>), String> {
    let decl = "override var cardIdToShowInUI: String";
    let text = text.replacen(&format!("{decl}?"), decl, 1);
    let body = expression(body(&text, decl)?);
    if let Some(rest) = body.strip_prefix("isHamuul ?") {
        let (a, b) = rest.split_once(" : ").ok_or("三元表达式不完整")?;
        return Ok((card(b, ids)?, Some(card(a, ids)?)));
    }
    Ok((card(body, ids)?, None))
}

#[test]
fn card_lists_match_the_swift_sources() {
    let ids = swift_card_ids();
    let (mut files, mut slots, mut errs) = (0, 0, Vec::new());
    for c in CounterId::ALL {
        let spec = c.spec();
        let text = strip_comments(&read(&format!("{DIR}{}.swift", spec.id)));
        match related_cards(&text, &ids) {
            Ok(list) if list == spec.related => slots += list.len(),
            Ok(_) => errs.push(format!("{}：关联卡不一致", spec.id)),
            Err(e) => errs.push(format!("{}：{e}", spec.id)),
        }
        match display_card(&text, &ids) {
            Ok((card, alt)) if card == spec.display_card => {
                assert_eq!(alt.is_some(), c == CounterId::Imbue, "只有灌注换图标");
                if let Some(alt) = alt {
                    assert_eq!(alt, cards::EDR_847p);
                }
            }
            Ok(_) => errs.push(format!("{}：图标卡不一致", spec.id)),
            Err(e) => errs.push(format!("{}：{e}", spec.id)),
        }
        files += 1;
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
    eprintln!("计数器：核对 {files} 个 Swift 文件，关联卡 {slots} 张、图标卡 {files} 张全部一致");
    assert_eq!(files, 66);
}

#[test]
fn unparsable_swift_is_an_error_not_a_skip() {
    let ids = Ids::from([("C.D.A".to_owned(), "CS2_182".to_owned())]);
    let related = |b: &str| {
        related_cards(
            &format!("override var relatedCards: [String] {{{b}}}"),
            &ids,
        )
    };
    assert_eq!(related("return [CardIds.C.D.A,]"), Ok(vec![cards::CS2_182]));
    assert_eq!(related("[]"), Ok(vec![]));
    for bad in [
        "return base + [CardIds.C.D.A]",
        "return [CardIds.C.D.B]",
        "return [\"CS2_182\"]",
        "let x = 1; return [CardIds.C.D.A]",
    ] {
        assert!(related(bad).is_err(), "{bad}");
    }
    assert!(related_cards("class X {}", &ids).is_err());
}

// ---- C7：订阅表不少于旧代码会响应的标签 ----

/// `GameTag.swift` 的 case 名 → 数值（与生成代码同源）。
fn tag_by_name(name: &str) -> u32 {
    (0..10_000)
        .find(|&v| GameTag::from_u32(v).swift_name() == Some(name))
        .unwrap_or_else(|| panic!("没有标签 {name}"))
}

fn ident(s: &str) -> &str {
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    &s[..end]
}

/// 处理代码里拿来比较的标签：`tag == .x` / `tag != GameTag.x` / `tag.rawValue == N` /
/// `switch tag { case .x }`，以及撤销逻辑隐含的 `cant_play`。
fn handled_tags(text: &str) -> BTreeSet<u32> {
    let at = text
        .find("override func handleTagChange")
        .expect("有 handleTagChange");
    let code = &text[at..];
    let flat = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = BTreeSet::new();
    // 已经先 `return` 掉非 ZONE 的（无尽虚空），后面的撤销判断永远碰不到 cant_play
    let zone_only = flat.find("if tag != GameTag.zone { return }");
    if let Some(at) = flat.find("discountIfCantPlay(")
        && zone_only.is_none_or(|z| at < z)
    {
        out.insert(GameTag::CantPlay.to_u32());
    }
    for op in ["tag == ", "tag != "] {
        for (i, _) in code.match_indices(op) {
            let rest = &code[i + op.len()..];
            let rest = rest.strip_prefix("GameTag").unwrap_or(rest);
            let name = rest.strip_prefix('.').expect("比较的右边是标签字面量");
            out.insert(tag_by_name(ident(name)));
        }
    }
    for (i, _) in code.match_indices("tag.rawValue == ") {
        let n = ident(&code[i + "tag.rawValue == ".len()..]);
        out.insert(n.parse().expect("标签数值"));
    }
    let mut in_switch = false;
    for line in code.lines().map(str::trim) {
        if let Some(subject) = line.split("switch ").nth(1) {
            in_switch = subject.starts_with("tag ");
        } else if in_switch && let Some(name) = line.strip_prefix("case .") {
            out.insert(tag_by_name(ident(name)));
        }
    }
    out
}

/// 旧代码不看 `cant_play`、我们有意多订阅的：被反制的牌要撤销。旧版无尽虚空的撤销走不到，另三个没写。
const ALSO_UNDO_COUNTERED: [CounterId; 4] = [
    CounterId::ChaoticTendril,
    CounterId::PogoHopper,
    CounterId::TheCeaselessExpanse,
    CounterId::TimethiefRafaam,
];

#[test]
fn subscriptions_cover_every_tag_the_swift_handlers_look_at() {
    let mut errs = Vec::new();
    let mut total = 0;
    for c in CounterId::ALL {
        let spec = c.spec();
        let text = strip_comments(&read(&format!("{DIR}{}.swift", spec.id)));
        if c == CounterId::DiscoversThisGame {
            assert!(!text.contains("handleTagChange"), "只看抉择");
            assert!(text.contains("override func handleChoicePicked"));
            assert!(matches!(spec.subscription, Subscription::Tags([])));
            continue;
        }
        let mut old = handled_tags(&text);
        if ALSO_UNDO_COUNTERED.contains(&c) {
            assert!(
                old.insert(GameTag::CantPlay.to_u32()),
                "{}：旧代码本来就看 cant_play，豁免多余",
                spec.id
            );
        }
        match spec.subscription {
            Subscription::AnyTagOf(card) => {
                // 旧代码不判标签、只判卡：订阅也只能按卡，不能列标签。
                assert_eq!(c, CounterId::Kiljaeden);
                assert!(old.is_empty(), "{}：旧代码其实判了标签 {old:?}", spec.id);
                assert_eq!(card, cards::GDB_145e);
            }
            Subscription::Tags(tags) => {
                let ours: BTreeSet<u32> = tags.iter().map(|t| t.to_u32()).collect();
                if old.is_empty() {
                    errs.push(format!("{}：没解析出旧代码看的标签", spec.id));
                }
                let missing: Vec<_> = old.difference(&ours).collect();
                if !missing.is_empty() {
                    errs.push(format!("{}：订阅漏了 {missing:?}", spec.id));
                }
                let extra: Vec<_> = ours.difference(&old).collect();
                if !extra.is_empty() {
                    errs.push(format!("{}：订阅多了 {extra:?}", spec.id));
                }
                total += ours.len();
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
    eprintln!(
        "计数器：订阅 {total} 条（计数器 × 标签），除豁免的 {} 条 cant_play 外与旧代码逐个一致",
        ALSO_UNDO_COUNTERED.len()
    );
}

/// 图标卡平时就是注册表里那张；灌注的动态那张在 `counters.rs` 里测。
#[test]
fn display_card_defaults_to_the_registry() {
    let counters = Counters::default();
    for c in CounterId::ALL {
        for side in [Side::Player, Side::Opponent] {
            assert_eq!(counters.display_card(c, side), c.spec().display_card);
        }
    }
}
