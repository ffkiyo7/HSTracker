//! 快档：仓库内 15 份 fixture 的词法自洽。
//!
//! - 保留行 `(行号, LogTime)` 序列的摘要与入库的 Python 基准摘要（`tests/data/fixture_baseline.txt`，
//!   由 `tests/tools/filter_baseline.py digest` 生成）一致——全量档另有现跑 Python 的逐行比对；
//! - 零 `Unknown`、零 UTF-8 错误、零时钟异常；`LogTime` 单调不减。

mod support;

use hs_log::SessionClock;
use support::{fixtures, fmt_rows, power_rows, repo_root, sha256_hex};

#[test]
fn fixtures_match_python_digest_and_lex_cleanly() {
    let baseline =
        std::fs::read_to_string(repo_root().join("core/hs-log/tests/data/fixture_baseline.txt"))
            .expect("读入库摘要");
    let expected: Vec<(String, usize, String)> = baseline
        .lines()
        .map(|l| {
            let mut c = l.split('\t');
            (
                c.next().unwrap().to_owned(),
                c.next().unwrap().parse().unwrap(),
                c.next().unwrap().to_owned(),
            )
        })
        .collect();
    let list = fixtures();
    assert_eq!(list.len(), 15, "oracle-inputs.json 应列 15 份 fixture");
    assert_eq!(
        expected.len(),
        list.len(),
        "入库摘要条数与 fixture 清单不一致"
    );

    let results: Vec<(String, usize, String, Vec<String>)> = std::thread::scope(|s| {
        let handles: Vec<_> = list
            .iter()
            .map(|(name, power, _)| {
                s.spawn(move || {
                    let bytes = std::fs::read(power).expect("读 fixture");
                    let (lines, rep) = power_rows(&bytes, &SessionClock::without_start());
                    let rows: Vec<_> = lines
                        .iter()
                        .map(|l| (l.at.source.file_name(), l.at.line_no, l.time))
                        .collect();
                    let mut problems = Vec::new();
                    let st = rep.stats;
                    if st.invalid_utf8 + st.bad_clock + st.odd_fraction != 0 {
                        problems.push(format!("统计异常：{st:?}"));
                    }
                    if st.kept + st.filtered != st.raw_lines {
                        problems.push(format!("计数对不上：{st:?}"));
                    }
                    for (n, c) in rep.unknown.iter().take(5) {
                        problems.push(format!("Unknown 第 {n} 行：{c}"));
                    }
                    if !rep.backwards.is_empty() {
                        problems.push(format!(
                            "LogTime 倒退：行 {:?}",
                            &rep.backwards[..rep.backwards.len().min(5)]
                        ));
                    }
                    (
                        name.clone(),
                        rows.len(),
                        sha256_hex(&fmt_rows(&rows)),
                        problems,
                    )
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut failures = Vec::new();
    for ((name, count, sha, problems), (ename, ecount, esha)) in results.iter().zip(&expected) {
        assert_eq!(name, ename, "入库摘要顺序与 fixture 清单不一致");
        if (count, sha) != (ecount, esha) {
            failures.push(format!(
                "{name}：Rust {count} 行 {sha}，Python 基准 {ecount} 行 {esha}"
            ));
        }
        failures.extend(problems.iter().map(|p| format!("{name}：{p}")));
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
