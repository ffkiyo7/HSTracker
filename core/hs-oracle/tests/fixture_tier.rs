//! 快档 Oracle 对账集成测试（`T2-04.md` §3.9）：
//!
//! 1. `repo_fixtures_driver_self_check`：仅读仓库内 15 份 fixture 日志与卡组 JSON，不依赖 GM7，
//!    GM7 未挂载时也照常运行；
//! 2. `fixture_tier_oracle_reconciliation`：只跑 `source_type == "fixture"` 的 16 份 Oracle 对账
//!    （只校非空文件大小、不校 SHA-256）。GM7 / 语料缺失时打印 `ORACLE SKIPPED: ...` 并跳过通过。

use std::time::Instant;

use hs_oracle::driver::{
    EngineKind, LoadedSource, RunConfig, collect_sampling_points_block_depth, run_reconciliation,
    verify_corpus_structure,
};
use hs_oracle::manifest::{default_oracle_dir, find_repo_root, load_oracle_inputs};
use hs_oracle::project::DiffScope;

#[test]
fn repo_fixtures_driver_self_check() {
    let repo = find_repo_root().expect("定位仓库根目录");
    let inputs = load_oracle_inputs(&repo).expect("读取 oracle-inputs.json");
    assert_eq!(inputs.fixtures.len(), 15, "预期 15 份仓库 fixture");

    let mut total_games = 0usize;
    for f in &inputs.fixtures {
        let src = LoadedSource::load_fixture(&repo, f, None, false)
            .unwrap_or_else(|e| panic!("加载 fixture {} 失败：{e}", f.name));
        assert!(!src.games.is_empty(), "fixture {} 未切分出任何对局", f.name);
        let timeline = src.merged_timeline().expect("构建时间轴");
        for spec in &src.games {
            total_games += 1;
            let pts =
                collect_sampling_points_block_depth(&timeline, spec, &src.power_file_name, &[]);
            assert!(
                pts.first().is_some_and(|p| p.kind == "setup"),
                "fixture {} 首采样点应为 setup，实际 {:?}",
                f.name,
                pts.first()
            );
            let last_kind = pts.last().map(|p| p.kind);
            if spec.truncated {
                assert_eq!(
                    last_kind,
                    Some("eof"),
                    "截断 fixture {} 末采样点应为 eof",
                    f.name
                );
            } else {
                assert_eq!(
                    last_kind,
                    Some("game_end_summary"),
                    "完整 fixture {} 末采样点应为 game_end_summary",
                    f.name
                );
            }
        }
        let deck = src.fixture_deck.as_ref().expect("fixture 应有卡组 JSON");
        let plain = deck.to_plain_deck();
        assert!(!plain.cards.is_empty(), "fixture {} 卡组为空", f.name);
    }
    assert_eq!(total_games, inputs.expected.fixture_games);
}

#[test]
fn fixture_tier_oracle_reconciliation() {
    let oracle_dir = default_oracle_dir();
    if !oracle_dir.is_dir()
        || !oracle_dir.join("manifest.json").is_file()
        || !oracle_dir.join("games").is_dir()
    {
        println!(
            "ORACLE SKIPPED: {} not mounted (or manifest.json missing)",
            oracle_dir.display()
        );
        return;
    }

    let struct_started = Instant::now();
    let (struct_games, struct_records, struct_forced) =
        verify_corpus_structure(&oracle_dir, Some("fixture"), false)
            .expect("快档 16 份 fixture 结构自洽校验失败");
    let struct_ms = struct_started.elapsed().as_millis();
    println!(
        "FIXTURE TIER STRUCTURE: {struct_games} games, records={struct_records}, forced={struct_forced}, elapsed={struct_ms} ms"
    );
    assert_eq!(
        struct_games, 16,
        "fixture 档结构自洽应覆盖 16 份（含 1 份 nodeck 变体）"
    );
    assert!(struct_records > 0 && struct_forced > 0);

    let started = Instant::now();
    let cfg = RunConfig {
        oracle_dir: oracle_dir.clone(),
        engine: EngineKind::Echo,
        scope: DiffScope::full_phase2(),
        slugs: None,
        source_type_filter: Some("fixture".to_owned()),
        all_diffs: false,
        verify_sha256: false,
    };
    let report = run_reconciliation(&cfg).expect("快档 fixture Echo 对账失败");
    let elapsed_ms = started.elapsed().as_millis();
    println!(
        "FIXTURE TIER ECHO: {} games, passed={}, elapsed={} ms",
        report.total_games, report.passed_games, elapsed_ms
    );

    assert_eq!(
        report.total_games, 16,
        "fixture 档应有 16 份（含 1 份 nodeck 变体）"
    );
    assert!(
        report.all_passed(),
        "fixture 档 Echo 应 0 Diff：\n{}",
        report.format_human()
    );

    // 轻量冒烟：NullEngine 在 1 份小 fixture 上能报首差异且不 panic。
    let null_cfg = RunConfig {
        oracle_dir,
        engine: EngineKind::Null,
        scope: DiffScope::full_phase2(),
        slugs: Some(vec!["fixture__2026-09-14-standard".to_owned()]),
        source_type_filter: Some("fixture".to_owned()),
        all_diffs: false,
        verify_sha256: false,
    };
    let null_report = run_reconciliation(&null_cfg).expect("NullEngine 冒烟失败");
    assert_eq!(null_report.total_games, 1);
    assert_eq!(null_report.structural_error_games, 0);
    assert_eq!(null_report.diff_games, 1);
    assert!(!null_report.games[0].diffs.is_empty());

    // T2-05：真引擎在 4 份 fixture 代表语料上 `2-core` 0 Diff，身份硬断言全部比上且一致
    // （第 5 份代表语料 g03 是 GM7 局，走 CLI 验证）。
    let real_slugs = [
        "fixture__2026-09-14-standard",
        "fixture__2026-09-19-bug-t10",
        "fixture__2026-09-20-bug-t11",
        "fixture__2026-10-05-g7-rewind",
    ];
    let real_started = Instant::now();
    let real_cfg = RunConfig {
        oracle_dir: default_oracle_dir(),
        engine: EngineKind::Real,
        scope: DiffScope {
            preset: hs_oracle::project::StagePreset::Stage2Core,
            sections: None,
            fields: None,
        },
        slugs: Some(real_slugs.iter().map(|s| (*s).to_owned()).collect()),
        source_type_filter: Some("fixture".to_owned()),
        all_diffs: false,
        verify_sha256: false,
    };
    let real_report = run_reconciliation(&real_cfg).expect("真引擎 2-core 对账失败");
    println!(
        "FIXTURE TIER REAL 2-core: {} games, passed={}, identity checked={} ok={}, elapsed={} ms",
        real_report.total_games,
        real_report.passed_games,
        real_report.identity_checked_games,
        real_report.identity_ok_games,
        real_started.elapsed().as_millis()
    );
    assert_eq!(real_report.total_games, real_slugs.len());
    assert!(
        real_report.all_passed(),
        "真引擎 2-core 应 0 Diff：\n{}",
        real_report.format_human()
    );
    assert_eq!(real_report.identity_checked_games, real_slugs.len());
    assert_eq!(real_report.identity_ok_games, real_slugs.len());
    let g7 = real_report
        .games
        .iter()
        .find(|g| g.slug == "fixture__2026-10-05-g7-rewind")
        .expect("g7 报告");
    assert_eq!(g7.matched_rewinds, 2, "g7 两次 Rewind 必须逐一对上");
}
