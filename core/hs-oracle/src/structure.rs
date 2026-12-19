//! `OracleStructure.games`、玩家名/MatchInfo 与卡组选择的逐条移植
//! （对照 `HSTrackerTests/GoldenOracleExportTests.swift:113-227, 256-262, 348-364, 1075-1085, 1151-1174`）。

use std::collections::BTreeMap;

use hs_carddb::{CardDb, DbfId};
use hs_log::power::PrintPower;
use hs_log::{FoundDeck, PowerEvent, TimelineLine, deckstring};
use hs_model::{PlayerId, Step};

use crate::manifest::OracleDeckFile;
use crate::record::{OracleDeckCard, OracleDeckSideboard, OraclePlainDeck};

/// 匿名人类玩家的占位名（`OracleReplayer.unknownHuman`）。
pub const UNKNOWN_HUMAN_PLAYER: &str = "UNKNOWN HUMAN PLAYER";

/// 重连分段边界（`OracleSegment`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentSpec {
    /// 本分段的 `GameState.DebugPrintPower() - CREATE_GAME` 在归并时间轴里的下标。
    pub create_index: usize,
    /// 上一分段结束的位置：有 `LoadingScreen.log` 的重连 `Gameplay.Start` 时取它，否则取 `create_index`。
    pub boundary_index: usize,
}

/// 单局结构切分结果（`OracleGameSpec`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameSpec {
    /// 源文件内 1-based 局号。
    pub index: usize,
    /// 分段列表（正常局 1 段，重连局多段）。
    pub segments: Vec<SegmentSpec>,
    /// 本局入口行下标（真 LoadingScreen 为 `Gameplay.Start`，否则为首段 `create_index`）。
    pub entry_index: usize,
    /// 本局结束行下标（左闭右开）。
    pub end_index: usize,
    /// `STATE=COMPLETE` 行下标（截断局为 `None`）。
    pub complete_index: Option<usize>,
    /// 是否截断局。
    pub truncated: bool,
    /// 是否走真实 LoadingScreen 开局。
    pub real_loading_screen: bool,
    /// 首段 `GameState.DebugPrintGame() - GameType=...`。
    pub game_type_name: Option<String>,
    /// 首段 `GameState.DebugPrintGame() - PlayerID=n, PlayerName=...`。
    pub players: Vec<(u8, String)>,
}

impl GameSpec {
    /// 是否练习模式（`GT_VS_AI`）。
    pub fn is_practice(&self) -> bool {
        self.game_type_name.as_deref() == Some("GT_VS_AI")
    }

    /// 对应 `manifest.json` 的 `game_start_source`。
    pub const fn game_start_source(&self) -> &'static str {
        if self.real_loading_screen {
            "loading_screen"
        } else {
            "synthetic"
        }
    }
}

/// 由日志 `PlayerID / PlayerName` 补齐的 `MatchInfo`（`OracleReplayer.MatchInfoStandIn`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchInfo {
    /// 我方 PlayerID。
    pub local_id: PlayerId,
    /// 我方玩家名。
    pub local_name: String,
    /// 对手 PlayerID。
    pub opponent_id: PlayerId,
    /// 对手玩家名（匿名时为空串）。
    pub opponent_name: String,
}

/// 绑定到引擎的套牌（`Deck` 的纯值表示）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundDeck {
    /// 卡组名。
    pub name: String,
    /// 职业（小写，如 `"rogue"` / `"priest"` / `"neutral"`）。
    pub player_class: String,
    /// 英雄 `card_id`（fixture JSON 为空串）。
    pub hero_id: String,
    /// 主卡表（原序或排序由使用方决定；转为 `OraclePlainDeck` 时按 `card_id` 排序）。
    pub cards: Vec<OracleDeckCard>,
    /// 备牌表。
    pub sideboards: Vec<OracleDeckSideboard>,
}

impl BoundDeck {
    /// 从仓库 fixture `*.deck.json` 构造（照抄 `OracleDeckFile.makeDeck`）。
    pub fn from_fixture_file(file: &OracleDeckFile) -> Self {
        Self {
            name: file.name.clone(),
            player_class: file.player_class.clone(),
            hero_id: String::new(),
            cards: file
                .cards
                .iter()
                .map(|c| OracleDeckCard {
                    card_id: c.id.clone(),
                    count: c.count,
                })
                .collect(),
            sideboards: file
                .sideboards
                .iter()
                .map(|s| OracleDeckSideboard {
                    owner_card_id: s.owner_card_id.clone(),
                    cards: s
                        .cards
                        .iter()
                        .map(|c| OracleDeckCard {
                            card_id: c.id.clone(),
                            count: c.count,
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// 转为 Oracle `header.player_deck` 的规范形态（`OracleDecks.makePlainDeck`）。
    pub fn to_plain_deck(&self) -> OraclePlainDeck {
        let mut cards = self.cards.clone();
        cards.sort_by(|a, b| a.card_id.cmp(&b.card_id));
        let mut sideboards: Vec<OracleDeckSideboard> = self
            .sideboards
            .iter()
            .map(|s| {
                let mut sc = s.cards.clone();
                sc.sort_by(|a, b| a.card_id.cmp(&b.card_id));
                OracleDeckSideboard {
                    owner_card_id: s.owner_card_id.clone(),
                    cards: sc,
                }
            })
            .collect();
        sideboards.sort_by(|a, b| a.owner_card_id.cmp(&b.owner_card_id));
        OraclePlainDeck {
            player_class: self.player_class.clone(),
            cards,
            sideboards,
        }
    }
}

/// 行谓词：完全照抄 `OracleLine`（`GoldenOracleExportTests.swift:30-38`）。
pub(crate) fn is_power_task_list(line: &TimelineLine<'_>) -> bool {
    matches!(
        line,
        TimelineLine::Power(l) if l.content.starts_with("PowerTaskList.DebugPrintPower")
    )
}

pub(crate) fn is_game_state_create_game(line: &TimelineLine<'_>) -> bool {
    matches!(
        line,
        TimelineLine::Power(l) if l.content.starts_with("GameState.DebugPrintPower() - CREATE_GAME")
    )
}

pub(crate) fn is_complete(line: &TimelineLine<'_>) -> bool {
    // 每一行都要问一次：先看已经解析好的标签值，只有 `value=COMPLETE` 的行才去整行找子串
    // （`str::contains` 每次都要为长模式重建查找表，快档里占过一成）。
    matches!(
        line,
        TimelineLine::Power(l)
            if matches!(
                &l.event,
                PowerEvent::Print(_, PrintPower::TagChange { value, .. })
                    if value.raw.starts_with("COMPLETE")
            ) && l.content.starts_with("PowerTaskList.DebugPrintPower")
                && l.content.contains("TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE")
    )
}

pub(crate) fn is_block_start(line: &TimelineLine<'_>) -> bool {
    matches!(
        line,
        TimelineLine::Power(l)
            if l.content.starts_with("PowerTaskList.DebugPrintPower")
                && l.content.contains("BLOCK_START")
    )
}

pub(crate) fn is_block_end(line: &TimelineLine<'_>) -> bool {
    matches!(
        line,
        TimelineLine::Power(l)
            if l.content.starts_with("PowerTaskList.DebugPrintPower")
                && l.content.contains("BLOCK_END")
    )
}

pub(crate) fn is_ptl_create_game(line: &TimelineLine<'_>) -> bool {
    matches!(
        line,
        TimelineLine::Power(l)
            if l.content.starts_with("PowerTaskList.DebugPrintPower")
                && l.content.contains("CREATE_GAME")
    )
}

pub(crate) fn is_play_block_start(line: &TimelineLine<'_>) -> bool {
    matches!(
        line,
        TimelineLine::Power(l)
            if l.content.starts_with("PowerTaskList.DebugPrintPower")
                && l.content.contains("BLOCK_START BlockType=PLAY")
    )
}

pub(crate) fn is_gameplay_start(line: &TimelineLine<'_>) -> bool {
    matches!(
        line,
        TimelineLine::LoadingScreen(l) if l.content.contains("Gameplay.Start")
    )
}

fn parse_step_raw_string(name: &str) -> Option<u32> {
    if let Some(step) = Step::from_log_name(name) {
        return Some(step.to_u32());
    }
    if let Ok(v) = name.parse::<u32>()
        && !matches!(Step::from_u32(v), Step::Other(_))
    {
        return Some(v);
    }
    None
}

/// 照抄 `OracleStructure.gameEntityTurnStep`（`GoldenOracleExportTests.swift:138-155`）。
fn game_entity_turn_step(lines: &[TimelineLine<'_>], after: usize) -> (i64, u32) {
    let mut turn: i64 = 0;
    let mut step: u32 = 0;
    let end = lines.len().min(after + 80);
    for line in &lines[(after + 1).min(lines.len())..end] {
        let content = match line {
            TimelineLine::Power(l) => l.content,
            TimelineLine::LoadingScreen(l) => l.content,
        };
        if content.contains("Player EntityID=") {
            break;
        }
        if matches!(line, TimelineLine::Power(_)) && content.starts_with("GameState.") {
            if let Some(idx) = content.find("tag=TURN value=") {
                let tail = content[idx + "tag=TURN value=".len()..].trim();
                if let Ok(v) = tail.parse::<i64>() {
                    turn = v;
                }
            } else if let Some(idx) = content.find("tag=STEP value=") {
                let tail = content[idx + "tag=STEP value=".len()..].trim();
                if let Some(v) = parse_step_raw_string(tail) {
                    step = v;
                }
            }
        }
    }
    (turn, step)
}

/// 照抄 `OracleStructure.games`（`GoldenOracleExportTests.swift:157-226`）。
pub fn split_games(lines: &[TimelineLine<'_>], has_loading_screen: bool) -> Vec<GameSpec> {
    let mut games: Vec<GameSpec> = Vec::new();
    let mut current: Option<GameSpec> = None;
    let mut last_gameplay_start: Option<usize> = None;
    let mut lower_bound: usize = 0;

    let entry = |create_index: usize,
                 last_gameplay_start: Option<usize>,
                 lower_bound: usize|
     -> (usize, bool) {
        if has_loading_screen
            && let Some(start) = last_gameplay_start
            && start >= lower_bound
            && start < create_index
        {
            return (start, true);
        }
        (create_index, false)
    };

    for (i, l) in lines.iter().enumerate() {
        if is_gameplay_start(l) {
            last_gameplay_start = Some(i);
        }
        if is_game_state_create_game(l) {
            if let Some(mut game) = current.take()
                && game.complete_index.is_none()
            {
                let (turn, step) = game_entity_turn_step(lines, i);
                if turn > 0 || step > Step::BeginMulligan.to_u32() {
                    let last_create = game.segments.last().map_or(0, |s| s.create_index);
                    let boundary = if has_loading_screen
                        && let Some(start) = last_gameplay_start
                        && start > last_create
                    {
                        start
                    } else {
                        i
                    };
                    game.segments.push(SegmentSpec {
                        create_index: i,
                        boundary_index: boundary,
                    });
                    current = Some(game);
                    continue;
                }
                // 截断局：在下一局入口处结束。
                let (next_entry, _) = entry(i, last_gameplay_start, lower_bound);
                game.end_index = next_entry;
                game.truncated = true;
                games.push(game);
                lower_bound = next_entry;
            }
            let (e, real) = entry(i, last_gameplay_start, lower_bound);
            current = Some(GameSpec {
                index: games.len() + 1,
                segments: vec![SegmentSpec {
                    create_index: i,
                    boundary_index: i,
                }],
                entry_index: e,
                end_index: lines.len(),
                complete_index: None,
                truncated: false,
                real_loading_screen: real,
                game_type_name: None,
                players: Vec::new(),
            });
        }
        if let Some(mut game) = current.take() {
            if game.complete_index.is_none() {
                if let TimelineLine::Power(pl) = l {
                    if game.players.len() < 2
                        && game.segments.len() == 1
                        && let Some(pos) = pl.content.find("GameState.DebugPrintGame() - PlayerID=")
                    {
                        let rest =
                            &pl.content[pos + "GameState.DebugPrintGame() - PlayerID=".len()..];
                        let mut parts = rest.split(", PlayerName=");
                        if let (Some(id_str), Some(name_str), None) =
                            (parts.next(), parts.next(), parts.next())
                            && let Ok(id) = id_str.parse::<u8>()
                        {
                            game.players.push((id, name_str.trim().to_owned()));
                        }
                    }
                    if game.game_type_name.is_none()
                        && pl
                            .content
                            .starts_with("GameState.DebugPrintGame() - GameType=")
                        && let Some(pos) = pl.content.find("GameType=")
                    {
                        game.game_type_name =
                            Some(pl.content[pos + "GameType=".len()..].trim().to_owned());
                    }
                }
                if is_complete(l) {
                    game.complete_index = Some(i);
                    game.end_index = i + 1;
                    games.push(game);
                    lower_bound = i + 1;
                    continue;
                }
            }
            current = Some(game);
        }
    }
    if let Some(mut last) = current {
        last.end_index = lines.len();
        last.truncated = true;
        games.push(last);
    }
    games
}

/// 照抄 `GoldenOracleExporter.mostFrequentName`（`GoldenOracleExportTests.swift:1075-1085`）：
/// 统计所有对局中非 `UNKNOWN HUMAN PLAYER` 的玩家名频次，按频次降序、字典序升序取第一名。
pub fn most_frequent_name<'a>(games: impl IntoIterator<Item = &'a GameSpec>) -> Option<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for game in games {
        for (_, name) in &game.players {
            if name != UNKNOWN_HUMAN_PLAYER {
                *counts.entry(name.as_str()).or_insert(0) += 1;
            }
        }
    }
    counts
        .into_iter()
        .max_by(|(k1, v1), (k2, v2)| v1.cmp(v2).then_with(|| k2.cmp(k1)))
        .map(|(name, _)| name.to_owned())
}

/// 照抄 `OracleReplayer.matchInfo`（`GoldenOracleExportTests.swift:348-364`）。
pub fn match_info(spec: &GameSpec, preferred_local_name: Option<&str>) -> Option<MatchInfo> {
    if spec.players.len() != 2 {
        return None;
    }
    let a = &spec.players[0];
    let b = &spec.players[1];
    let (local, other) = if a.1 == UNKNOWN_HUMAN_PLAYER && b.1 != UNKNOWN_HUMAN_PLAYER {
        (b, a)
    } else if b.1 == UNKNOWN_HUMAN_PLAYER && a.1 != UNKNOWN_HUMAN_PLAYER {
        (a, b)
    } else if let Some(preferred) = preferred_local_name
        && (a.1 == preferred || b.1 == preferred)
    {
        if a.1 == preferred { (a, b) } else { (b, a) }
    } else {
        return None;
    };
    Some(MatchInfo {
        local_id: PlayerId(local.0),
        local_name: local.1.clone(),
        opponent_id: PlayerId(other.0),
        opponent_name: if other.1 == UNKNOWN_HUMAN_PLAYER {
            String::new()
        } else {
            other.1.clone()
        },
    })
}

/// 照抄 `GoldenOracleExporter.gm7Deck`（`GoldenOracleExportTests.swift:1151-1174`）：
/// 取 `(上一局最后一行时间, 本局首段 CREATE_GAME 时间]` 内最后一块 `Finding Game With Deck:`，
/// 解码 deckstring 并经 `hs-carddb` 转为 [`BoundDeck`]。
pub fn select_gm7_deck(
    lines: &[TimelineLine<'_>],
    games: &[GameSpec],
    spec: &GameSpec,
    decks: &[FoundDeck<'_>],
    db: &CardDb,
) -> Option<BoundDeck> {
    let create = lines.get(spec.segments.first()?.create_index)?.time();
    let lower = games
        .iter()
        .rfind(|g| g.index < spec.index)
        .and_then(|prev| {
            let end_idx = prev
                .entry_index
                .max(prev.end_index.min(lines.len()).saturating_sub(1));
            lines.get(end_idx).map(TimelineLine::time)
        });
    let found = decks
        .iter()
        .rfind(|d| d.time <= create && lower.is_none_or(|lo| lo < d.time))?;
    bound_deck_from_deckstring(found.name, found.deck_string, db)
}

/// 由一块 `Finding Game With Deck:` 的卡组名与 deckstring 解码出 [`BoundDeck`]（`gm7Deck` 的后半段；
/// 连续会话重放也用它解码 `hs_io::SessionFeeder` 实时选出的卡组）。
pub fn bound_deck_from_deckstring(name: &str, deck_string: &str, db: &CardDb) -> Option<BoundDeck> {
    let parsed = deckstring::decode(deck_string).ok()?;
    if parsed.cards.is_empty() {
        return None;
    }
    let hero = parsed
        .heroes
        .first()
        .and_then(|&dbf| db.by_dbf_id(dbf))
        .map(|idx| db.card(idx));
    let player_class = hero
        .and_then(|c| c.class().swift_name())
        .unwrap_or("neutral")
        .to_owned();
    let hero_id = hero.map_or_else(String::new, |c| c.card_id().as_str().to_owned());

    let mut cards = Vec::with_capacity(parsed.cards.len());
    for &(dbf, count) in &parsed.cards {
        if let Some(idx) = db.by_dbf_id(dbf) {
            cards.push(OracleDeckCard {
                card_id: db.card(idx).card_id().as_str().to_owned(),
                count: i64::from(count),
            });
        }
    }
    if cards.is_empty() {
        return None;
    }

    // 照抄 DeckSerializer.getSideboards：主人按 collectible 查，同主人重复附属卡后者覆盖。
    let mut by_owner: BTreeMap<u32, BTreeMap<u32, u32>> = BTreeMap::new();
    for s in &parsed.sideboards {
        by_owner
            .entry(s.owner.0)
            .or_default()
            .insert(s.card.0, s.count);
    }
    let mut sideboards = Vec::new();
    for (owner_dbf, side_map) in by_owner {
        let Some(owner_idx) = db.by_dbf_id_collectible(DbfId(owner_dbf)) else {
            continue;
        };
        let owner_card_id = db.card(owner_idx).card_id().as_str().to_owned();
        let mut sc = Vec::new();
        for (card_dbf, count) in side_map {
            if let Some(cidx) = db.by_dbf_id(DbfId(card_dbf)) {
                sc.push(OracleDeckCard {
                    card_id: db.card(cidx).card_id().as_str().to_owned(),
                    count: i64::from(count),
                });
            }
        }
        sideboards.push(OracleDeckSideboard {
            owner_card_id,
            cards: sc,
        });
    }

    Some(BoundDeck {
        name: name.to_owned(),
        player_class,
        hero_id,
        cards,
        sideboards,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_log::{SessionClock, lex_loading_screen, lex_power, merge_timeline};

    fn parse_merged(power: &str, loading: &str) -> Vec<TimelineLine<'static>> {
        let p_bytes: &'static [u8] = Box::leak(power.as_bytes().to_vec().into_boxed_slice());
        let l_bytes: &'static [u8] = Box::leak(loading.as_bytes().to_vec().into_boxed_slice());
        let c = SessionClock::without_start();
        merge_timeline(
            lex_power(p_bytes, &c).map(Result::unwrap),
            lex_loading_screen(l_bytes, &c).map(Result::unwrap),
        )
        .collect()
    }

    #[test]
    fn splits_reconnect_vs_truncated_games() {
        let power = "\
D 10:00:01.0000000 GameState.DebugPrintPower() - CREATE_GAME
D 10:00:01.0000000 GameState.DebugPrintPower() -     GameEntity EntityID=1
D 10:00:01.0000000 GameState.DebugPrintPower() -         tag=TURN value=0
D 10:00:01.0000000 GameState.DebugPrintPower() -         tag=STEP value=BEGIN_MULLIGAN
D 10:00:01.0000000 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=2]
D 10:00:01.0000000 GameState.DebugPrintGame() - GameType=GT_RANKED
D 10:00:01.0000000 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Alice
D 10:00:01.0000000 GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER
D 10:00:05.0000000 GameState.DebugPrintPower() - CREATE_GAME
D 10:00:05.0000000 GameState.DebugPrintPower() -     GameEntity EntityID=1
D 10:00:05.0000000 GameState.DebugPrintPower() -         tag=TURN value=3
D 10:00:05.0000000 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=2]
D 10:00:10.0000000 PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE
D 10:00:20.0000000 GameState.DebugPrintPower() - CREATE_GAME
D 10:00:20.0000000 GameState.DebugPrintPower() -     GameEntity EntityID=1
D 10:00:20.0000000 GameState.DebugPrintPower() -         tag=TURN value=0
D 10:00:20.0000000 GameState.DebugPrintPower() -     Player EntityID=2 PlayerID=1 GameAccountId=[hi=1 lo=2]
";
        let loading = "\
D 10:00:00.5000000 Gameplay.Start()
D 10:00:04.5000000 Gameplay.Start()
";
        let lines = parse_merged(power, loading);
        let games = split_games(&lines, true);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].segments.len(), 2);
        assert!(!games[0].truncated);
        assert!(games[0].real_loading_screen);
        assert_eq!(games[0].entry_index, 0); // first Gameplay.Start
        assert!(games[0].segments[1].boundary_index < games[0].segments[1].create_index);
        assert_eq!(games[0].game_type_name.as_deref(), Some("GT_RANKED"));

        let mi = match_info(&games[0], None).unwrap();
        assert_eq!(mi.local_id, PlayerId(1));
        assert_eq!(mi.local_name, "Alice");
        assert_eq!(mi.opponent_id, PlayerId(2));
        assert_eq!(mi.opponent_name, "");

        assert_eq!(games[1].segments.len(), 1);
        assert!(games[1].truncated);
        assert!(!games[1].real_loading_screen);
    }

    #[test]
    fn most_frequent_name_ignores_unknown_and_breaks_ties_lexicographically() {
        let g1 = GameSpec {
            index: 1,
            segments: vec![],
            entry_index: 0,
            end_index: 0,
            complete_index: None,
            truncated: false,
            real_loading_screen: false,
            game_type_name: None,
            players: vec![(1, UNKNOWN_HUMAN_PLAYER.to_owned()), (2, "Bob".to_owned())],
        };
        let g2 = GameSpec {
            players: vec![(1, "Alice".to_owned()), (2, "Bob".to_owned())],
            ..g1.clone()
        };
        let g3 = GameSpec {
            players: vec![(1, "Alice".to_owned()), (2, "Charlie".to_owned())],
            ..g1.clone()
        };
        // Alice: 2, Bob: 2, Charlie: 1 -> tie broken by key < ("Alice" < "Bob")
        assert_eq!(
            most_frequent_name([&g1, &g2, &g3]).as_deref(),
            Some("Alice")
        );
    }
}
