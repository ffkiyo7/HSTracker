//! deckstring 解码对账（全量档，`#[ignore]`；GM7 不在时硬失败）：
//!
//! - GM7 `raw/` 全部会话的每个 `Finding Game With Deck:` 块都能解码；
//! - Oracle 用到的会话里，每局按旧版 `gm7Deck` 规则选出的卡组（上一局之后、本局 GameState
//!   `CREATE_GAME` 及以前的最后一个 Finding 块）经 `hs-carddb` 换成 card_id 后，与 Oracle
//!   `header.player_deck` 的 cards + sideboards 完全一致；
//! - 仓库 fixture 的 `*.deck.json`：在 GM7 全部 Finding 块里找同一套牌互证，结果打印出来。
//!
//! 下界用「上一局的 `CREATE_GAME`」而不是旧版的「上一局最后一行」：区间只往前放宽，取的仍是
//! 区间内最后一块，对绑定了卡组（`deck_bound`）的局结果相同；未绑定卡组的局不比。

mod support;

use std::collections::BTreeMap;
use std::path::Path;

use hs_carddb::{CardDb, DbfId, db};
use hs_log::deckstring::{DeckList, decode};
use hs_log::power::PrintPower;
use hs_log::{FoundDeck, Line, PowerEvent, PowerSource, finding_blocks, lex_decks, lex_power};
use hs_model::LogTime;
use support::{Session, fixtures, gm7_root, gm7_sessions};

/// 与 Oracle `makePlainDeck` 同形：`cards` 按 id 排序（不合并重复项）、sideboards 按主人排序。
#[derive(Debug, PartialEq, Eq)]
struct PlainDeck {
    cards: Vec<(String, i64)>,
    sideboards: Vec<(String, Vec<(String, i64)>)>,
}

/// 照抄 `DeckSerializer.deserialize` + `getSideboards`：主卡 / 附属卡按 `collectible: false` 查，
/// 附属卡主人按可收藏查，查不到的跳过；同一主人下重复的附属卡后者覆盖前者。
fn plain(db: &CardDb, deck: &DeckList) -> PlainDeck {
    let id = |dbf: DbfId| {
        db.by_dbf_id(dbf)
            .map(|i| db.card(i).card_id().as_str().to_owned())
    };
    let mut cards: Vec<(String, i64)> = deck
        .cards
        .iter()
        .filter_map(|&(dbf, n)| id(dbf).map(|c| (c, i64::from(n))))
        .collect();
    cards.sort();
    let mut by_owner: BTreeMap<u32, BTreeMap<u32, u32>> = BTreeMap::new();
    for s in &deck.sideboards {
        by_owner
            .entry(s.owner.0)
            .or_default()
            .insert(s.card.0, s.count);
    }
    let mut sideboards: Vec<(String, Vec<(String, i64)>)> = by_owner
        .iter()
        .filter_map(|(&owner, side)| {
            let owner = db
                .by_dbf_id_collectible(DbfId(owner))
                .map(|i| db.card(i).card_id().as_str().to_owned())?;
            let mut c: Vec<(String, i64)> = side
                .iter()
                .filter_map(|(&dbf, &n)| id(DbfId(dbf)).map(|c| (c, i64::from(n))))
                .collect();
            c.sort();
            Some((owner, c))
        })
        .collect();
    sideboards.sort();
    PlainDeck { cards, sideboards }
}

fn json_cards(v: &serde_json::Value, id_key: &str) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = v
        .as_array()
        .expect("cards 数组")
        .iter()
        .map(|c| {
            (
                c[id_key].as_str().unwrap().to_owned(),
                c["count"].as_i64().unwrap(),
            )
        })
        .collect();
    out.sort();
    out
}

fn json_deck(v: &serde_json::Value, id_key: &str) -> PlainDeck {
    let mut sideboards: Vec<(String, Vec<(String, i64)>)> = v["sideboards"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| {
                    (
                        s["owner_card_id"].as_str().unwrap().to_owned(),
                        json_cards(&s["cards"], id_key),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    sideboards.sort();
    PlainDeck {
        cards: json_cards(&v["cards"], id_key),
        sideboards,
    }
}

/// 一个会话的 Finding 块（拥有所有权的 deck string 与时间）。
fn finding(session: &Session) -> Vec<(LogTime, u32, String, String)> {
    let lines: Vec<Line<'_, _>> = lex_decks(&session.decks, &session.clock)
        .map(|l| l.unwrap_or_else(|e| panic!("{e}")))
        .collect();
    finding_blocks(&lines)
        .into_iter()
        .map(|f: FoundDeck<'_>| {
            (
                f.time,
                f.at.line_no,
                f.name.to_owned(),
                f.deck_string.to_owned(),
            )
        })
        .collect()
}

/// `GameState.DebugPrintPower() - CREATE_GAME` 的 `(行号, 时间)`。
fn creates(session: &Session) -> Vec<(u32, LogTime)> {
    lex_power(&session.power, &session.clock)
        .map(|l| l.unwrap_or_else(|e| panic!("{e}")))
        .filter(|l| {
            matches!(
                l.event,
                PowerEvent::Print(PowerSource::GameState, PrintPower::CreateGame)
            )
        })
        .map(|l| (l.at.line_no, l.time))
        .collect()
}

#[test]
#[ignore = "全量档：扫 GM7 Decks.log 与 Oracle，由 scripts/test.sh 执行"]
fn deckstrings_match_oracle_player_deck() {
    let db = db();
    let oracle = gm7_root().join("hstracker-corpus/oracle");
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(oracle.join("manifest.json")).expect("读 Oracle manifest"),
    )
    .unwrap();

    // 1. 全部会话的全部 Finding 块都能解码
    let mut all_blocks: Vec<(String, u32, PlainDeck)> = Vec::new();
    let mut failures = Vec::new();
    for dir in gm7_sessions() {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let s = Session::load(&dir);
        for (_, line_no, _, ds) in finding(&s) {
            match decode(&ds) {
                Ok(d) => all_blocks.push((name.clone(), line_no, plain(db, &d))),
                Err(e) => failures.push(format!(
                    "{name}/Decks.log 第 {line_no} 行 deckstring 解码失败：{e:?}"
                )),
            }
        }
    }
    eprintln!("GM7 全部 Finding 块：{} 个可解码", all_blocks.len());

    // 2. Oracle 每局对账
    let mut games: BTreeMap<String, Vec<(u32, String)>> = BTreeMap::new();
    for g in manifest["games"].as_array().unwrap() {
        if g["source_type"] != "gm7"
            || !g["deck_bound"].as_bool().unwrap()
            || !g["variant"].is_null()
        {
            continue;
        }
        let dir = g["source_path"]
            .as_str()
            .unwrap()
            .trim_start_matches("raw/")
            .to_owned();
        let file = oracle.join(g["file"].as_str().unwrap());
        let text = std::fs::read_to_string(&file).unwrap();
        let mut it = text.lines();
        let header: serde_json::Value = serde_json::from_str(it.next().unwrap()).unwrap();
        let first: serde_json::Value = serde_json::from_str(it.next().unwrap()).unwrap();
        assert_eq!(first["source_file"], "Power.log", "{}", file.display());
        let first_line = u32::try_from(first["line_no"].as_u64().unwrap()).unwrap();
        let _ = &header;
        games
            .entry(dir)
            .or_default()
            .push((first_line, file.to_string_lossy().into_owned()));
    }
    let raw = gm7_root().join("hstracker-corpus/raw");
    let mut compared = 0;
    for (dir, list) in &games {
        let s = Session::load(&raw.join(dir));
        let blocks = finding(&s);
        let creates = creates(&s);
        let mut prev_create: Option<LogTime> = None;
        for (first_line, file) in list {
            let &(create_line, create) = creates
                .iter()
                .rev()
                .find(|(n, _)| n <= first_line)
                .unwrap_or_else(|| {
                    panic!("{file}：第 {first_line} 行之前没有 GameState CREATE_GAME")
                });
            let found = blocks
                .iter()
                .rev()
                .find(|(t, ..)| *t <= create && prev_create.is_none_or(|p| p < *t));
            prev_create = Some(create);
            let Some((_, deck_line, deck_name, ds)) = found else {
                failures.push(format!(
                    "{file}：CREATE_GAME（第 {create_line} 行）之前找不到 Finding 块"
                ));
                continue;
            };
            let header: serde_json::Value = serde_json::from_str(
                std::fs::read_to_string(file)
                    .unwrap()
                    .lines()
                    .next()
                    .unwrap(),
            )
            .unwrap();
            let expected = json_deck(&header["player_deck"], "card_id");
            let got = plain(db, &decode(ds).expect("上面已解码过"));
            if got != expected {
                failures.push(format!(
                    "{}：Decks.log 第 {deck_line} 行「{deck_name}」与 Oracle player_deck 不一致\n  Rust:   {got:?}\n  Oracle: {expected:?}",
                    Path::new(file).file_name().unwrap().to_string_lossy()
                ));
            }
            compared += 1;
        }
    }
    eprintln!("Oracle 对账：{} 个会话、{compared} 局", games.len());
    assert_eq!(games.len(), 9, "Oracle 应覆盖 9 个 GM7 会话");

    // 3. fixture 卡组互证（只报告）
    let mut seen = std::collections::BTreeSet::new();
    for (_, _, deck_path) in fixtures() {
        if !seen.insert(deck_path.clone()) {
            continue;
        }
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&deck_path).unwrap()).unwrap();
        let want = json_deck(&v, "id");
        let hits: Vec<_> = all_blocks.iter().filter(|(_, _, d)| *d == want).collect();
        let name = deck_path.file_name().unwrap().to_string_lossy();
        match hits.first() {
            Some((s, n, _)) => eprintln!(
                "fixture 卡组 {name}：与 GM7 {s}/Decks.log 第 {n} 行等 {} 个 Finding 块一致",
                hits.len()
            ),
            None => {
                // 最接近的一块：按「主卡 (id, 张数) 对称差」计
                let diff = |d: &PlainDeck| {
                    let a: std::collections::BTreeSet<_> = d.cards.iter().collect();
                    let b: std::collections::BTreeSet<_> = want.cards.iter().collect();
                    a.symmetric_difference(&b).count()
                };
                let near = all_blocks.iter().min_by_key(|(_, _, d)| diff(d));
                let near = near.map_or_else(String::new, |(s, n, d)| {
                    format!(
                        "；最接近的是 {s}/Decks.log 第 {n} 行，主卡对称差 {} 项",
                        diff(d)
                    )
                });
                eprintln!("fixture 卡组 {name}：GM7 里没有同一套牌（无法互证）{near}");
            }
        }
    }

    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
