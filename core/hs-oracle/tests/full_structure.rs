//! 全量档（`#[ignore]`）：78 份 Oracle 的无引擎结构自洽校验（`T2-04.md` §5 第 2 条）。
//!
//! 运行：`scripts/build-rust.sh test -p hs-oracle -- --ignored --nocapture`
//! GM7 / Oracle 语料缺失时直接硬失败。

use std::time::Instant;

use hs_oracle::driver::verify_corpus_structure;
use hs_oracle::manifest::default_oracle_dir;

#[test]
#[ignore = "全量档：校验 78 份 Oracle 结构自洽（933 MB），由 scripts/test.sh 或 --ignored 执行"]
fn all_78_oracle_games_structure_self_consistent() {
    let oracle_dir = default_oracle_dir();
    let started = Instant::now();
    let (games, records, forced) = verify_corpus_structure(&oracle_dir, None, true)
        .unwrap_or_else(|e| panic!("78 份结构自洽失败：{e}"));
    println!(
        "FULL STRUCTURE SELF-CHECK OK: {games} games, {records} oracle records matched, {forced} forced points 1:1, elapsed={} ms",
        started.elapsed().as_millis()
    );
    assert_eq!(games, 78, "全量语料应为 78 份");
}
