//! 词法统计：`scripts/build-rust.sh lex-stats [会话目录 | Power.log ...]`
//!
//! 不带参数时扫 GM7 `hstracker-corpus/raw/` 全部会话与仓库 15 份 fixture。打印每类事件条数、
//! 过滤行占比、全部 `Unknown` 行、`LogTime` 倒退次数（单文件内与 Power + LoadingScreen 归并后）。
//! 有 `Unknown`、倒退、UTF-8 错误或时钟异常时退出 1。

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hs_log::{
    LexStats, LoadingScreenEvent, PowerEvent, SessionClock, TimelineLine, lex_decks, lex_game_net,
    lex_loading_screen, lex_power, merge_timeline,
};
use hs_model::LogTime;

/// `Debug` 输出里打头的变体名。
fn variant(d: &impl Debug) -> String {
    let s = format!("{d:?}");
    let end = s
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(s.len());
    s[..end].to_owned()
}

fn power_kind(e: &PowerEvent<'_>) -> String {
    match e {
        PowerEvent::Print(src, p) => format!("Print.{src:?}.{}", variant(p)),
        PowerEvent::GameInfo(g) => format!("GameInfo.{}", variant(g)),
        PowerEvent::Choice(c) => format!("Choice.{}", variant(c)),
        PowerEvent::Options(o) => format!("Options.{}", variant(o)),
        PowerEvent::Spectator(s) => format!("Spectator.{s:?}"),
        other => variant(other),
    }
}

#[derive(Default)]
struct Totals {
    files: u32,
    stats: BTreeMap<&'static str, LexStats>,
    kinds: BTreeMap<String, u64>,
    unknown: Vec<String>,
    backwards: Vec<String>,
}

impl Totals {
    fn add_stats(&mut self, file: &'static str, s: LexStats) {
        let t = self.stats.entry(file).or_default();
        t.raw_lines += s.raw_lines;
        t.kept += s.kept;
        t.filtered += s.filtered;
        t.invalid_utf8 += s.invalid_utf8;
        t.bad_clock += s.bad_clock;
        t.odd_fraction += s.odd_fraction;
    }
}

/// 逐行检查倒退。
struct Mono(Option<LogTime>, u32);

impl Mono {
    fn see(&mut self, t: LogTime) {
        if self.0.is_some_and(|p| t < p) {
            self.1 += 1;
        }
        self.0 = Some(t);
    }
}

fn scan(
    label: &str,
    power: &[u8],
    loading: Option<&[u8]>,
    decks: &[u8],
    game_net: &[u8],
    clock: &SessionClock,
    t: &mut Totals,
) {
    t.files += 1;
    let mut lines = Vec::new();
    let mut mono = Mono(None, 0);
    let mut lx = lex_power(power, clock);
    for item in lx.by_ref() {
        match item {
            Ok(l) => {
                mono.see(l.time);
                if let PowerEvent::Unknown(c) = l.event {
                    t.unknown
                        .push(format!("{label}/Power.log:{}  {c}", l.at.line_no));
                }
                *t.kinds
                    .entry(format!("Power.{}", power_kind(&l.event)))
                    .or_default() += 1;
                lines.push(l);
            }
            Err(e) => t.unknown.push(format!("{label}: {e}")),
        }
    }
    t.add_stats("Power.log", lx.stats());
    if mono.1 > 0 {
        t.backwards
            .push(format!("{label}/Power.log：{} 次", mono.1));
    }

    let Some(loading) = loading else { return };
    let mut ls = Vec::new();
    let mut mono = Mono(None, 0);
    let mut lx = lex_loading_screen(loading, clock);
    for item in lx.by_ref() {
        match item {
            Ok(l) => {
                mono.see(l.time);
                if let LoadingScreenEvent::Unknown(c) = l.event {
                    t.unknown
                        .push(format!("{label}/LoadingScreen.log:{}  {c}", l.at.line_no));
                }
                *t.kinds
                    .entry(format!("LoadingScreen.{}", variant(&l.event)))
                    .or_default() += 1;
                ls.push(l);
            }
            Err(e) => t.unknown.push(format!("{label}: {e}")),
        }
    }
    t.add_stats("LoadingScreen.log", lx.stats());
    if mono.1 > 0 {
        t.backwards
            .push(format!("{label}/LoadingScreen.log：{} 次", mono.1));
    }

    let mut mono = Mono(None, 0);
    for l in merge_timeline(lines, ls) {
        mono.see(match &l {
            TimelineLine::Power(l) => l.time,
            TimelineLine::LoadingScreen(l) => l.time,
        });
    }
    if mono.1 > 0 {
        t.backwards
            .push(format!("{label}（归并后）：{} 次", mono.1));
    }

    let mut mono = Mono(None, 0);
    let mut lx = lex_decks(decks, clock);
    for item in lx.by_ref() {
        match item {
            Ok(l) => {
                mono.see(l.time);
                *t.kinds
                    .entry(format!("Decks.{}", variant(&l.event)))
                    .or_default() += 1;
            }
            Err(e) => t.unknown.push(format!("{label}: {e}")),
        }
    }
    t.add_stats("Decks.log", lx.stats());
    if mono.1 > 0 {
        t.backwards
            .push(format!("{label}/Decks.log：{} 次", mono.1));
    }

    let mut mono = Mono(None, 0);
    let mut lx = lex_game_net(game_net, clock);
    for item in lx.by_ref() {
        match item {
            Ok(l) => {
                mono.see(l.time);
                if let hs_log::GameNetEvent::Unknown(c) = l.event {
                    t.unknown
                        .push(format!("{label}/GameNetLogger.log:{}  {c}", l.at.line_no));
                }
                *t.kinds
                    .entry(format!("GameNet.{}", variant(&l.event)))
                    .or_default() += 1;
            }
            Err(e) => t.unknown.push(format!("{label}: {e}")),
        }
    }
    t.add_stats("GameNetLogger.log", lx.stats());
    if mono.1 > 0 {
        t.backwards
            .push(format!("{label}/GameNetLogger.log：{} 次", mono.1));
    }
}

fn scan_session(dir: &Path, t: &mut Totals) {
    let name = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let clock =
        SessionClock::from_session_dir(&name).map_or_else(SessionClock::without_start, |(_, c)| c);
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap_or_default();
    scan(
        &name,
        &read("Power.log"),
        Some(&read("LoadingScreen.log")),
        &read("Decks.log"),
        &read("GameNetLogger.log"),
        &clock,
        t,
    );
}

fn scan_power_file(path: &Path, t: &mut Totals) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("读 {}：{e}", path.display()));
    let label = path.to_string_lossy().into_owned();
    scan(
        &label,
        &bytes,
        None,
        &[],
        &[],
        &SessionClock::without_start(),
        t,
    );
}

fn default_inputs() -> Vec<PathBuf> {
    let gm7 = std::env::var_os("HSTRACKER_GM7_ROOT")
        .map_or_else(|| PathBuf::from("/Volumes/GM7"), PathBuf::from);
    let raw = gm7.join("hstracker-corpus/raw");
    let mut out: Vec<PathBuf> = match std::fs::read_dir(&raw) {
        Ok(rd) => rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect(),
        Err(e) => {
            eprintln!("⚠️  读不到 {}（{e}），只扫仓库 fixture", raw.display());
            Vec::new()
        }
    };
    out.sort();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(root.join("HSTrackerTests/Fixtures/oracle-inputs.json"))
        .expect("读 oracle-inputs.json");
    let v: serde_json::Value = serde_json::from_str(&text).expect("oracle-inputs.json");
    for f in v["fixtures"].as_array().expect("fixtures") {
        out.push(root.join(f["power"].as_str().expect("power")));
    }
    out
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let inputs = if args.is_empty() {
        default_inputs()
    } else {
        args
    };
    let mut t = Totals::default();
    let (mut sessions, mut fixtures) = (0, 0);
    for p in &inputs {
        if p.is_dir() {
            sessions += 1;
            scan_session(p, &mut t);
        } else {
            fixtures += 1;
            scan_power_file(p, &mut t);
        }
    }

    println!("输入：{sessions} 个会话目录、{fixtures} 个单独的 Power.log");
    println!(
        "\n文件                 原始行     保留行     过滤行   过滤占比  UTF-8错  时钟错  非7位小数"
    );
    for (file, s) in &t.stats {
        let ratio = if s.raw_lines == 0 {
            0.0
        } else {
            f64::from(s.filtered) * 100.0 / f64::from(s.raw_lines)
        };
        println!(
            "{file:<18} {:>9} {:>10} {:>10} {:>8.1}% {:>8} {:>7} {:>10}",
            s.raw_lines, s.kept, s.filtered, ratio, s.invalid_utf8, s.bad_clock, s.odd_fraction
        );
    }
    println!("\n事件类型（{} 种）：", t.kinds.len());
    for (k, n) in &t.kinds {
        println!("  {n:>9}  {k}");
    }
    println!("\nUnknown / 词法错误：{} 行", t.unknown.len());
    for u in &t.unknown {
        println!("  {u}");
    }
    println!("LogTime 倒退：{} 处", t.backwards.len());
    for b in &t.backwards {
        println!("  {b}");
    }
    let anomalies: u32 = t
        .stats
        .values()
        .map(|s| s.invalid_utf8 + s.bad_clock + s.odd_fraction)
        .sum();
    if t.unknown.is_empty() && t.backwards.is_empty() && anomalies == 0 {
        println!("\n结果：通过");
        ExitCode::SUCCESS
    } else {
        println!(
            "\n结果：不通过（Unknown {}、倒退 {}、行异常 {anomalies}）",
            t.unknown.len(),
            t.backwards.len()
        );
        ExitCode::FAILURE
    }
}
