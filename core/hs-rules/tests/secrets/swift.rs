//! T3-04 奥秘表、来源卡谓词与调用点同旧版 Swift 源码的核对（S1、S4、S9）。
//!
//! 只认得旧文件实际用到的几种写法，认不出来就失败，不跳过。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use hs_carddb::{CardClass, CardIdx, SpellSchool};
use hs_model::TagClass;
use hs_rules::secrets::pools::{GENERATORS, Pool, TUTORS};
use hs_rules::secrets::table::{FAST_COMBAT, MINION_PLAYED, TWIST_SETS};
use hs_rules::secrets::{DEATHRATTLE_SUMMONS, SecretId, SecretSet};

const CARD_IDS: &str = "HSTracker/Logging/CardIds/";
const RELATED: &str = "HSTracker/Hearthstone/RelatedCardsSystem";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("core/hs-rules 的上两级是仓库根")
        .to_path_buf()
}

/// 读一个 Swift 文件，去掉行注释（这些文件的字符串里没有 `//`）。
fn read(rel: &str) -> String {
    strip_comments(&read_raw(&repo_root().join(rel)))
}

fn read_raw(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("读 {}：{e}", path.display()))
}

fn strip_comments(text: &str) -> String {
    text.lines()
        .map(|l| l.split("//").next().unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `dir` 下全部 `.swift` 里含有 `needle` 的：`(相对仓库根的路径, 去掉行注释的正文)`，按路径升序。
///
/// 旧代码有两千多个文件，分几个线程读。
fn swift_files(dir: &str, needle: &str) -> Vec<(String, String)> {
    let (root, mut paths) = (repo_root(), Vec::new());
    let mut stack = vec![root.join(dir)];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap_or_else(|e| panic!("读 {}：{e}", d.display())) {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "swift") {
                paths.push(path);
            }
        }
    }
    let load = |path: &PathBuf| {
        let text = read_raw(path);
        let rel = path.strip_prefix(&root).unwrap().to_str().unwrap();
        text.contains(needle)
            .then(|| (rel.to_owned(), strip_comments(&text)))
    };
    let mut out: Vec<_> = std::thread::scope(|s| {
        let parts: Vec<_> = paths
            .chunks(paths.len().div_ceil(8).max(1))
            .map(|part| s.spawn(move || part.iter().filter_map(load).collect::<Vec<_>>()))
            .collect();
        parts.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    out.sort();
    out
}

type Ids = BTreeMap<String, String>;

/// 好几条测试都要，只解析一次。
static IDS: LazyLock<Ids> = LazyLock::new(parse_card_ids);
static SWIFT_CLASSES: LazyLock<Classes> = LazyLock::new(parse_classes);

/// `<ext>.<struct>.<name>` → CardId。
fn parse_card_ids() -> Ids {
    let mut out = BTreeMap::new();
    for (_, text) in swift_files(CARD_IDS, "static let ") {
        let (mut ext, mut st) = (String::new(), String::new());
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("extension CardIds.") {
                ext = ident(rest).to_owned();
            } else if let Some(rest) = line.strip_prefix("    struct ") {
                st = ident(rest).to_owned();
            } else if let Some((name, value)) = line
                .trim_start()
                .strip_prefix("static let ")
                .and_then(|r| r.split_once('='))
                && let Some(v) = value
                    .trim()
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
            {
                out.insert(format!("{ext}.{st}.{}", ident(name)), v.to_owned());
            }
        }
    }
    out
}

fn ident(s: &str) -> &str {
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    &s[..end]
}

/// 单个 `CardIds.x.y.z` 表达式 → 卡 id。
fn card_id<'a>(expr: &str, ids: &'a Ids) -> Result<&'a str, String> {
    let path = expr
        .trim()
        .strip_prefix("CardIds.")
        .ok_or_else(|| format!("不是 CardIds 表达式：{expr:?}"))?;
    ids.get(path)
        .map(String::as_str)
        .ok_or_else(|| format!("CardIds 里没有 {path}"))
}

fn card(expr: &str, ids: &Ids) -> Result<CardIdx, String> {
    let id = card_id(expr, ids)?;
    hs_carddb::db()
        .by_card_id(id)
        .ok_or_else(|| format!("卡库里没有 {id}"))
}

/// `open` 已经读过，返回到配对的 `close` 为止的内容。
fn until_close(rest: &str, open: char, close: char) -> Result<&str, String> {
    let mut depth = 1;
    for (i, c) in rest.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
        }
        if depth == 0 {
            return Ok(&rest[..i]);
        }
    }
    Err(format!("{open}{close} 没配对"))
}

/// `decl` 后面那对括号里的内容。
fn enclosed<'a>(text: &'a str, decl: &str, open: char, close: char) -> Result<&'a str, String> {
    let at = text.find(decl).ok_or_else(|| format!("没有 `{decl}`"))?;
    let rest = text[at + decl.len()..]
        .trim_start()
        .strip_prefix(open)
        .ok_or_else(|| format!("`{decl}` 后面不是 {open}"))?;
    until_close(rest, open, close)
}

/// 逗号分隔的列表；允许末尾多一个逗号，不允许空项。
fn items(list: &str) -> Result<Vec<&str>, String> {
    let mut v: Vec<&str> = list.split(',').map(str::trim).collect();
    if v.last().is_some_and(|i| i.is_empty()) {
        v.pop();
    }
    if v.iter().any(|i| i.is_empty()) {
        return Err(format!("列表里有空项：{list:?}"));
    }
    Ok(v)
}

/// 紧凑写法：去掉全部空白。
fn squeeze(s: &str) -> String {
    s.split_whitespace().collect()
}

// ---- S1：奥秘表 ----

/// 一个职业的表：`All` 的次序，以及每个名字对应的整组 id（含没进 `All` 的）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClassTable {
    all: Vec<String>,
    ids: BTreeMap<String, Vec<CardIdx>>,
}

/// 解析 `extension CardIds.Secrets { struct <class> { … } }`。每条语句都要认得。
fn parse_class(text: &str, class: &str, ids: &Ids) -> Result<ClassTable, String> {
    let ext = enclosed(text, "extension CardIds.Secrets", '{', '}')?;
    let body = enclosed(ext, &format!("struct {class}"), '{', '}')?;
    let mut out = ClassTable {
        all: Vec::new(),
        ids: BTreeMap::new(),
    };
    let mut parts = body.split("static let ");
    let head = parts.next().unwrap_or_default();
    if !head.trim().is_empty() {
        return Err(format!("{class}：开头有不认识的内容 {head:?}"));
    }
    for stmt in parts {
        let (name, value) = stmt
            .split_once('=')
            .ok_or_else(|| format!("{class}：没有等号 {stmt:?}"))?;
        let (name, value) = (name.trim(), value.trim());
        if ident(name) != name {
            return Err(format!("{class}：名字不认识 {name:?}"));
        }
        if name == "All" {
            let list = value
                .strip_prefix('[')
                .and_then(|v| v.strip_suffix(']'))
                .ok_or_else(|| format!("{class}.All 不是数组字面量"))?;
            out.all = items(list)?.into_iter().map(str::to_owned).collect();
            continue;
        }
        let list = value
            .strip_prefix("MultiIdCard(")
            .and_then(|v| v.strip_suffix(')'))
            .ok_or_else(|| format!("{class}.{name} 不是 MultiIdCard(…)：{value:?}"))?;
        let cards = items(list)?
            .into_iter()
            .map(|e| card(e, ids))
            .collect::<Result<Vec<_>, _>>()?;
        if cards.is_empty() || out.ids.insert(name.to_owned(), cards).is_some() {
            return Err(format!("{class}.{name} 为空或重复定义"));
        }
    }
    if out.all.is_empty() {
        return Err(format!("{class} 没有 All"));
    }
    if let Some(n) = out.all.iter().find(|n| !out.ids.contains_key(*n)) {
        return Err(format!("{class}.All 里的 {n} 没有定义"));
    }
    Ok(out)
}

/// `static let <name>: [MultiIdCard] = [Class.Name, …]`
fn parse_list(text: &str, name: &str) -> Result<Vec<String>, String> {
    let list = enclosed(
        text,
        &format!("static let {name}: [MultiIdCard] ="),
        '[',
        ']',
    )?;
    items(list)?
        .into_iter()
        .map(|i| match i.split_once('.') {
            Some((c, n)) if ident(c) == c && ident(n) == n => Ok(format!("{c}.{n}")),
            _ => Err(format!("{name} 里的写法不认识：{i:?}")),
        })
        .collect()
}

const CLASSES: [(&str, TagClass, usize); 4] = [
    ("Hunter", TagClass::Hunter, 22),
    ("Mage", TagClass::Mage, 23),
    ("Paladin", TagClass::Paladin, 16),
    ("Rogue", TagClass::Rogue, 13),
];

/// 新表里一个职业的 `(名字, 整组 id)`，按次序。
fn rust_class(class: TagClass) -> Vec<(String, Vec<CardIdx>)> {
    SecretSet::of_class(class)
        .iter()
        .map(|s| (format!("{s:?}"), s.ids().to_vec()))
        .collect()
}

fn check_class(swift: &ClassTable, rust: &[(String, Vec<CardIdx>)]) -> Result<usize, Vec<String>> {
    let mut errs = Vec::new();
    let names: Vec<&String> = rust.iter().map(|(n, _)| n).collect();
    let (a, b): (BTreeSet<&String>, BTreeSet<&String>) =
        (swift.all.iter().collect(), names.iter().copied().collect());
    errs.extend(a.difference(&b).map(|n| format!("少了 {n}")));
    errs.extend(b.difference(&a).map(|n| format!("多了 {n}")));
    if errs.is_empty() && names.iter().copied().ne(&swift.all) {
        errs.push("次序或重复不一致".to_owned());
    }
    for (n, ids) in rust {
        if swift.ids.get(n).is_some_and(|s| s != ids) {
            errs.push(format!("{n} 的 id 不一致"));
        }
    }
    if errs.is_empty() {
        Ok(names.len())
    } else {
        Err(errs)
    }
}

fn swift_class(class: &str, ids: &Ids) -> ClassTable {
    parse_class(&read(&format!("{CARD_IDS}{class}.swift")), class, ids).unwrap()
}

#[test]
fn secret_tables_match_the_swift_sources() {
    let ids = &*IDS;
    let mut total = 0;
    for (name, class, want) in CLASSES {
        let n = check_class(&swift_class(name, ids), &rust_class(class))
            .unwrap_or_else(|e| panic!("{name}：{e:?}"));
        assert_eq!(n, want, "{name}");
        total += n;
    }
    eprintln!("奥秘表：4 个职业共 {total} 种，成员、每组 id 与次序全部一致");
    assert_eq!(total, 74);
    assert_eq!(SecretId::all().len(), 74);

    // `all` 是四职业依次相连；`Secrets.swift` 的两个名单。
    let text = read(&format!("{CARD_IDS}Secrets.swift"));
    let body = squeeze(&text);
    assert!(body.contains("staticletall=Hunter.All+Mage.All+Paladin.All+Rogue.All"));
    let qualified = |list: &[SecretId]| -> Vec<String> {
        list.iter()
            .map(|&s| {
                let (class, ..) = CLASSES
                    .iter()
                    .find(|(_, c, _)| SecretSet::of_class(*c).contains(s))
                    .unwrap();
                format!("{class}.{s:?}")
            })
            .collect()
    };
    assert_eq!(parse_list(&text, "fastCombat"), Ok(qualified(FAST_COMBAT)));
    assert_eq!(
        parse_list(&text, "minionPlayed"),
        Ok(qualified(MINION_PLAYED))
    );

    // 有定义、没进 `All` 的只有失时往生：照抄，不当候选。
    let mut orphans = Vec::new();
    for (name, ..) in CLASSES {
        let t = swift_class(name, ids);
        for (n, c) in t.ids.iter().filter(|(n, _)| !t.all.contains(n)) {
            orphans.push((format!("{name}.{n}"), c.clone()));
        }
    }
    let untimely = SecretId::UntimelyDeath.ids().to_vec();
    assert_eq!(orphans, [("Hunter.UntimelyDeath".to_owned(), untimely)]);
    assert_eq!(
        SecretId::from_card(SecretId::UntimelyDeath.ids()[0]),
        None,
        "没进 All 的查不到"
    );
}

#[test]
fn missing_extra_reordered_or_changed_secrets_are_caught() {
    let swift = swift_class("Mage", &IDS);
    let rust = rust_class(TagClass::Mage);
    let err = |rust: &[(String, Vec<CardIdx>)], needle: &str| {
        let errs = check_class(&swift, rust).expect_err("应当失败");
        assert!(errs.iter().any(|e| e.contains(needle)), "{errs:?}");
    };
    err(&rust[1..], "少了 Counterspell");
    let mut extra = rust.clone();
    extra.push(("Bogus".to_owned(), vec![]));
    err(&extra, "多了 Bogus");
    let mut dup = rust.clone();
    dup.push(rust[0].clone());
    err(&dup, "次序或重复不一致");
    let mut swapped = rust.clone();
    swapped.swap(3, 4);
    err(&swapped, "次序或重复不一致");
    let mut ids = rust;
    ids[0].1.reverse();
    err(&ids, "Counterspell 的 id 不一致");
}

#[test]
fn unparsable_secret_tables_are_errors_not_skips() {
    let ids = Ids::from([("C.M.A".to_owned(), "EX1_287".to_owned())]);
    let parse = |body: &str| {
        parse_class(
            &format!("extension CardIds.Secrets {{ struct Mage {{ {body} }} }}"),
            "Mage",
            &ids,
        )
    };
    let good = "static let All = [A]\n static let A = MultiIdCard(CardIds.C.M.A)";
    assert_eq!(parse(good).unwrap().all, ["A"]);
    for bad in [
        "static let All = [A]",
        "static let A = MultiIdCard(CardIds.C.M.A)",
        "static let All = Base.All + [A]\n static let A = MultiIdCard(CardIds.C.M.A)",
        "static let All = [A]\n static let A = MultiIdCard(\"EX1_287\")",
        "static let All = [A]\n static let A = MultiIdCard(CardIds.C.M.B)",
        "static let All = [A]\n static let A = other(CardIds.C.M.A)",
        "static let All = [A]\n static let A = MultiIdCard()",
        "static var x = 1\n static let All = [A]\n static let A = MultiIdCard(CardIds.C.M.A)",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    assert!(parse_class("struct Mage {}", "Mage", &ids).is_err());
    assert!(parse_list("static let x: [MultiIdCard] = [a.b(), c.d]", "x").is_err());
}

#[test]
fn helper_tables_match_the_swift_sources() {
    let ids = &*IDS;
    let text = read(&format!("{CARD_IDS}CardIds.swift"));
    let list = enclosed(
        &text,
        "static let DeathrattleSummonCardIds: [String: Int] =",
        '[',
        ']',
    )
    .unwrap();
    let swift: Vec<(CardIdx, i64)> = items(list)
        .unwrap()
        .into_iter()
        .map(|i| {
            let (c, n) = i.split_once(':').unwrap();
            (card(c, ids).unwrap(), n.trim().parse().unwrap())
        })
        .collect();
    assert_eq!(swift, DEATHRATTLE_SUMMONS);
    assert_eq!(swift.len(), 27);

    let text = read("HSTracker/Logging/Enums/CardSet.swift");
    let sets = enclosed(&text, "static let twistSets: Set<CardSet> =", '[', ']').unwrap();
    let swift: Vec<String> = items(sets)
        .unwrap()
        .into_iter()
        .map(|s| s.strip_prefix('.').unwrap().to_owned())
        .collect();
    let rust: Vec<&str> = TWIST_SETS.iter().map(|s| s.swift_name().unwrap()).collect();
    assert_eq!(swift, rust);
}

// ---- S4：调用点 ----

/// 旧代码里每一处 `secretsManager`（声明与界面回调在内）→ 新版去处。
///
/// 次序即源文件里的次序；去处写 `hs-engine/src/secrets.rs` 里的函数名，`reset` 指
/// `Secrets::reset`，以 `-` 开头的不迁，后面是理由。
const CALL_SITES: &[(&str, &[(&str, &str)])] = &[
    (
        "HSTracker/Logging/Game.swift",
        &[
            ("var secretsManager", "-声明，状态在 RulesState.secrets"),
            ("= SecretsManager(", "-构造，引擎随 GameState 建"),
            ("onChanged", "-推给奥秘面板的界面回调，阶段 4"),
            ("reset", "reset"), // Game.reset()
            ("reset", "reset"), // gameEnd()
            ("handleTurnsInPlayChange", "turns_in_play_change"),
            ("handlePlayerTurnStart", "turn_start"),
            ("handleOpponentTurnStart", "turn_start"),
            ("handleEntityLostArmor", "armor_change"),
            ("handleCardPlayed", "card_played"), // playerPlay
            ("handleCardPlayed", "card_played"), // playerSecretPlayed
            ("handleCardDrawn", "card_drawn"),
            ("newSecret", "stolen"), // playerStolen
            ("handleHeroPower", "hero_power"),
            ("newSecret", "opponent_secret_played"),
            ("secrets", "died"), // 变形奥秘，离线分支
            ("removeSecret", "run_check"),
            ("secrets", "-变形奥秘的实机分支（等 1 秒）；同一件事走 died"),
            (
                "removeSecret",
                "-变形奥秘的实机分支（等 1 秒）；同一件事走 run_check",
            ),
            ("removeSecret", "remove"),     // handleOpponentSecretRemove
            ("removeSecret", "triggered"),  // opponentSecretTrigger
            ("removeSecret", "stolen"),     // opponentStolen
            ("handleAttack", "combat_tag"), // defending
            ("handleAttack", "combat_tag"), // attacking
            ("handleMinionPlayed", "minion_played"),
            ("handlePlayerMinionDeath", "died"),
            ("handleOpponentMinionDeath", "died"),
            ("entityDamage", "damage_change"),
        ],
    ),
    (
        "HSTracker/Logging/Parsers/PowerGameStateParser.swift",
        &[("onNewBlock", "new_block")],
    ),
    (
        "HSTracker/Logging/Parsers/TagChangeActions.swift",
        &[
            ("handlePlayerManaRemaining", "resources_used"),
            ("handlePlayerTurnEnded", "main_cleanup"),
            ("removeSecret", "remove"), // zoneChangeFromSecret
            ("onEntityRevealedAsMinion", "revealed_as_minion"),
        ],
    ),
    (
        "HSTracker/Logging/Player.swift",
        &[("secretTriggered", "triggered")],
    ),
];

/// 一个文件里的全部 `secretsManager`：`(行号, 调的是什么)`。
fn call_sites(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        for (at, word) in line.match_indices("secretsManager") {
            let rest = &line[at + word.len()..];
            let call = if line[..at].ends_with("var ") {
                "var secretsManager".to_owned()
            } else if let Some(r) = rest.strip_prefix("?.").or_else(|| rest.strip_prefix("!.")) {
                ident(r).to_owned()
            } else if rest.starts_with(" = SecretsManager(") {
                "= SecretsManager(".to_owned()
            } else {
                // 传给别人、直接 `.` 调用等没见过的写法
                format!("不认识的用法：{}", line.trim())
            };
            out.push((n + 1, call));
        }
    }
    out
}

#[test]
fn every_secrets_manager_call_has_a_destination() {
    let engine = read_rust_engine();
    let (mut total, mut moved) = (0, 0);
    let mut seen = Vec::new();
    for (file, text) in swift_files("HSTracker", "secretsManager") {
        let sites = call_sites(&text);
        if sites.is_empty() {
            continue;
        }
        let table = CALL_SITES
            .iter()
            .find(|(f, _)| *f == file)
            .unwrap_or_else(|| panic!("{file} 新出现了 secretsManager：{sites:?}"))
            .1;
        let got: Vec<&str> = sites.iter().map(|(_, c)| c.as_str()).collect();
        let want: Vec<&str> = table.iter().map(|(c, _)| *c).collect();
        assert_eq!(got, want, "{file} 的调用点变了：{sites:?}");
        for ((line, call), (_, dest)) in sites.iter().zip(table) {
            eprintln!("{file}:{line}\t{call}\t{dest}");
            total += 1;
            if dest.starts_with('-') {
                continue;
            }
            moved += 1;
            assert!(
                engine.is_wired(dest),
                "{file}:{line} 的去处 {dest} 没有接上"
            );
        }
        seen.push(file);
    }
    assert_eq!(seen, CALL_SITES.iter().map(|(f, _)| *f).collect::<Vec<_>>());
    eprintln!(
        "旧版 secretsManager 共 {total} 处，迁 {moved} 处，不迁 {}",
        total - moved
    );
    assert_eq!((total, moved), (34, 29));
}

struct Engine {
    wiring: String,
    others: String,
}

fn read_rust_engine() -> Engine {
    let src = repo_root().join("core/hs-engine/src");
    let others = [
        "lifecycle",
        "turn_hooks",
        "power",
        "card_hooks",
        "player_events",
        "tag_actions",
    ]
    .map(|f| std::fs::read_to_string(src.join(format!("{f}.rs"))).unwrap())
    .join("\n");
    Engine {
        wiring: std::fs::read_to_string(src.join("secrets.rs")).unwrap(),
        others: strip_comments(&others),
    }
}

impl Engine {
    /// 去处存在，而且引擎别处真的调了它。
    fn is_wired(&self, dest: &str) -> bool {
        match dest {
            "reset" | "new_block" => self.others.contains(&format!("rules.secrets.{dest}()")),
            _ => {
                self.wiring.contains(&format!("pub(crate) fn {dest}("))
                    && self.others.contains(&format!("secrets::{dest}("))
            }
        }
    }
}

#[test]
fn an_added_call_site_is_noticed() {
    let code = "a()\n    secretsManager?.reset()\n  if let x = game.secretsManager?.secrets {}\n";
    assert_eq!(
        call_sites(code),
        [(2, "reset".to_owned()), (3, "secrets".to_owned())]
    );
    for odd in ["foo(secretsManager)", "secretsManager.reset()"] {
        assert!(call_sites(odd)[0].1.starts_with("不认识"), "{odd}");
    }
    assert!(call_sites("SecretsManager()").is_empty());
    let engine = read_rust_engine();
    assert!(!engine.is_wired("nope") && !engine.is_wired("with_entity"));
}

// ---- S9：生成器与导师 ----

struct Class {
    parents: Vec<String>,
    body: String,
}

/// 关联卡系统里的全部类。
fn parse_classes() -> Classes {
    let mut out = BTreeMap::new();
    for (_, text) in swift_files(RELATED, "class ") {
        for (at, kw) in text.match_indices("class ") {
            // 只要声明：行首，前面至多有访问修饰
            let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
            if !matches!(text[line_start..at].trim(), "" | "public" | "final") {
                continue;
            }
            let rest = &text[at + kw.len()..];
            let name = ident(rest);
            let (head, body) = rest.split_once('{').expect("类体");
            let parents = head[name.len()..]
                .trim()
                .strip_prefix(':')
                .map(|p| p.split(',').map(|s| s.trim().to_owned()).collect())
                .unwrap_or_default();
            let class = Class {
                parents,
                body: until_close(body, '{', '}').unwrap().to_owned(),
            };
            assert!(
                out.insert(name.to_owned(), class).is_none(),
                "{name} 重复定义"
            );
        }
    }
    out
}

type Classes = BTreeMap<String, Class>;

/// 遵循（含继承来的）某协议的类，升序。
fn conforming(classes: &Classes, proto: &str) -> Vec<String> {
    fn conforms(classes: &Classes, name: &str, proto: &str) -> bool {
        name == proto
            || classes
                .get(name)
                .is_some_and(|c| c.parents.iter().any(|p| conforms(classes, p, proto)))
    }
    classes
        .keys()
        .filter(|n| conforms(classes, n, proto))
        .cloned()
        .collect()
}

/// 自己或最近的祖先里 `decl` 的函数体 / 取值，去掉空白与 `return`。
fn inherited(classes: &Classes, name: &str, decl: &str) -> Option<String> {
    let class = classes.get(name)?;
    if let Ok(body) = enclosed(&class.body, decl, '{', '}') {
        let body = squeeze(body);
        return Some(body.strip_prefix("return").unwrap_or(&body).to_owned());
    }
    // `let x: T = …`
    if let Some(at) = class.body.find(decl)
        && let Some(v) = class.body[at + decl.len()..].trim_start().strip_prefix('=')
    {
        return Some(squeeze(v.lines().next().unwrap()));
    }
    class
        .parents
        .iter()
        .find_map(|p| inherited(classes, p, decl))
}

fn swift_card_of(classes: &Classes, name: &str, ids: &Ids) -> Result<Option<CardIdx>, String> {
    let body = inherited(classes, name, "func getCardId() -> String")
        .ok_or_else(|| format!("{name} 没有 getCardId"))?;
    if body == "fatalError(\"MustoverridegetCardId()\")" {
        return Ok(None); // 抽象基类
    }
    card(&body, ids).map(Some)
}

/// 生成器谓词的规范写法：`(单张的条件, any / all)`。
fn swift_predicate(classes: &Classes, name: &str) -> Result<(String, &'static str), String> {
    let decl = |ty| {
        format!(
            "func isInGeneratorPool(_ card: {ty}, _ gameMode: GameType, _ format: FormatType) -> Bool"
        )
    };
    let get =
        |ty| inherited(classes, name, &decl(ty)).ok_or_else(|| format!("{name} 没有 {ty} 的谓词"));
    let single = get("Card")?.replace("==SpellSchool.", "==.");
    let quantifier = match get("MultiIdCard")?.as_str() {
        // 前一种查卡库，后几种拿的是空卡；新版一律查卡库（见 pools.rs 文件头）
        "card.cards.any{isInGeneratorPool($0,gameMode,format)}"
        | "card.ids.any{cinisInGeneratorPool(Card(id:c),gameMode,format)}"
        | "card.ids.contains{cinisInGeneratorPool(Card(id:c),gameMode,format)}" => "any",
        "card.ids.all{cinisInGeneratorPool(Card(id:c),gameMode,format)}"
        | "card.ids.allSatisfy{isInGeneratorPool(Card(id:$0),gameMode,format)}" => "all",
        other => return Err(format!("{name} 的整组谓词不认识：{other}")),
    };
    Ok((single, quantifier))
}

/// 新版谓词写成同样的规范形式。
fn rust_predicate(pool: Pool) -> (String, &'static str) {
    let one_of = |terms: Vec<String>| match &terms[..] {
        [one] => one.clone(),
        many => format!("({})", many.join("||")),
    };
    let class = |c: CardClass| format!("card.isClass(cardClass:.{})", c.swift_name().unwrap());
    let school = |s: SpellSchool| format!("card.spellSchool==.{}", s.swift_name().unwrap());
    let (spell, secret) = ("card.type==.spell", "card.mechanics.contains(\"SECRET\")");
    let legal = "card.isCardLegal(gameType:gameMode,format:format)";
    let past = "(CardSet.wildSets.contains(card.set??.invalid)||CardSet.classicSets.contains(card.set??.invalid))";
    let join = |terms: Vec<String>| terms.join("&&");
    match pool {
        Pool::Spell { schools, classes } => {
            let mut terms = vec![
                spell.to_owned(),
                one_of(schools.iter().map(|&s| school(s)).collect()),
            ];
            if !classes.is_empty() {
                terms.push(one_of(classes.iter().map(|&c| class(c)).collect()));
            }
            terms.push(legal.to_owned());
            (join(terms), "any")
        }
        Pool::SecretOf(c) => (join(vec![secret.into(), class(c), legal.into()]), "any"),
        Pool::PastSpell {
            school: s,
            class: c,
        } => {
            let mut terms = vec![spell.to_owned()];
            terms.extend(c.map(class));
            terms.extend(s.map(school));
            terms.push(past.to_owned());
            (join(terms), "all")
        }
        Pool::PastSecret => (join(vec![secret.into(), past.into()]), "all"),
    }
}

#[test]
fn generators_match_the_swift_sources() {
    let (classes, ids) = (&*SWIFT_CLASSES, &*IDS);
    let names = conforming(classes, "ICardGenerator");
    let rust: Vec<&str> = GENERATORS.iter().map(|g| g.class).collect();
    assert_eq!(names, rust);
    assert_eq!(names.len(), 37);
    let direct = names
        .iter()
        .filter(|n| classes[*n].parents.iter().any(|p| p == "ICardGenerator"));
    assert_eq!(direct.count(), 20);

    let mut errs = Vec::new();
    for g in GENERATORS {
        match swift_card_of(classes, g.class, ids) {
            Ok(c) if c == g.card => {}
            other => errs.push(format!("{}：卡 {other:?}", g.class)),
        }
        match swift_predicate(classes, g.class) {
            Ok(p) if p == rust_predicate(g.pool) => {}
            other => errs.push(format!(
                "{}：谓词 {other:?} ≠ {:?}",
                g.class,
                rust_predicate(g.pool)
            )),
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
    let cards: BTreeSet<CardIdx> = GENERATORS.iter().filter_map(|g| g.card).collect();
    assert_eq!(cards.len(), 34, "三个抽象基类没有卡，其余不重复");
}

#[test]
fn tutors_match_the_swift_sources() {
    let (classes, ids) = (&*SWIFT_CLASSES, &*IDS);
    let names = conforming(classes, "ISpellSchoolTutor");
    let rust: Vec<&str> = TUTORS.iter().map(|t| t.class).collect();
    assert_eq!(names, rust);
    assert_eq!(names.len(), 20);
    let direct = names
        .iter()
        .filter(|n| classes[*n].parents.iter().any(|p| p == "ISpellSchoolTutor"));
    assert_eq!(direct.count(), 16);
    for t in TUTORS {
        assert_eq!(
            swift_card_of(classes, t.class, ids),
            Ok(Some(t.card)),
            "{}",
            t.class
        );
        let want: Vec<String> = t
            .schools
            .iter()
            .map(|s| format!("SpellSchool.{}.rawValue", s.swift_name().unwrap()))
            .collect();
        assert_eq!(
            inherited(classes, t.class, "var tutoredSpellSchools: [Int]").or_else(|| inherited(
                classes,
                t.class,
                "let tutoredSpellSchools: [Int]"
            )),
            Some(format!("[{}]", want.join(","))),
            "{}",
            t.class
        );
    }
    let cards: BTreeSet<CardIdx> = TUTORS.iter().map(|t| t.card).collect();
    assert_eq!(cards.len(), 20);
}

#[test]
fn unknown_predicates_are_errors_not_skips() {
    let class = |single: &str, group: &str| {
        let body = format!(
            "func isInGeneratorPool(_ card: Card, _ gameMode: GameType, _ format: FormatType) -> Bool {{ return {single} }}
             func isInGeneratorPool(_ card: MultiIdCard, _ gameMode: GameType, _ format: FormatType) -> Bool {{ {group} }}"
        );
        Classes::from([(
            "X".to_owned(),
            Class {
                parents: vec![],
                body,
            },
        )])
    };
    let fire = "card.type == .spell && card.spellSchool == SpellSchool.fire && card.isCardLegal(gameType: gameMode, format: format)";
    let any = "return card.cards.any { isInGeneratorPool($0, gameMode, format) }";
    let pool = Pool::Spell {
        schools: &[SpellSchool::Fire],
        classes: &[],
    };
    assert_eq!(
        swift_predicate(&class(fire, any), "X"),
        Ok(rust_predicate(pool))
    );
    assert_ne!(
        swift_predicate(&class("card.type == .spell", any), "X"),
        Ok(rust_predicate(pool))
    );
    assert!(swift_predicate(&class(fire, "return true"), "X").is_err());
    assert!(swift_predicate(&Classes::new(), "X").is_err());
}

/// 每个生成器对 74 种奥秘逐一求值。`None` 同旧版离线：要看合法性的一张都造不出；这里给的是全部卡都合法时的结果。
#[test]
fn generator_pools_over_every_secret() {
    let legal: BTreeSet<CardIdx> = SecretId::all()
        .iter()
        .flat_map(|s| s.ids().iter().copied())
        .collect();
    let mut groups: BTreeMap<String, (Vec<&str>, SecretSet)> = BTreeMap::new();
    for g in GENERATORS {
        let set = g.pool.secrets(Some(&legal));
        let offline = g.pool.secrets(None);
        if rust_predicate(g.pool).1 == "any" {
            assert!(offline.is_empty(), "{} 没有合法卡表时造不出", g.class);
        } else {
            assert_eq!(offline, set, "{} 不看合法性", g.class);
        }
        let e = groups
            .entry(rust_predicate(g.pool).0)
            .or_insert((Vec::new(), set));
        e.0.push(g.class);
    }
    for (classes, set) in groups.values() {
        let names: Vec<String> = set.iter().map(|s| format!("{s:?}")).collect();
        eprintln!(
            "| {} | {} | {} |",
            classes.join("、"),
            set.len(),
            names.join("、")
        );
    }

    // 期望由独立脚本直接读 `CardDefs.xml`、照 Swift 谓词算出，不取自新版。
    use SecretId as S;
    let want: &[(&[&str], SecretSet)] = &[
        (
            &["AlterTime"],
            SecretSet::of(&[
                S::Duplicate,
                S::ManaBind,
                S::PotionOfPolymorph,
                S::SplittingImage,
                S::NetherwindPortal,
            ]),
        ),
        (
            &[
                "Blasteroid",
                "FireSpellPool",
                "FyrakkTheBlazing",
                "PlumeOfVulcanos",
                "PlumeOfVulcanos2",
                "Pyrotechnician",
                "SootSpewerGVG",
                "SootSpewerWONDERS",
                "Supernova",
            ],
            SecretSet::of(&[
                S::ExplosiveTrap,
                S::Effigy,
                S::ExplosiveRunes,
                S::Vaporize,
                S::FlameWard,
                S::FlamesOfInfinity,
            ]),
        ),
        (
            &[
                "BattleVicar",
                "BattleVicarCore",
                "GalacticCrusader",
                "SpearheartSentry",
            ],
            SecretSet::of(&[
                S::Avenge,
                S::EyeForAnEye,
                S::HandOfSalvation,
                S::Reckoning,
                S::Redemption,
                S::Repentance,
                S::SacredTrial,
                S::JudgementofJustice,
            ]),
        ),
        (
            &["DiscoAtTheEndOfTime", "TimelooperToki"],
            SecretSet::of(&[
                S::BearTrap,
                S::DartTrap,
                S::HiddenCache,
                S::PackTactics,
                S::OpenTheCages,
                S::EmergencyManeuvers,
                S::MotionDenied,
                S::Zombeeees,
                S::HiddenMeaning,
                S::BaitAndSwitch,
                S::BargainBin,
                S::Duplicate,
                S::Effigy,
                S::ManaBind,
                S::PotionOfPolymorph,
                S::SplittingImage,
                S::FlameWard,
                S::NetherwindPortal,
                S::RiggedFaireGame,
                S::VengefulVisage,
                S::Objection,
                S::AzeriteVein,
                S::SummoningWard,
                S::AutodefenseMatrix,
                S::CompetitiveSpirit,
                S::GetawayKodo,
                S::GallopingSavior,
                S::HandOfSalvation,
                S::HiddenWisdom,
                S::NeverSurrender,
                S::OhMyYogg,
                S::Reckoning,
                S::SacredTrial,
                S::JudgementofJustice,
                S::Bamboozle,
                S::DirtyTricks,
                S::Evasion,
                S::ShadowClone,
                S::Shenanigans,
                S::SuddenBetrayal,
                S::DoubleCross,
                S::Kidnap,
                S::StickySituation,
                S::Perjury,
            ]),
        ),
        (
            &[
                "EntropicRift",
                "ShadowSpellPool",
                "SketchArtist",
                "TamsinRoame",
                "UmbralGeist",
            ],
            SecretSet::of(&[S::OhMyYogg, S::ShadowClone]),
        ),
        (
            &["FiddlefireImp"],
            SecretSet::of(&[
                S::Effigy,
                S::ExplosiveRunes,
                S::Vaporize,
                S::FlameWard,
                S::FlamesOfInfinity,
            ]),
        ),
        (
            &[
                "LadyDeathwhisper",
                "SweetenedSnowflurry",
                "SweetenedSnowflurryMini",
            ],
            SecretSet::of(&[
                S::FreezingTrap,
                S::IceTrap,
                S::FrozenClone,
                S::IceBarrier,
                S::IceBlock,
                S::OasisAlly,
            ]),
        ),
        (
            &["SubmergedSpacerock"],
            SecretSet::of(&[
                S::Counterspell,
                S::Duplicate,
                S::ManaBind,
                S::MirrorEntity,
                S::PotionOfPolymorph,
                S::SplittingImage,
                S::NetherwindPortal,
                S::MysticMisdirection,
            ]),
        ),
        (
            &["TearReality"],
            SecretSet::of(&[
                S::Duplicate,
                S::Effigy,
                S::ManaBind,
                S::PotionOfPolymorph,
                S::SplittingImage,
                S::FlameWard,
                S::NetherwindPortal,
                S::RiggedFaireGame,
                S::VengefulVisage,
                S::Objection,
                S::AzeriteVein,
                S::SummoningWard,
            ]),
        ),
        (
            &["TwilightMender"],
            SecretSet::of(&[
                S::Avenge,
                S::EyeForAnEye,
                S::HandOfSalvation,
                S::OhMyYogg,
                S::Reckoning,
                S::Redemption,
                S::Repentance,
                S::SacredTrial,
                S::JudgementofJustice,
                S::ShadowClone,
            ]),
        ),
        (
            &[
                "ArcaneKeysmith",
                "HiddenObjects",
                "MageSecretPool",
                "ReliquaryResearcher",
                "RingToss",
                "TricksyImproviser",
            ],
            SecretSet::of_class(TagClass::Mage),
        ),
        (
            &["DesperateMeasures", "DesperateMeasuresToken", "Hydrologist"],
            SecretSet::of_class(TagClass::Paladin),
        ),
    ];
    let mut checked = 0;
    for (classes, set) in want {
        for class in *classes {
            let g = GENERATORS.iter().find(|g| g.class == *class).unwrap();
            let got = g.pool.secrets(Some(&legal));
            assert!(got == *set, "{class}：{:?}", got.iter().collect::<Vec<_>>());
            checked += 1;
        }
    }
    assert_eq!(checked, GENERATORS.len());
}
