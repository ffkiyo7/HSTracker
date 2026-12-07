//! hs-log 集成测试的公共部分：fixture 清单、GM7 会话、按 Python 基准同一格式输出保留行。

#![allow(dead_code, unreachable_pub)]

#[path = "../../../hs-carddb-data/build_support/sha256.rs"]
mod sha256;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use hs_log::{
    GameNetEvent, LexStats, Line, LoadingScreenEvent, PowerEvent, SessionClock, TimelineLine,
    lex_decks, lex_game_net, lex_loading_screen, lex_power, merge_timeline,
};
use hs_model::LogTime;

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn gm7_root() -> PathBuf {
    std::env::var_os("HSTRACKER_GM7_ROOT")
        .map_or_else(|| PathBuf::from("/Volumes/GM7"), PathBuf::from)
}

/// GM7 `raw/` 全部会话目录（按名字排序）。全量档：缺失直接失败。
pub fn gm7_sessions() -> Vec<PathBuf> {
    let raw = gm7_root().join("hstracker-corpus/raw");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&raw)
        .unwrap_or_else(|e| panic!("全量档要求 GM7 在线：读不到 {}：{e}", raw.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "{} 下没有会话目录", raw.display());
    dirs
}

/// `HSTrackerTests/Fixtures/oracle-inputs.json` 里的 fixture：`(名字, Power.log 路径, 卡组 json 路径)`。
pub fn fixtures() -> Vec<(String, PathBuf, PathBuf)> {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join("HSTrackerTests/Fixtures/oracle-inputs.json"))
        .expect("读 oracle-inputs.json");
    let v: serde_json::Value =
        serde_json::from_str(&text).expect("oracle-inputs.json 不是合法 JSON");
    v["fixtures"]
        .as_array()
        .expect("fixtures 数组")
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap().to_owned(),
                root.join(f["power"].as_str().unwrap()),
                root.join(f["deck"].as_str().unwrap()),
            )
        })
        .collect()
}

/// 一条保留行：文件名、行号、时间。
pub type Row = (&'static str, u32, LogTime);

pub fn fmt_rows(rows: &[Row]) -> String {
    let mut s = String::with_capacity(rows.len() * 32);
    for (name, line_no, t) in rows {
        let _ = writeln!(
            s,
            "{name}\t{line_no}\t{}\t{}\t{}",
            t.day_offset,
            t.secs_of_day(),
            t.frac_100ns()
        );
    }
    s
}

pub fn sha256_hex(s: &str) -> String {
    sha256::hex_digest(s.as_bytes())
}

/// 一个文件的词法汇总。
#[derive(Debug, Default, Clone)]
pub struct FileReport {
    pub stats: LexStats,
    pub unknown: Vec<(u32, String)>,
    /// `LogTime` 比上一行早的行号。
    pub backwards: Vec<u32>,
}

impl FileReport {
    fn check<E>(&mut self, line: &Line<'_, E>, prev: &mut Option<LogTime>) {
        if let Some(p) = *prev
            && line.time < p
        {
            self.backwards.push(line.at.line_no);
        }
        *prev = Some(line.time);
    }
}

fn row<E>(l: &Line<'_, E>) -> Row {
    (l.at.source.file_name(), l.at.line_no, l.time)
}

/// 词法一个 `Power.log`：保留行、汇总。
pub fn power_rows<'a>(
    bytes: &'a [u8],
    clock: &SessionClock,
) -> (Vec<Line<'a, PowerEvent<'a>>>, FileReport) {
    let mut rep = FileReport::default();
    let mut prev = None;
    let mut lx = lex_power(bytes, clock);
    let mut out = Vec::new();
    for item in lx.by_ref() {
        let line = item.unwrap_or_else(|e| panic!("{e}"));
        if let PowerEvent::Unknown(c) = line.event {
            rep.unknown.push((line.at.line_no, c.to_owned()));
        }
        rep.check(&line, &mut prev);
        out.push(line);
    }
    rep.stats = lx.stats();
    (out, rep)
}

/// 会话目录的全部保留行（同 Python 基准 `session` 模式的顺序）与各文件汇总。
pub struct Session {
    pub power: Vec<u8>,
    pub loading: Vec<u8>,
    pub decks: Vec<u8>,
    pub game_net: Vec<u8>,
    pub clock: SessionClock,
}

impl Session {
    pub fn load(dir: &Path) -> Self {
        let read = |n: &str| std::fs::read(dir.join(n)).unwrap_or_default();
        let name = dir.file_name().unwrap().to_str().unwrap();
        let (_, clock) = SessionClock::from_session_dir(name).expect("会话目录名");
        Self {
            power: read("Power.log"),
            loading: read("LoadingScreen.log"),
            decks: read("Decks.log"),
            game_net: read("GameNetLogger.log"),
            clock,
        }
    }

    /// `(保留行, [(文件名, 汇总)], 归并后的时间是否单调)`。
    pub fn rows(&self) -> (Vec<Row>, Vec<(&'static str, FileReport)>, Vec<u32>) {
        let (power, prep) = power_rows(&self.power, &self.clock);
        let mut lrep = FileReport::default();
        let mut prev = None;
        let mut lx = lex_loading_screen(&self.loading, &self.clock);
        let mut loading = Vec::new();
        for item in lx.by_ref() {
            let line = item.unwrap_or_else(|e| panic!("{e}"));
            if let LoadingScreenEvent::Unknown(c) = line.event {
                lrep.unknown.push((line.at.line_no, c.to_owned()));
            }
            lrep.check(&line, &mut prev);
            loading.push(line);
        }
        lrep.stats = lx.stats();

        let mut rows = Vec::new();
        let mut merged_backwards = Vec::new();
        let mut last: Option<LogTime> = None;
        for l in merge_timeline(power, loading) {
            if let Some(p) = last
                && l.time() < p
            {
                merged_backwards.push(l.at().line_no);
            }
            last = Some(l.time());
            rows.push(match &l {
                TimelineLine::Power(l) => row(l),
                TimelineLine::LoadingScreen(l) => row(l),
            });
        }

        let mut drep = FileReport::default();
        let mut prev = None;
        let mut lx = lex_decks(&self.decks, &self.clock);
        for item in lx.by_ref() {
            let line = item.unwrap_or_else(|e| panic!("{e}"));
            drep.check(&line, &mut prev);
            rows.push(row(&line));
        }
        drep.stats = lx.stats();

        let mut grep = FileReport::default();
        let mut prev = None;
        let mut lx = lex_game_net(&self.game_net, &self.clock);
        for item in lx.by_ref() {
            let line = item.unwrap_or_else(|e| panic!("{e}"));
            if let GameNetEvent::Unknown(c) = line.event {
                grep.unknown.push((line.at.line_no, c.to_owned()));
            }
            grep.check(&line, &mut prev);
            rows.push(row(&line));
        }
        grep.stats = lx.stats();

        (
            rows,
            vec![
                ("Power.log", prep),
                ("LoadingScreen.log", lrep),
                ("Decks.log", drep),
                ("GameNetLogger.log", grep),
            ],
            merged_backwards,
        )
    }
}

/// 跑 Python 基准（`/usr/bin/python3 -I`），返回标准输出。
pub fn python_baseline(args: &[&str]) -> String {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tools/filter_baseline.py");
    let out = Command::new("python3")
        .arg("-I")
        .arg(&script)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("运行 python3 失败：{e}"));
    assert!(
        out.status.success(),
        "Python 基准失败：{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("Python 输出不是 UTF-8")
}

/// 两份逐行输出比较，失败时给出第一处不同。
pub fn assert_same_lines(what: &str, rust: &str, python: &str) {
    if rust == python {
        return;
    }
    let (r, p): (Vec<_>, Vec<_>) = (rust.lines().collect(), python.lines().collect());
    let first = r
        .iter()
        .zip(&p)
        .position(|(a, b)| a != b)
        .unwrap_or(r.len().min(p.len()));
    panic!(
        "{what}：Rust 与 Python 基准不一致（Rust {} 行 / Python {} 行），第 {} 条起不同：\n  Rust:   {:?}\n  Python: {:?}",
        r.len(),
        p.len(),
        first + 1,
        r.get(first),
        p.get(first)
    );
}
