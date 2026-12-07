//! 全量档（`#[ignore]`，由 `scripts/test.sh` 以 `--ignored` 执行；GM7 不在时硬失败）：
//!
//! - 现跑独立 Python 基准，对 15 份 fixture 与 GM7 `raw/` 全部会话逐行比对保留行与归并顺序；
//! - 入库的 fixture 摘要仍与 Python 基准一致；
//! - GM7 全部会话零 `Unknown`、零 UTF-8 错误、零时钟异常；
//! - 跨午夜会话全部行的 `LogTime` 单调不减。

mod support;

use std::path::PathBuf;

use hs_log::SessionClock;
use support::{
    Session, assert_same_lines, fixtures, fmt_rows, gm7_sessions, power_rows, python_baseline,
    repo_root,
};

const CROSS_MIDNIGHT: [&str; 2] = [
    "Hearthstone_2026_12_03_23_55_37",
    "Hearthstone_2026_12_01_23_52_12",
];

#[test]
#[ignore = "全量档：现跑 Python 基准扫 fixture 与 GM7 全部会话，由 scripts/test.sh 执行"]
fn filter_and_timeline_match_python_baseline() {
    // 入库摘要新鲜
    let digest = python_baseline(&["digest", repo_root().to_str().unwrap()]);
    let committed =
        std::fs::read_to_string(repo_root().join("core/hs-log/tests/data/fixture_baseline.txt"))
            .unwrap();
    assert_eq!(
        digest, committed,
        "tests/data/fixture_baseline.txt 过期，请用 filter_baseline.py digest 重新生成"
    );

    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for (name, power, _) in fixtures() {
            handles.push(s.spawn(move || {
                let bytes = std::fs::read(&power).unwrap();
                let (lines, _) = power_rows(&bytes, &SessionClock::without_start());
                let rows: Vec<_> = lines
                    .iter()
                    .map(|l| (l.at.source.file_name(), l.at.line_no, l.time))
                    .collect();
                let py = python_baseline(&["fixture", power.to_str().unwrap()]);
                assert_same_lines(&format!("fixture {name}"), &fmt_rows(&rows), &py);
                eprintln!("fixture {name}：{} 行一致", rows.len());
            }));
        }
        for dir in gm7_sessions() {
            handles.push(s.spawn(move || {
                let (rows, _, _) = Session::load(&dir).rows();
                let py = python_baseline(&["session", dir.to_str().unwrap()]);
                let name = dir.file_name().unwrap().to_string_lossy().into_owned();
                assert_same_lines(&format!("会话 {name}"), &fmt_rows(&rows), &py);
                eprintln!("会话 {name}：{} 行一致", rows.len());
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
    });
}

#[test]
#[ignore = "全量档：扫 GM7 全部会话，由 scripts/test.sh 执行"]
fn gm7_sessions_lex_cleanly() {
    let mut failures = Vec::new();
    let sessions: Vec<PathBuf> = gm7_sessions();
    for dir in &sessions {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let (_, reports, merged_backwards) = Session::load(dir).rows();
        for (file, rep) in &reports {
            let st = rep.stats;
            if st.invalid_utf8 + st.bad_clock + st.odd_fraction != 0 {
                failures.push(format!("{name}/{file}：统计异常 {st:?}"));
            }
            if st.kept + st.filtered != st.raw_lines {
                failures.push(format!("{name}/{file}：计数对不上 {st:?}"));
            }
            for (n, c) in &rep.unknown {
                failures.push(format!("{name}/{file}：Unknown 第 {n} 行：{c}"));
            }
            if CROSS_MIDNIGHT.contains(&name.as_str()) && !rep.backwards.is_empty() {
                failures.push(format!("{name}/{file}：LogTime 倒退 {:?}", rep.backwards));
            }
        }
        if CROSS_MIDNIGHT.contains(&name.as_str()) && !merged_backwards.is_empty() {
            failures.push(format!("{name}：归并后 LogTime 倒退 {merged_backwards:?}"));
        }
        let pw = &reports[0].1;
        eprintln!(
            "{name}：Power 保留 {} / {} 行，Unknown {}",
            pw.stats.kept,
            pw.stats.raw_lines,
            pw.unknown.len()
        );
    }
    for m in CROSS_MIDNIGHT {
        assert!(
            sessions.iter().any(|d| d.ends_with(m)),
            "GM7 缺跨午夜会话 {m}"
        );
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// 长度规则按 Unicode 标量计，旧版按字素（grapheme）计。凡是带前缀、标量数 > 20 的行，只要前 21 个
/// 标量全是 ASCII，字素数也必然 > 20，两种口径一致；这里断言语料里没有例外。
#[test]
#[ignore = "全量档：扫 GM7 全部会话，由 scripts/test.sh 执行"]
fn length_rule_has_no_grapheme_ambiguity() {
    let mut files: Vec<PathBuf> = fixtures().into_iter().map(|f| f.1).collect();
    for dir in gm7_sessions() {
        for n in [
            "Power.log",
            "LoadingScreen.log",
            "Decks.log",
            "GameNetLogger.log",
        ] {
            let p = dir.join(n);
            if p.is_file() {
                files.push(p);
            }
        }
    }
    let mut odd = Vec::new();
    for p in &files {
        let bytes = std::fs::read(p).unwrap();
        for (i, raw) in bytes.split(|&b| b == b'\n').enumerate() {
            let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
            if !(raw.starts_with(b"D ") || raw.starts_with(b"I ")) {
                continue;
            }
            let text = String::from_utf8_lossy(raw);
            if text.chars().count() > 20 && !text.chars().take(21).all(|c| c.is_ascii()) {
                odd.push(format!("{}:{}", p.display(), i + 1));
            }
        }
    }
    eprintln!("长度口径：扫 {} 个文件", files.len());
    assert!(
        odd.is_empty(),
        "前 21 个字符含非 ASCII 的行（需人工核对字素数）：{odd:?}"
    );
}
