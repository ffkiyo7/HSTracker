//! 全量档（`#[ignore]`）：T2-09 §5 通过标准 4 / 阶段 2 退出标准 6（Q10）。
//!
//! GM7 里全部对局都走真实 `LoadingScreen` 开局的会话，用 `hs-io` 从会话目录连续喂到尾（一个引擎、
//! 不按局切分、不在局间 `reset`、卡组 / 排队态 / MatchInfo 全由 `hs_io::SessionFeeder` 实时给），每局
//! 快照与该局独立重放的 Golden Oracle 逐条比，要求 0 Diff；并断言 `InQueue → InGame → Idle` 的切换。
//!
//! 运行：`scripts/build-rust.sh test -p hs-oracle --test session_continuous -- --ignored --nocapture`

use std::time::Instant;

use hs_oracle::continuous::{ContinuousSession, SessionKind, run_continuous_session};
use hs_oracle::manifest::default_oracle_dir;
use hs_oracle::project::DiffScope;

/// 全部对局都是真实 LoadingScreen 开局的 GM7 会话（合成开局的会话由导出器按局补输入，连续喂法没有
/// 对应物）。`14_38_36` 含 1 局重连（g03，2 段）与 2 局练习；`20_41_21` 含 1 次 Rewind（g13）。
const SESSIONS: [&str; 5] = [
    "raw/Hearthstone_2026_12_03_00_29_55",
    "raw/Hearthstone_2026_12_05_14_38_36",
    "raw/Hearthstone_2026_12_05_19_45_39",
    "raw/Hearthstone_2026_12_05_20_41_21",
    "raw/Hearthstone_2026_12_06_01_35_32",
];

fn report(s: &ContinuousSession) -> bool {
    let mut ok = true;
    for g in &s.games {
        let o = &g.outcome;
        let pass = o.is_ok() && g.deck_mismatch.is_none();
        ok &= pass;
        let deviations: Vec<String> = o
            .deviations
            .iter()
            .map(|(d, n)| format!("{}×{n}", d.name))
            .collect();
        println!(
            "  {} {}：写盘 {} + 去重 {} 条对上，Rewind {}；卡组 {:?}；入口前 {:?}；身份 {:?}{}{}",
            if pass { "✓" } else { "✗" },
            g.slug,
            o.matched_written,
            o.matched_deduped,
            o.matched_rewinds,
            g.bound_deck,
            g.session_before_entry,
            o.identity.map(|i| i.ok),
            if deviations.is_empty() {
                String::new()
            } else {
                format!("；放行 {}", deviations.join("、"))
            },
            match (&o.structural_error, o.diffs.first(), &g.deck_mismatch) {
                (Some(e), _, _) => format!("\n      结构失配：{e:?}"),
                (None, Some(d), _) => format!(
                    "\n      首差异 {}:{} {} {}：Oracle {} 引擎 {}",
                    d.source_file, d.line_no, d.kind, d.field_path, d.oracle_val, d.rust_val
                ),
                (None, None, Some(m)) => format!("\n      卡组不符：{m}"),
                _ => String::new(),
            }
        );
    }
    ok
}

#[test]
#[ignore = "全量档：读 GM7 会话与 Oracle 语料"]
fn continuous_session_replay_matches_independent_oracle() {
    let oracle_dir = default_oracle_dir();
    let scope = DiffScope::full_phase2();
    let started = Instant::now();
    let mut all_ok = true;
    let mut total_games = 0;
    for dir in SESSIONS {
        let t0 = Instant::now();
        let s = run_continuous_session(&oracle_dir, dir, &scope, false)
            .unwrap_or_else(|e| panic!("{dir}：{e}"));
        println!(
            "{dir}：{} 局，归并 {} 行，{} ms",
            s.games.len(),
            s.merged_lines,
            t0.elapsed().as_millis()
        );
        all_ok &= report(&s);
        total_games += s.games.len();

        // 会话态：每局入口前不在对局里；进局后到下一局入口前至少回过一次 Idle / InQueue。
        let kinds: Vec<SessionKind> = s.transitions.iter().map(|t| t.to).collect();
        let in_games = kinds.iter().filter(|k| **k == SessionKind::InGame).count();
        assert_eq!(
            in_games,
            s.games.len(),
            "{dir}：进入 InGame {in_games} 次，应等于局数（重连不重复进局）：{:?}",
            s.transitions
        );
        for g in &s.games {
            assert_ne!(g.session_before_entry, SessionKind::InGame, "{}", g.slug);
        }
        if dir.ends_with("19_45_39") {
            // 4 局天梯：每局都是 排队（带卡组）→ 对局 → 回大厅
            let shape: Vec<SessionKind> = kinds
                .iter()
                .copied()
                .skip_while(|k| *k == SessionKind::Idle)
                .collect();
            let mut want = Vec::new();
            for _ in 0..4 {
                want.extend([SessionKind::InQueue, SessionKind::InGame, SessionKind::Idle]);
            }
            assert_eq!(shape, want, "{:?}", s.transitions);
            for t in s
                .transitions
                .iter()
                .filter(|t| t.to == SessionKind::InQueue)
            {
                assert!(
                    t.queue_deck.as_deref().is_some_and(|n| !n.is_empty()),
                    "{t:?}"
                );
            }
            for g in &s.games {
                assert_eq!(g.session_before_entry, SessionKind::InQueue, "{}", g.slug);
                assert!(g.bound_deck.is_some(), "{}", g.slug);
            }
        }
    }
    println!(
        "连续会话重放：{} 个会话 {total_games} 局，{} ms",
        SESSIONS.len(),
        started.elapsed().as_millis()
    );
    assert!(all_ok, "连续重放与独立 Oracle 有差异，见上");
}

/// T2-06 留出的盲测语料（3 个会话 40 局，全部真实 LoadingScreen 开局）。只在语料在时跑，不在时
/// 打印提示并跳过（它不是阶段 2 门槛，78 局才是）。
#[test]
#[ignore = "全量档：读 GM7 盲测语料（不在时跳过）"]
fn continuous_session_replay_matches_holdout_oracle() {
    let oracle_dir = hs_oracle::manifest::gm7_root().join("hstracker-corpus/oracle-holdout-t2-06");
    if !oracle_dir.join("manifest.json").is_file() {
        println!("HOLDOUT SKIPPED：{} 不在", oracle_dir.display());
        return;
    }
    let scope = DiffScope::full_phase2();
    let mut all_ok = true;
    let mut total = 0;
    for dir in [
        "raw/Hearthstone_2026_12_06_19_53_52",
        "raw/Hearthstone_2026_12_07_22_50_17",
        "raw/Hearthstone_2026_12_09_22_34_48",
    ] {
        let s = run_continuous_session(&oracle_dir, dir, &scope, false)
            .unwrap_or_else(|e| panic!("{dir}：{e}"));
        println!("{dir}：{} 局", s.games.len());
        all_ok &= report(&s);
        total += s.games.len();
    }
    println!("盲测连续会话重放：{total} 局");
    assert_eq!(total, 40);
    assert!(all_ok, "盲测连续重放有差异，见上");
}
