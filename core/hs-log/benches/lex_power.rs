//! `Power.log` 词法耗时（T2-03 验收：28 MB ≤ 20 ms，release，热缓存，5 次中位数）。
//!
//! 口径：文件先整块读进内存，只计词法（逐行产出事件并消费）。先预热 1 次，再计时 5 次取中位数。
//!
//! 两种跑法：
//! - **验收**：`scripts/build-rust.sh bench lex-power [Power.log]`，脚本传 `--gate <路径>`（不给路径时
//!   传 GM7 上那份 28 MB 文件）。读不到文件退出 2，中位数 > 20 ms 退出 1。
//! - **随 `cargo bench` / `scripts/build-rust.sh bench` 一起跑**：没有 `--gate` 时只量 GM7 那份默认
//!   文件并打印结果，不做门槛判定（不让机器负载抖动误杀整个 `bench --workspace`）；默认文件不在则
//!   警告并退出 0。cargo 透传的位置参数一律当过滤词（不当文件路径）：给了过滤词且都不匹配
//!   `lex_power` 时直接跳过；其余未知参数忽略。

use std::hint::black_box;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use hs_log::{LexStats, PowerEvent, SessionClock, lex_power};

const NAME: &str = "lex_power";
const DEFAULT: &str = "hstracker-corpus/raw/Hearthstone_2026_12_03_23_55_37/Power.log";
const BUDGET: Duration = Duration::from_millis(20);
const RUNS: usize = 5;

struct Counts {
    events: u64,
    unknown: u64,
    errors: u64,
    stats: LexStats,
}

fn lex_once(bytes: &[u8], clock: &SessionClock) -> Counts {
    let mut c = Counts {
        events: 0,
        unknown: 0,
        errors: 0,
        stats: LexStats::default(),
    };
    let mut lexer = lex_power(bytes, clock);
    for item in lexer.by_ref() {
        match item {
            Ok(line) => {
                if matches!(line.event, PowerEvent::Unknown(_)) {
                    c.unknown += 1;
                }
                black_box(&line);
                c.events += 1;
            }
            Err(_) => c.errors += 1,
        }
    }
    c.stats = lexer.stats();
    c
}

/// `Ok(Some(路径))` 为验收模式，`Ok(None)` 为只报告；`Err(退出码)` 表示参数错误（2）或
/// 过滤词都不匹配本 bench、直接跳过（0）。
fn parse_args() -> Result<Option<PathBuf>, ExitCode> {
    let mut gate = None;
    let mut filters = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--gate" {
            let Some(p) = args.next() else {
                eprintln!("{NAME}：--gate 后面缺 Power.log 路径");
                return Err(ExitCode::from(2));
            };
            gate = Some(PathBuf::from(p));
        } else if !a.starts_with('-') {
            filters.push(a);
        }
    }
    if gate.is_none()
        && !filters.is_empty()
        && !filters
            .iter()
            .any(|f| NAME.contains(f.as_str()) || "lex-power".contains(f.as_str()))
    {
        return Err(ExitCode::SUCCESS);
    }
    Ok(gate)
}

fn main() -> ExitCode {
    let gate = match parse_args() {
        Ok(g) => g,
        Err(code) => return code,
    };
    let path = gate.clone().unwrap_or_else(|| {
        std::env::var_os("HSTRACKER_GM7_ROOT")
            .map_or_else(|| PathBuf::from("/Volumes/GM7"), PathBuf::from)
            .join(DEFAULT)
    });
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if gate.is_none() => {
            eprintln!(
                "{NAME}：⚠️  读不到默认语料 {}（{e}），跳过。",
                path.display()
            );
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{NAME}：读不到 {}：{e}", path.display());
            return ExitCode::from(2);
        }
    };
    let clock = path
        .parent()
        .and_then(|d| d.file_name())
        .and_then(|n| n.to_str())
        .and_then(SessionClock::from_session_dir)
        .map_or_else(SessionClock::without_start, |(_, c)| c);

    let c = lex_once(&bytes, &clock); // 预热
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            black_box(lex_once(black_box(&bytes), &clock).events);
            t.elapsed()
        })
        .collect();
    let shown: Vec<String> = times
        .iter()
        .map(|t| format!("{:.2}", t.as_secs_f64() * 1e3))
        .collect();
    times.sort();
    let median = times[RUNS / 2];
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count();
    let mb = bytes.len() as f64 / 1e6;
    println!("{NAME}：{}", path.display());
    println!(
        "  文件 {} 字节（{mb:.1} MB），{newlines} 个 \\n；LexStats.raw_lines {}（按 0x0A 切段，含末尾空段）",
        bytes.len(),
        c.stats.raw_lines
    );
    println!(
        "  通过过滤 {} 行（事件 {}），Unknown {}，UTF-8 错误 {}",
        c.stats.kept, c.events, c.unknown, c.errors
    );
    println!("  {RUNS} 次耗时（ms）：{}", shown.join(" / "));
    let verdict = match (&gate, median <= BUDGET) {
        (None, _) => "未判定（没有 --gate，只报告）",
        (Some(_), true) => "通过",
        (Some(_), false) => "未通过",
    };
    println!(
        "  中位数 {:.2} ms（{:.0} MB/s），门槛 {} ms：{verdict}",
        median.as_secs_f64() * 1e3,
        mb / median.as_secs_f64(),
        BUDGET.as_millis(),
    );
    if gate.is_some() && median > BUDGET {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
