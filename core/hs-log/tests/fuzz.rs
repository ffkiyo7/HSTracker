//! 自制 fuzz（不引入 fuzz 框架）：xorshift 随机，从真实行出发做截断、插入非法 UTF-8 / 随机字节 /
//! 关键片段、删除、复制，喂给四种词法器与 deckstring 解码。断言：绝不 panic；计数自洽
//! （`kept + filtered == raw_lines`、产出条数 == `kept`、UTF-8 错误条数 == `invalid_utf8`）；
//! `day_offset` 不减。
//!
//! 快档 2,000 次；全量档（`#[ignore]`）100,000 次。

mod support;

use hs_log::deckstring::decode;
use hs_log::{LexStats, SessionClock, lex_decks, lex_game_net, lex_loading_screen, lex_power};
use support::{fixtures, repo_root};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % (n.max(1) as u64)).unwrap()
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

const LOADING: &[&str] = &[
    "D 20:41:24.2119660 LoadingScreen.OnSceneLoaded() - prevMode=STARTUP currMode=LOGIN",
    "D 20:41:24.2119660 LoadingScreen.OnSceneLoaded() - END - INVALID != Phase.WAITING_FOR_SCENE_LOAD",
    "D 20:41:42.3410980 LoadingScreen.OnScenePreUnload() - prevMode=LOGIN nextMode=HUB m_phase=INVALID",
    "D 20:45:42.3410980 MulliganManager.HandleGameStart() - IsPastBeginPhase()=False",
    "D 20:45:42.3410980 Gameplay.Start()",
    "D 23:59:59.9999999 Gameplay.OnDestroy() - x",
];

const DECKS: &[&str] = &[
    "I 20:59:35.9679920 Finding Game With Deck:",
    "I 20:59:35.9679920 ### 奇迹",
    "I 20:59:35.9679920 # Deck ID: 9602288566",
    "I 20:59:35.9679920 AAEBAbCaBgqCtAK9gAS/9wXJgAbungagswaQgwfBlwel2AeI2QcK7QL1uwLn3QPz3QP3nwS3swTBoQXfwwWtpwbD+AcAAA==",
    "I 20:59:31.1237260 Finished Editing Deck:",
];

const GAME_NET: &[&str] = &[
    "I 20:45:03.8832010 GameMgr.ChangeFindGameState() - state: CLIENT_STARTED, previous state: INVALID",
    "I 20:45:05.3493770 GameMgr.ChangeFindGameState() - state: SERVER_GAME_CONNECTING, previous state: BNET_QUEUE_DELAYED",
    "I 20:45:05.3493770 GameMgr.ChangeFindGameState() - state:",
];

const TOKENS: &[&[u8]] = &[
    b" ",
    b"=",
    b"[",
    b"]",
    b"\r",
    b"\n",
    b"-",
    b"+",
    b"0",
    b"9",
    b".",
    b":",
    b"\xFF",
    b"\xC3",
    b"\xE4\xB8",
    b"\xF0\x9F\x98",
    b"\xC3\xA9",
    b"\xCC\x81",
    b"[entityName=",
    b" id=",
    b" zone=",
    b" zonePos=",
    b" cardId=",
    b" player=",
    b"]",
    b" tag=",
    b" value=",
    b"Entity=",
    b"BLOCK_START",
    b"BLOCK_END",
    b"TAG_CHANGE",
    b"FULL_ENTITY - Creating",
    b"SHOW_ENTITY - Updating",
    b"META_DATA - Meta=",
    b"Info[",
    b"Source=",
    b"Targets[",
    b"PlayerID=",
    b"PlayerName=",
    b"GameState.",
    b"PowerTaskList.DebugPrintPower() - ",
    b"D ",
    b"I ",
    b"99999999999999999999",
    b"-9223372036854775808",
    b"4294967296",
    b"Finding Game With Deck:",
    b"### ",
    b"AAEBA",
    b"GameMgr.ChangeFindGameState() - ",
    b"LoadingScreen.OnSceneLoaded() - ",
];

fn mutate(rng: &mut Rng, buf: &mut Vec<u8>) {
    for _ in 0..rng.below(8) {
        let len = buf.len();
        match rng.below(7) {
            0 => buf.truncate(rng.below(len + 1)),
            1 => {
                let at = rng.below(len + 1);
                let b = u8::try_from(rng.next() & 0xFF).unwrap();
                buf.insert(at, b);
            }
            2 if len > 0 => {
                let at = rng.below(len);
                buf[at] = u8::try_from(rng.next() & 0xFF).unwrap();
            }
            3 if len > 0 => {
                let a = rng.below(len);
                let b = (a + rng.below(16)).min(len);
                buf.drain(a..b);
            }
            4 if len > 0 => {
                let a = rng.below(len);
                let b = (a + rng.below(64)).min(len);
                let at = rng.below(len + 1);
                let piece = buf[a..b].to_vec();
                buf.splice(at..at, piece);
            }
            _ => {
                let at = rng.below(len + 1);
                let t = rng.pick(TOKENS);
                buf.splice(at..at, t.iter().copied());
            }
        }
    }
}

fn input(rng: &mut Rng, seeds: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..1 + rng.below(40) {
        let mut line = rng.pick(seeds).to_vec();
        if rng.below(3) == 0 {
            mutate(rng, &mut line);
        }
        out.extend_from_slice(&line);
        out.push(if rng.below(20) == 0 { b'\r' } else { b'\n' });
    }
    if rng.below(2) == 0 {
        mutate(rng, &mut out);
    }
    out
}

/// 消费整个词法器并检查计数（宏：四种语法的事件类型不同）。
macro_rules! drain {
    ($lx:expr) => {{
        let mut lx = $lx;
        let (mut ok, mut err, mut last_day) = (0u32, 0u32, 0u16);
        for item in lx.by_ref() {
            match item {
                Ok(l) => {
                    assert!(l.time.day_offset >= last_day, "day_offset 倒退");
                    last_day = l.time.day_offset;
                    ok += 1;
                }
                Err(_) => err += 1,
            }
        }
        let st: LexStats = lx.stats();
        assert_eq!(st.kept + st.filtered, st.raw_lines, "{st:?}");
        assert_eq!(ok + err, st.kept, "{st:?}");
        assert_eq!(err, st.invalid_utf8, "{st:?}");
    }};
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in bytes.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= c.len() {
                s.push(char::from(
                    A[usize::try_from((n >> (18 - 6 * i)) & 63).unwrap()],
                ));
            } else {
                s.push('=');
            }
        }
    }
    s
}

fn run(iterations: u32, seed: u64) {
    let power_src = std::fs::read(repo_root().join(&fixtures()[0].1)).expect("读 fixture");
    let power_lines: Vec<&[u8]> = power_src
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    let loading: Vec<&[u8]> = LOADING.iter().map(|s| s.as_bytes()).collect();
    let decks: Vec<&[u8]> = DECKS.iter().map(|s| s.as_bytes()).collect();
    let game_net: Vec<&[u8]> = GAME_NET.iter().map(|s| s.as_bytes()).collect();
    let deck_seed = DECKS[3].split(' ').nth(2).unwrap();
    let mut rng = Rng(seed);
    let clocks = [
        SessionClock::without_start(),
        SessionClock {
            session_start_secs: Some(23 * 3600),
        },
    ];

    for _ in 0..iterations {
        let clock = rng.pick(&clocks);
        match rng.below(5) {
            0 | 1 => {
                let b = input(&mut rng, &power_lines);
                drain!(lex_power(&b, clock));
            }
            2 => {
                let b = input(&mut rng, &loading);
                drain!(lex_loading_screen(&b, clock));
            }
            3 => {
                let b = input(&mut rng, &decks);
                drain!(lex_decks(&b, clock));
            }
            _ => {
                let b = input(&mut rng, &game_net);
                drain!(lex_game_net(&b, clock));
            }
        }
        // deckstring：变异真实串、随机字节的 base64、以合法头开头的随机 varint 流
        let mut ds = deck_seed.as_bytes().to_vec();
        mutate(&mut rng, &mut ds);
        let _ = decode(&String::from_utf8_lossy(&ds));
        let mut raw: Vec<u8> = vec![0, 1, u8::try_from(rng.below(4)).unwrap()];
        for _ in 0..rng.below(48) {
            raw.push(u8::try_from(rng.next() & 0xFF).unwrap());
        }
        let _ = decode(&base64(&raw));
    }
}

#[test]
fn fuzz_smoke_2000() {
    run(2_000, 0x5EED_0001);
}

#[test]
#[ignore = "全量档：10 万次，由 scripts/test.sh 执行"]
fn fuzz_100k() {
    run(100_000, 0x5EED_0002);
}

#[test]
fn base64_helper_round_trips_header() {
    // 自检：真实 deckstring 的前 3 字节是 `00 01 01`（保留位、版本 1、格式）
    assert_eq!(&base64(&[0, 1, 1])[..4], "AAEB");
}
