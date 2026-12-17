//! T2-09 §5 通过标准 3：`.hsrec` 写读回放与直接喂入逐字节一致。
//!
//! 「直接喂」与「录了再放」各用一台全新引擎、同一套喂法（[`Live`]，阶段 4 `hs-app` 胶水的测试替身），
//! 两边一步一步同时推进，每发一帧就逐字节比一次，并比还原出来的每一行与每条输入。
//!
//! 临时文件一律放 `CARGO_TARGET_TMPDIR`（GM7 上的 target 目录），不写内置盘。

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use hs_engine::{DeckCard, DeckSideboard, DeckSpec, Engine, InputEvent as EngineInput, views};
use hs_io::{
    FeedAction, FeedConfig, FoundDeckOwned, HsRecHeader, HsRecRecord, HsRecWriter, LocalStamp,
    SessionBatch, SessionFeeder, SessionLine, SessionTailer, hsrec_path, read_hsrec, write_atomic,
};
use hs_model::EntityCardRef;
use hs_proto::{SnapshotBuilder, SnapshotPanels, wire};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let p = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("hs-io-hsrec")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn append(path: &Path, bytes: &[u8]) {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    f.write_all(bytes).unwrap();
}

/// 喂给会话层的一步。
#[derive(Debug, Clone, PartialEq)]
enum Step<'a> {
    Line(SessionLine<'a>),
    Input(wire::InputEvent),
}

fn deck_from_deckstring(d: &FoundDeckOwned) -> Option<DeckSpec> {
    let parsed = hs_log::deckstring::decode(&d.deck_string).ok()?;
    let db = hs_carddb::db();
    let id = |dbf| db.by_dbf_id(dbf).map(|i| db.card(i).card_id().as_str());
    let cards: Vec<DeckCard> = parsed
        .cards
        .iter()
        .filter_map(|&(dbf, n)| Some(DeckCard::new(id(dbf)?, n)))
        .collect();
    if cards.is_empty() {
        return None;
    }
    let mut sideboards: Vec<DeckSideboard> = Vec::new();
    for s in &parsed.sideboards {
        let (Some(owner), Some(card)) = (id(s.owner), id(s.card)) else {
            continue;
        };
        let owner = EntityCardRef::from_log(owner);
        match sideboards.iter_mut().find(|b| b.owner == owner) {
            Some(b) => b.cards.push(DeckCard::new(card, s.count)),
            None => sideboards.push(DeckSideboard {
                owner,
                cards: vec![DeckCard::new(card, s.count)],
            }),
        }
    }
    let player_class = parsed
        .heroes
        .first()
        .and_then(|&h| db.by_dbf_id(h))
        .and_then(|i| db.card(i).class().swift_name())
        .unwrap_or("neutral");
    Some(DeckSpec {
        player_class: Box::from(player_class),
        cards,
        sideboards,
    })
}

fn wire_cards(cards: &[wire::DeckCard]) -> Vec<DeckCard> {
    cards
        .iter()
        .map(|c| DeckCard::new(&c.card_id, c.count))
        .collect()
}

/// 会话层喂法：日志行 → 引擎 + [`SessionFeeder`]；非日志输入 → 引擎；顶层块结束、会话层动作、
/// 非日志输入之后排空延迟检查并发一帧。
struct Live {
    engine: Engine,
    feeder: SessionFeeder,
    builder: SnapshotBuilder,
    in_block: bool,
}

impl Live {
    fn new(local_player_name: Option<String>) -> Self {
        Self {
            engine: Engine::new(),
            feeder: SessionFeeder::new(FeedConfig { local_player_name }),
            builder: SnapshotBuilder::new(),
            in_block: false,
        }
    }

    fn publish(&mut self) -> Vec<u8> {
        self.engine.step(EngineInput::DrainDeferred);
        let st = self.engine.state();
        let panels = SnapshotPanels {
            player_tracker: (&views::player_tracker(st)).into(),
            opponent_tracker: (&views::opponent_tracker(st)).into(),
            opponent_hand: views::opponent_hand(st).as_slice().into(),
            session_state: (&views::session(st)).into(),
            ..SnapshotPanels::default()
        };
        self.builder.publish(&panels).to_vec()
    }

    fn step(&mut self, s: &Step<'_>) -> Option<Vec<u8>> {
        match s {
            Step::Line(l) => {
                let mut block_ended = false;
                if let Some(t) = l.as_timeline() {
                    let out = self.engine.step(EngineInput::Line(&t));
                    block_ended = out.in_block_before && !out.in_block_after;
                    self.in_block = out.in_block_after;
                }
                let actions = self.feeder.on_line(l);
                let acted = !actions.is_empty();
                for a in actions {
                    match a {
                        FeedAction::QueueState {
                            find_game_state,
                            deck,
                        } => {
                            let deck = deck.as_ref().and_then(deck_from_deckstring);
                            self.engine.step(EngineInput::QueueState {
                                find_game_state: &find_game_state,
                                deck: deck.as_ref(),
                            });
                        }
                        FeedAction::BindDeck(deck) => {
                            let deck = deck.as_ref().and_then(deck_from_deckstring);
                            self.engine.step(EngineInput::BindDeck(deck.as_ref()));
                        }
                        FeedAction::MatchInfo(p) => {
                            self.engine
                                .step(EngineInput::MatchInfo(&hs_engine::MatchInfo {
                                    local_id: i64::from(p.local_id),
                                    local_name: p.local_name,
                                    opponent_id: i64::from(p.opponent_id),
                                    opponent_name: p.opponent_name,
                                }));
                        }
                    }
                }
                ((block_ended || acted) && !self.in_block).then(|| self.publish())
            }
            Step::Input(ev) => {
                match ev {
                    wire::InputEvent::SettingsChanged { settings } => {
                        self.engine
                            .step(EngineInput::SettingsChanged(settings.into()));
                    }
                    wire::InputEvent::LinkOpponentDeck { cards } => {
                        let cards = cards.as_deref().map(wire_cards);
                        self.engine
                            .step(EngineInput::LinkOpponentDeck(cards.as_deref()));
                    }
                    wire::InputEvent::ManualDeckOverride { deck } => {
                        let spec = deck.as_ref().map(|d| DeckSpec {
                            player_class: Box::from(d.player_class.as_str()),
                            cards: wire_cards(&d.cards),
                            sideboards: d
                                .sideboards
                                .iter()
                                .map(|s| DeckSideboard {
                                    owner: EntityCardRef::from_log(&s.owner_card_id),
                                    cards: wire_cards(&s.cards),
                                })
                                .collect(),
                        });
                        self.engine.step(EngineInput::BindDeck(spec.as_ref()));
                    }
                    // 悬停、窗口、进程状态、Mirror 旁注只给前端用，不进引擎。
                    wire::InputEvent::Hover { .. }
                    | wire::InputEvent::WindowGeometry { .. }
                    | wire::InputEvent::HearthstoneProcessState { .. }
                    | wire::InputEvent::OptionalMirrorHint { .. } => {}
                }
                (!self.in_block).then(|| self.publish())
            }
        }
    }
}

/// 第 `i` 条模拟的非日志输入（悬停、设置变更、窗口、进程、链接对手卡组、Mirror 旁注轮着来）。
fn synthetic_input(i: usize) -> wire::InputEvent {
    let flip = i.is_multiple_of(2);
    match i % 7 {
        0 => wire::InputEvent::Hover {
            target: wire::HoverTarget::Card {
                card_idx: u32::try_from(i).unwrap(),
            },
        },
        1 => wire::InputEvent::SettingsChanged {
            settings: wire::TrackerSettings {
                group_cards_by_zone: flip,
                show_player_get: !flip,
                show_opponent_created: true,
                highlight_discarded: flip,
                remove_cards_from_deck: true,
                highlight_cards_in_hand: !flip,
                clear_trackers_end: false,
            },
        },
        2 => wire::InputEvent::WindowGeometry {
            x: 10.5,
            y: 20.0,
            width: 1280.0,
            height: 800.0,
            scale: 2.0,
        },
        3 => wire::InputEvent::HearthstoneProcessState {
            running: true,
            frontmost: flip,
        },
        4 => wire::InputEvent::LinkOpponentDeck {
            cards: flip.then(|| {
                vec![
                    wire::DeckCard {
                        card_id: "CORE_CS2_029".to_owned(),
                        count: 2,
                    },
                    wire::DeckCard {
                        card_id: "CORE_EX1_011".to_owned(),
                        count: 1,
                    },
                ]
            }),
        },
        5 => wire::InputEvent::Hover {
            target: wire::HoverTarget::None,
        },
        _ => wire::InputEvent::OptionalMirrorHint {
            key: "提示".to_owned(),
            value: format!("{i}"),
        },
    }
}

/// 把若干批归并行与模拟输入交错成喂入序列（每 `every` 行插一条输入），同时录进 `.hsrec`。
fn interleave_and_record<'a>(
    batches: &'a [SessionBatch],
    merged: &'a [Vec<SessionLine<'a>>],
    every: usize,
    skip_lines: usize,
    writer: &mut HsRecWriter,
) -> Vec<Step<'a>> {
    let mut steps = Vec::new();
    let mut n = 0usize;
    for (batch, lines) in batches.iter().zip(merged) {
        for l in lines {
            n += 1;
            if n <= skip_lines {
                continue;
            }
            writer.push_session_line(batch, l).expect("行属于本批");
            steps.push(Step::Line(*l));
            if n.is_multiple_of(every) {
                let ev = synthetic_input(n / every);
                writer.push_input(&ev);
                steps.push(Step::Input(ev));
            }
        }
    }
    steps
}

/// 两台引擎同步推进，逐帧逐字节比；返回 `(帧数, 帧字节总数)`。
fn lockstep(direct: &[Step<'_>], replayed: &[Step<'_>], name: Option<String>) -> (usize, usize) {
    assert_eq!(direct.len(), replayed.len(), "还原的步数不同");
    let mut a = Live::new(name.clone());
    let mut b = Live::new(name);
    let (mut frames, mut bytes) = (0usize, 0usize);
    for (i, (x, y)) in direct.iter().zip(replayed).enumerate() {
        assert_eq!(x, y, "第 {i} 步还原得不一样");
        let fa = a.step(x);
        let fb = b.step(y);
        assert_eq!(fa.is_some(), fb.is_some(), "第 {i} 步一边发帧一边没发");
        if let (Some(fa), Some(fb)) = (fa, fb) {
            assert!(fa == fb, "第 {i} 步的帧字节不同");
            frames += 1;
            bytes += fa.len();
        }
    }
    (frames, bytes)
}

fn replayed_steps<'a>(rec: &'a hs_io::HsRec<'a>) -> Vec<Step<'a>> {
    rec.records
        .iter()
        .map(|r| match r {
            HsRecRecord::Line(l) => Step::Line(*l),
            HsRecRecord::Input(e) => Step::Input(e.clone()),
        })
        .collect()
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../HSTrackerTests/Fixtures/LoadingScreenEquivalence")
        .join(name)
}

const DECKS: &str = "I 17:00:00.0000000 Finding Game With Deck:\n\
I 17:00:00.0000000 ### 测试卡组\n\
I 17:00:00.0000000 AAEA\n";
const GAME_NET: &str = "I 17:00:01.0000000 GameMgr.ChangeFindGameState() - state: CLIENT_STARTED, previous state: INVALID\n\
I 17:03:30.0000000 GameMgr.ChangeFindGameState() - state: SERVER_GAME_STARTED, previous state: SERVER_GAME_CONNECTING\n\
I 17:03:31.0000000 GameMgr.ChangeFindGameState() - state: INVALID, previous state: SERVER_GAME_STARTED\n";

/// 仓库 fixture（练习局 Power + LoadingScreen，外加手写的 Decks / GameNet 行）按变长块追加进临时
/// 会话目录、分批续读；喂入序列录成 `.hsrec`、原子写盘、读回，与直接喂逐行逐帧一致。
#[test]
fn fixture_session_hsrec_replay_is_byte_identical() {
    let t = TempDir::new("fixture");
    let dir_name = "Hearthstone_2026_12_05_16_59_00";
    let dir = t.0.join(dir_name);
    fs::create_dir_all(&dir).unwrap();
    let power = fs::read(fixture("2026-12-05-practice-Power.log")).unwrap();
    let ls = fs::read(fixture("2026-12-05-practice-LoadingScreen.log")).unwrap();

    let mut tail = SessionTailer::new(&dir);
    let mut batches = Vec::new();
    append(&dir.join("Decks.log"), DECKS.as_bytes());
    append(&dir.join("GameNetLogger.log"), GAME_NET.as_bytes());
    batches.push(tail.poll().unwrap());
    // 两份文件交替按变长块追加（切在行中间）。
    let (mut pp, mut lp) = (0usize, 0usize);
    let mut seed = 0x2545_f491_u32;
    while pp < power.len() || lp < ls.len() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let n = 1 + seed as usize % 9_000;
        let end = (pp + n).min(power.len());
        append(&dir.join("Power.log"), &power[pp..end]);
        pp = end;
        let end = (lp + n / 40 + 1).min(ls.len());
        append(&dir.join("LoadingScreen.log"), &ls[lp..end]);
        lp = end;
        batches.push(tail.poll().unwrap());
    }
    let merged: Vec<Vec<SessionLine<'_>>> = batches
        .iter()
        .map(|b| {
            let (lines, errs) = b.merged();
            assert!(errs.is_empty());
            lines
        })
        .collect();

    let mut w = HsRecWriter::new(&HsRecHeader::new(dir_name, hs_carddb::db().build()));
    let direct = interleave_and_record(&batches, &merged, 97, 0, &mut w);
    let records = w.records();
    let bytes = w.finish();

    let stamp = LocalStamp::from_session_dir_name(dir_name).unwrap();
    let path = hsrec_path(&t.0.join("corpus"), stamp, &format!("{dir_name}__g01"));
    write_atomic(&path, &bytes).unwrap();
    assert!(path.ends_with("2026-12/Hearthstone_2026_12_05_16_59_00__g01.hsrec"));
    let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(leftovers.len(), 1, "原子写盘留下了临时文件：{leftovers:?}");
    let on_disk = fs::read(&path).unwrap();
    assert_eq!(on_disk, bytes);

    let rec = read_hsrec(&on_disk).expect(".hsrec 合法");
    assert_eq!(
        rec.header,
        HsRecHeader::new(dir_name, hs_carddb::db().build())
    );
    assert_eq!(rec.records.len() as u64, records);
    let replayed = replayed_steps(&rec);
    let kinds: std::collections::BTreeSet<_> = replayed
        .iter()
        .filter_map(|s| match s {
            Step::Line(l) => Some(l.at().source.file_name()),
            Step::Input(_) => None,
        })
        .collect();
    assert_eq!(kinds.len(), 4, "4 份日志都要录到：{kinds:?}");
    let (frames, frame_bytes) = lockstep(&direct, &replayed, None);
    assert!(frames >= 40, "帧太少：{frames}");
    eprintln!(
        "fixture：{} 步、{frames} 帧 {frame_bytes} 字节逐字节一致；.hsrec {} 字节",
        direct.len(),
        bytes.len()
    );

    // 截断、坏字节一律报错不 panic（逐字节截断在单测里做过，这里抽样大文件）。
    for n in (0..on_disk.len()).step_by(997) {
        assert!(read_hsrec(&on_disk[..n]).is_err());
    }
    for i in (0..on_disk.len()).step_by(1_009) {
        let mut b = on_disk.clone();
        b[i] ^= 0x5A;
        assert!(read_hsrec(&b).is_err(), "第 {i} 字节改坏后应报错");
    }
}

fn gm7_raw_sessions() -> Vec<PathBuf> {
    let root = std::env::var_os("HSTRACKER_GM7_ROOT")
        .map_or_else(|| PathBuf::from("/Volumes/GM7"), PathBuf::from);
    let raw = root.join("hstracker-corpus/raw");
    let mut dirs: Vec<PathBuf> = fs::read_dir(&raw)
        .unwrap_or_else(|e| panic!("全量档要求 GM7 在线：读不到 {}：{e}", raw.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty());
    dirs
}

/// 全量档：GM7 全部原始会话整段录制回放，以及从会话中段（第二局入口 `Gameplay.Start` 起；没有第二局时
/// 从一半处起）开始录的一段，两边各用全新引擎，逐行逐帧逐字节一致。
#[test]
#[ignore = "全量档：读 GM7 全部会话"]
fn gm7_sessions_hsrec_replay_is_byte_identical() {
    // 不给我方名字：双方都具名的对局不出 MatchInfo，两边一样（MatchInfo 的推断由连续会话重放覆盖）。
    let name: Option<String> = None;
    let (mut total_steps, mut total_frames) = (0usize, 0usize);
    for dir in gm7_raw_sessions() {
        let dir_name = dir.file_name().unwrap().to_str().unwrap().to_owned();
        let mut tail = SessionTailer::new(&dir);
        let batches = vec![tail.poll().unwrap()];
        let merged: Vec<Vec<SessionLine<'_>>> = batches
            .iter()
            .map(|b| {
                let (lines, errs) = b.merged();
                assert!(errs.is_empty(), "{dir_name}：{errs:?}");
                lines
            })
            .collect();
        let starts: Vec<usize> = merged[0]
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                matches!(l, SessionLine::LoadingScreen(_))
                    && l.content().starts_with("Gameplay.Start")
            })
            .map(|(i, _)| i)
            .collect();
        let mid = starts.get(1).copied().unwrap_or(merged[0].len() / 2);
        for skip in [0, mid] {
            let mut w = HsRecWriter::new(&HsRecHeader::new(&dir_name, hs_carddb::db().build()));
            let direct = interleave_and_record(&batches, &merged, 501, skip, &mut w);
            let bytes = w.finish();
            let rec = read_hsrec(&bytes).unwrap_or_else(|e| panic!("{dir_name}：{e}"));
            let replayed = replayed_steps(&rec);
            let (frames, _) = lockstep(&direct, &replayed, name.clone());
            eprintln!(
                "{dir_name}（从第 {skip} 行起）：{} 步、{frames} 帧一致，.hsrec {} 字节",
                direct.len(),
                bytes.len()
            );
            total_steps += direct.len();
            total_frames += frames;
        }
    }
    eprintln!("GM7 .hsrec 回放：共 {total_steps} 步、{total_frames} 帧逐字节一致");
}
