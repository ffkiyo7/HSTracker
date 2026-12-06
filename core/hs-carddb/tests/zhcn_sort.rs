//! 排序：zhCN 卡名按 Rust `str::cmp` 排出的顺序与 Swift `String <` 一致。
//!
//! 基准 `tests/data/zhcn_names_sorted_swift.txt` 由同目录 `gen_zhcn_names_sorted.swift` 用 swift
//! 一次性生成（CardDefs.xml 全部 Entity 的唯一 zhCN 卡名，Swift `sorted(by: <)`）。
//! 卡名在 `sync-cards` 的 NFC 硬门下全部是 NFC，所以运行期直接 `str::cmp`。

use std::collections::BTreeSet;

#[test]
fn zhcn_names_sort_like_swift() {
    let text = include_str!("data/zhcn_names_sorted_swift.txt");
    let swift: Vec<&str> = text.lines().collect();
    assert!(swift.len() > 10_000, "基准只有 {} 行", swift.len());

    // 1) 同一集合上，Rust str::cmp 排序结果与 Swift 逐条一致
    let mut rust = swift.clone();
    rust.sort(); // &str 的 Ord 即 str::cmp（逐字节 = Unicode 标量值序）
    rust.dedup();
    assert_eq!(rust.len(), swift.len(), "基准里有重复卡名");
    let first_diff = rust.iter().zip(&swift).position(|(a, b)| a != b);
    assert_eq!(
        first_diff, None,
        "str::cmp 与 Swift String < 在第 {first_diff:?} 行起分歧"
    );

    // 2) 卡库里的 zhCN 卡名都在基准内（无 zhCN 的卡同旧版为 "unknown"，不在 XML 里）
    let db = hs_carddb::db();
    let names: BTreeSet<&str> = db
        .iter()
        .map(|c| c.name_zh())
        .filter(|&n| n != "unknown")
        .collect();
    let base: BTreeSet<&str> = swift.iter().copied().collect();
    let outside: Vec<&&str> = names.difference(&base).take(5).collect();
    assert!(outside.is_empty(), "卡库里有基准外的卡名：{outside:?}");

    // 3) 卡库卡名按 str::cmp 排序 = 基准按顺序过滤出这些卡名
    let sorted_db: Vec<&str> = names.iter().copied().collect();
    let filtered: Vec<&str> = swift
        .iter()
        .copied()
        .filter(|n| names.contains(n))
        .collect();
    assert_eq!(sorted_db, filtered);
}
