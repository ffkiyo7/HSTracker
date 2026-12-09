//! T2-05 性能摸底（只记录、不设门）：28 MB 会话 `Hearthstone_2026_12_03_23_55_37` 里最大单局的
//! 整局引擎重放耗时（5 次取中位数）、最坏单批耗时（相邻两次排空之间）与检查点环峰值内存。
//!
//! 运行：`scripts/build-rust.sh cargo run --release -p hs-oracle --example engine_perf`

use std::time::{Duration, Instant};

use hs_engine::{Engine, InputEvent, Mode};
use hs_log::TimelineLine;
use hs_oracle::driver::{LoadedSource, find_session_input};
use hs_oracle::manifest::{
    corpus_root_from_oracle_dir, default_oracle_dir, find_repo_root, load_oracle_inputs,
};
use hs_oracle::structure::GameSpec;

const SESSION: &str = "raw/Hearthstone_2026_12_03_23_55_37";
const RUNS: usize = 5;

struct Sample {
    total: Duration,
    worst_batch: Duration,
    worst_batch_line: u32,
    peak_ring_bytes: usize,
    peak_ring_len: usize,
    lines: usize,
}

// 注：整局 / 单批耗时只来自不统计内存的那 5 次。

/// `measure_ring = true` 时每行后统计检查点环内存（遍历整个环，单独跑一遍、不计时）。
fn replay(timeline: &[TimelineLine<'_>], spec: &GameSpec, measure_ring: bool) -> Sample {
    let started = Instant::now();
    let mut engine = Engine::new();
    let mut batch_started = Instant::now();
    let mut worst_batch = Duration::ZERO;
    let mut worst_batch_line = 0;
    let mut peak_ring_bytes = 0;
    let mut peak_ring_len = 0;
    let mut segment = 0usize;
    let mut setup_pending = true;
    let mut drain = |engine: &mut Engine, line_no: u32| {
        engine.step(InputEvent::DrainDeferred);
        let batch = batch_started.elapsed();
        if batch > worst_batch {
            worst_batch = batch;
            worst_batch_line = line_no;
        }
        batch_started = Instant::now();
    };
    for (i, l) in timeline
        .iter()
        .enumerate()
        .take(spec.end_index)
        .skip(spec.entry_index)
    {
        if segment + 1 < spec.segments.len() && spec.segments[segment + 1].boundary_index == i {
            segment += 1;
            setup_pending = true;
        }
        if !spec.real_loading_screen && i == spec.segments[segment].create_index {
            engine.step(InputEvent::Reset);
        }
        let line_no = l.at().line_no;
        let ptl = matches!(l, TimelineLine::Power(p) if p.content.starts_with("PowerTaskList."));
        let is_bs = ptl
            && matches!(l, TimelineLine::Power(p) if p.content.contains("BLOCK_START"))
            && !engine.skipping_rewound_tail();
        if is_bs && !engine.in_block() {
            if setup_pending && !spec.real_loading_screen {
                if segment == 0 {
                    engine.step(InputEvent::SyntheticGameStart {
                        baseline: if spec.is_practice() {
                            Mode::Adventure
                        } else {
                            Mode::Tournament
                        },
                        time: l.time(),
                    });
                } else {
                    engine.step(InputEvent::SyntheticReconnect { time: l.time() });
                }
            }
            setup_pending = false;
            drain(&mut engine, line_no);
        }
        let out = engine.step(InputEvent::Line(l));
        if ptl && !out.skipped && out.in_block_before && !out.in_block_after {
            drain(&mut engine, line_no);
        }
        if measure_ring {
            peak_ring_bytes = peak_ring_bytes.max(engine.checkpoint_heap_bytes());
            peak_ring_len = peak_ring_len.max(engine.checkpoints().len());
        }
    }
    Sample {
        total: started.elapsed(),
        worst_batch,
        worst_batch_line,
        peak_ring_bytes,
        peak_ring_len,
        lines: spec.end_index - spec.entry_index,
    }
}

fn main() {
    let repo = find_repo_root().expect("定位仓库根目录");
    let inputs = load_oracle_inputs(&repo).expect("读取 oracle-inputs.json");
    let session = find_session_input(&inputs, SESSION).expect("oracle-inputs.json 里找不到会话");
    let corpus = corpus_root_from_oracle_dir(&default_oracle_dir());
    let source =
        LoadedSource::load_gm7_session(&corpus, session, None, false).expect("加载 GM7 会话");
    let timeline = source.merged_timeline().expect("构建时间轴");
    let (idx, spec) = source
        .games
        .iter()
        .enumerate()
        .max_by_key(|(_, g)| g.end_index - g.entry_index)
        .expect("会话里没有对局");
    let _ = hs_carddb::db();

    let mut runs: Vec<Sample> = (0..RUNS).map(|_| replay(&timeline, spec, false)).collect();
    let ring = replay(&timeline, spec, true);
    runs.sort_by_key(|s| s.total);
    let median = &runs[RUNS / 2];
    let worst = runs.iter().map(|s| s.worst_batch).max().unwrap_or_default();
    println!(
        "engine_perf: {SESSION} 第 {} 局（最大单局，{} 行，Power.log {} 字节）",
        idx + 1,
        median.lines,
        source.power_bytes.len()
    );
    println!(
        "  整局重放：中位数 {:.2} ms（{RUNS} 次：{}）",
        median.total.as_secs_f64() * 1e3,
        runs.iter()
            .map(|s| format!("{:.2}", s.total.as_secs_f64() * 1e3))
            .collect::<Vec<_>>()
            .join(" / ")
    );
    println!(
        "  最坏单批：{:.3} ms（中位数那次在第 {} 行；{RUNS} 次里最坏 {:.3} ms）",
        median.worst_batch.as_secs_f64() * 1e3,
        median.worst_batch_line,
        worst.as_secs_f64() * 1e3
    );
    println!(
        "  检查点环峰值：{:.1} KiB（{} 个检查点，上限 {}）",
        ring.peak_ring_bytes as f64 / 1024.0,
        ring.peak_ring_len,
        hs_engine::CHECKPOINT_CAPACITY
    );
}
