//! `Power.log` 词法耗时（T2-03 验收：28 MB ≤ 20 ms，release，热缓存，5 次中位数）。
//!
//! 用法：`scripts/build-rust.sh bench lex-power [Power.log 路径]`。
//! 口径：文件先整块读进内存，只计词法（逐行产出事件并消费）。先预热 1 次，再计时 5 次取中位数。
//! 不给路径时用 GM7 上那份 28 MB 文件；文件不在则警告并退出 0（不让 `bench --workspace` 因缺语料失败）。

use std::hint::black_box;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use hs_log::{PowerEvent, SessionClock, lex_power};

const DEFAULT: &str = "hstracker-corpus/raw/Hearthstone_2026_12_03_23_55_37/Power.log";
const BUDGET: Duration = Duration::from_millis(20);
const RUNS: usize = 5;

fn lex_once(bytes: &[u8], clock: &SessionClock) -> (u64, u64, u64) {
    let mut events = 0u64;
    let mut unknown = 0u64;
    let mut errors = 0u64;
    for item in lex_power(bytes, clock) {
        match item {
            Ok(line) => {
                if matches!(line.event, PowerEvent::Unknown(_)) {
                    unknown += 1;
                }
                black_box(&line);
                events += 1;
            }
            Err(_) => errors += 1,
        }
    }
    (events, unknown, errors)
}

fn main() -> ExitCode {
    let explicit = std::env::args().skip(1).find(|a| !a.starts_with("--"));
    let path = match &explicit {
        Some(p) => PathBuf::from(p),
        None => {
            let gm7 = std::env::var_os("HSTRACKER_GM7_ROOT")
                .map_or_else(|| PathBuf::from("/Volumes/GM7"), PathBuf::from);
            gm7.join(DEFAULT)
        }
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if explicit.is_none() => {
            eprintln!(
                "lex_power：⚠️  读不到默认语料 {}（{e}），跳过。",
                path.display()
            );
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("lex_power：读不到 {}：{e}", path.display());
            return ExitCode::from(2);
        }
    };
    let clock = path
        .parent()
        .and_then(|d| d.file_name())
        .and_then(|n| n.to_str())
        .and_then(SessionClock::from_session_dir)
        .map_or_else(SessionClock::without_start, |(_, c)| c);

    let (events, unknown, errors) = lex_once(&bytes, &clock); // 预热
    let mut times: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            black_box(lex_once(black_box(&bytes), &clock));
            t.elapsed()
        })
        .collect();
    let shown: Vec<String> = times
        .iter()
        .map(|t| format!("{:.2}", t.as_secs_f64() * 1e3))
        .collect();
    times.sort();
    let median = times[RUNS / 2];
    let lines = bytes.iter().filter(|&&b| b == b'\n').count();
    let mb = bytes.len() as f64 / 1e6;
    println!("lex_power：{}", path.display());
    println!(
        "  文件 {} 字节（{mb:.1} MB），{lines} 行；通过过滤 {events} 行，Unknown {unknown}，UTF-8 错误 {errors}",
        bytes.len()
    );
    println!("  {RUNS} 次耗时（ms）：{}", shown.join(" / "));
    println!(
        "  中位数 {:.2} ms（{:.0} MB/s），门槛 {} ms：{}",
        median.as_secs_f64() * 1e3,
        mb / median.as_secs_f64(),
        BUDGET.as_millis(),
        if median <= BUDGET {
            "通过"
        } else {
            "未通过"
        }
    );
    if median <= BUDGET {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
