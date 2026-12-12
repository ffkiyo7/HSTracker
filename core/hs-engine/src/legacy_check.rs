//! 拿旧版 Swift 源码逐条核对查表与具名常量（只在测试里编译）。
//!
//! 这些表里大部分牌在对局语料里从没出现过，对账照不到；抄错一个 id 只有这里能发现。

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use hs_carddb::{CardIdx, db};

use crate::card_tables::{Generated, power_known, trigger_known};
use crate::cards;
use crate::state::DeckLocation;

const CONSTANTS: &str = include_str!("cards.rs");
/// `hs-model` 的实体方法也按名字判断几张牌。
const MODEL_CONSTANTS: &str = include_str!("../../hs-model/src/entity.rs");
const HOOKS: &str = include_str!("card_hooks.rs");

fn legacy(path: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../HSTracker");
    let path = root.join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// 去掉行注释与全部空白。
fn squeeze(text: &str) -> String {
    text.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .flat_map(str::chars)
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// `Collectible.Rogue.Kingsbane` → 卡 id（职业名不分大小写）。
struct Ids(BTreeMap<(String, String, String), String>);

impl Ids {
    fn load() -> Self {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../HSTracker/Logging/CardIds");
        let mut map = BTreeMap::new();
        for file in std::fs::read_dir(dir).expect("CardIds 目录") {
            let file = file.expect("目录项").path();
            if file.extension().is_none_or(|e| e != "swift") {
                continue;
            }
            let mut class = file.file_stem().unwrap().to_string_lossy().to_lowercase();
            let mut kind = String::new();
            for line in std::fs::read_to_string(&file).expect("读取").lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("static let ") {
                    let Some((name, value)) = rest.split_once('=') else {
                        continue;
                    };
                    let name = name.split(':').next().unwrap().trim();
                    if let Some(id) = value.trim().strip_prefix('"')
                        && let Some((id, _)) = id.split_once('"')
                    {
                        let key = (kind.clone(), class.clone(), name.to_owned());
                        map.insert(key, id.to_owned());
                    }
                    continue;
                }
                for word in line.split(|c: char| !c.is_alphanumeric()) {
                    if matches!(word, "Collectible" | "NonCollectible") {
                        kind = word.to_owned();
                    }
                }
                if let Some((_, rest)) = line.split_once("struct ") {
                    let name = rest.split(|c: char| !c.is_alphanumeric()).next().unwrap();
                    if !matches!(name, "Collectible" | "NonCollectible" | "CardIds") {
                        class = name.to_lowercase();
                    }
                }
            }
        }
        Self(map)
    }

    fn id(&self, path: &str) -> &str {
        let path = path.strip_prefix("CardIds.").unwrap_or(path);
        let mut p = path.split('.').map(str::to_owned);
        let mut next = || p.next().unwrap_or_else(|| panic!("不完整的名字 {path}"));
        let key = (next(), next().to_lowercase(), next());
        self.0
            .get(&key)
            .unwrap_or_else(|| panic!("旧版没有 CardIds.{path}"))
    }

    fn card(&self, path: &str) -> CardIdx {
        let id = self.id(path);
        db().by_card_id(id)
            .unwrap_or_else(|| panic!("{path}（{id}）不在卡牌库里"))
    }
}

/// `switch` 的一个分支：卡名列表与去掉空白的分支体。
struct Case {
    names: Vec<String>,
    body: String,
}

fn cases(region: &str) -> Vec<Case> {
    let mut chunks: Vec<String> = Vec::new();
    for line in region.lines() {
        let t = line.trim_start();
        if t.starts_with("case ") || t.starts_with("default:") || chunks.is_empty() {
            chunks.push(String::new());
        }
        let last = chunks.last_mut().unwrap();
        last.push_str(line);
        last.push('\n');
    }
    chunks
        .iter()
        .map(|c| squeeze(c))
        .filter_map(|c| {
            let rest = c.strip_prefix("case")?;
            let (head, body) = rest.split_once(':')?;
            head.starts_with("CardIds.").then(|| Case {
                names: head.split(',').map(str::to_owned).collect(),
                body: body.to_owned(),
            })
        })
        .collect()
}

/// 分支体全是“加一张写死的牌”时给出这组牌。
fn fixed_cards(ids: &Ids, body: &str) -> Option<Vec<(CardIdx, u8, DeckLocation)>> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(call) = rest.strip_prefix("addKnownCardId(eventHandler:eventHandler,cardId:") {
        let (args, tail) = call.split_once(')')?;
        let mut args = args.split(',');
        let path = args.next()?;
        if !path.starts_with("CardIds.") {
            return None;
        }
        let (mut count, mut location) = (1, DeckLocation::Unknown);
        for a in args {
            match a.split_once(':')? {
                ("count", n) => count = n.parse().ok()?,
                ("location", l) if l.ends_with(".bottom") => location = DeckLocation::Bottom,
                _ => return None,
            }
        }
        out.push((ids.card(path), count, location));
        rest = tail;
    }
    (!out.is_empty() && rest.chars().all(|c| c == '}')).then_some(out)
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let (_, rest) = text
        .split_once(from)
        .unwrap_or_else(|| panic!("找不到 {from}"));
    rest.split_once(to)
        .unwrap_or_else(|| panic!("找不到 {to}"))
        .0
}

/// 源码里的具名常量：旧版名字 → (Rust 名, `db::` 后的卡 id)。
fn constants(source: &'static str) -> BTreeMap<&'static str, (&'static str, &'static str)> {
    let mut out = BTreeMap::new();
    let mut path = None;
    for line in source.lines() {
        if let Some(p) = line
            .strip_prefix("/// `CardIds.")
            .and_then(|l| l.strip_suffix('`'))
        {
            path = Some(p);
        } else if let Some((name, value)) = line
            .trim_start_matches("pub(crate) ")
            .strip_prefix("const ")
            .and_then(|rest| {
                rest.split_once(": CardIdx = db::")
                    .or_else(|| rest.split_once(": CardIdx = cards::"))
            })
        {
            let path = path.take().unwrap_or_else(|| panic!("{name} 没写旧版名字"));
            out.insert(path, (name, value.trim_end_matches(';')));
        } else {
            path = None;
        }
    }
    out
}

fn check_table(
    ids: &Ids,
    region: &str,
    table: fn(CardIdx) -> Option<Generated>,
    expected: usize,
    not_ported: &[&str],
) {
    let constants = constants(CONSTANTS);
    let (mut fixed, mut missing) = (0, Vec::new());
    for case in cases(region) {
        let want = fixed_cards(ids, &case.body);
        for name in &case.names {
            let got = table(ids.card(name)).map(<[_]>::to_vec);
            assert_eq!(got, want, "{name}");
            if want.is_some() {
                fixed += 1;
                continue;
            }
            // 带逻辑的分支：至少要在 card_hooks.rs 里用到这张牌。
            let short = name.strip_prefix("CardIds.").unwrap();
            let used = constants
                .get(short)
                .is_some_and(|(rust, _)| HOOKS.contains(&format!("cards::{rust}")));
            if !used && !not_ported.contains(&short) {
                missing.push(short.to_owned());
            }
        }
    }
    assert_eq!(missing, Vec::<String>::new(), "旧版有、新版没处理");
    assert_eq!(fixed, expected);
}

#[test]
fn generated_card_tables_match_the_legacy_switch() {
    let ids = Ids::load();
    let source = legacy("Logging/Parsers/PowerGameStateParser.swift");
    let blocks = between(
        &source,
        "if blockType == \"TRIGGER\" {",
        "contains(\"BlockType=JOUST\")",
    );
    let (trigger, power) = blocks
        .split_once("} else { // type == \"POWER\"")
        .expect("POWER 分支");
    check_table(
        &ids,
        trigger,
        trigger_known,
        63,
        // 只写一个没人读的列表，不移植。
        &["Collectible.Neutral.AugmentedElekk"],
    );
    check_table(&ids, power, power_known, 116, &[]);
    // 表里没有旧版之外的条目。
    let arms = include_str!("card_tables.rs")
        .lines()
        .filter(|l| l.trim_start().starts_with("db::"))
        .count();
    assert_eq!(arms, 63 + 116);
}

#[test]
fn named_cards_match_the_legacy_ids() {
    let ids = Ids::load();
    let engine = constants(CONSTANTS);
    assert!(engine.len() > 100, "只解析到 {} 个", engine.len());
    let model = constants(MODEL_CONSTANTS);
    assert_eq!(model.len(), 3);
    for (path, (name, id)) in engine.into_iter().chain(model) {
        assert_eq!(ids.id(path), id, "{name}");
    }
}

#[test]
fn upgrade_overrides_match_the_legacy_map() {
    let ids = Ids::load();
    let source = legacy("Logging/CardIds/CardIds.swift");
    let body = squeeze(between(&source, "static let upgradeOverrides = [", "]"));
    let pairs: Vec<_> = body
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| p.split_once(':').expect("键值对"))
        .collect();
    assert_eq!(pairs.len(), 22);
    for (from, to) in &pairs {
        let got = cards::upgrade_override(ids.card(from));
        assert_eq!(got, Some(ids.card(to)), "{from}");
    }
    let from: BTreeSet<_> = pairs.iter().map(|(f, _)| ids.card(f)).collect();
    for i in 0..db().len() as u32 {
        let card = CardIdx(i);
        assert_eq!(
            cards::upgrade_override(card).is_some(),
            from.contains(&card)
        );
    }
}

#[test]
fn fabled_groups_match_the_legacy_map() {
    let ids = Ids::load();
    let source = legacy("Logging/CardIds/CardIds.swift");
    let body = squeeze(between(
        &source,
        "private static let fabledGroups = ",
        "static let fabledDict",
    ));
    let want: Vec<Vec<CardIdx>> = body
        .split("CardClass.")
        .skip(1)
        .map(|g| {
            let (_, list) = g.split_once('[').expect("数组");
            let (list, _) = list.split_once(']').expect("数组");
            list.split(',').map(|p| ids.card(p)).collect()
        })
        .collect();
    let got: Vec<Vec<CardIdx>> = cards::FABLED_GROUPS.iter().map(|g| g.to_vec()).collect();
    assert_eq!(got, want);
    for group in want {
        for card in &group {
            assert_eq!(cards::fabled_group(*card), Some(&group[..]));
        }
    }
}

#[test]
fn starships_match_the_legacy_list() {
    let ids = Ids::load();
    let source = legacy("Hearthstone/CardUtils.swift");
    let body = squeeze(between(&source, "_starshipIds = [", "]"));
    let want: Vec<_> = body
        .split(',')
        .filter(|p| !p.is_empty())
        .map(|p| ids.card(p))
        .collect();
    assert_eq!(cards::STARSHIPS, want);
}
