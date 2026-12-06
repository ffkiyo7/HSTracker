//! 查询性能与常驻内存记录（只记录不设门，T2-02 第 5 节）。
//!
//! 运行：`scripts/build-rust.sh cargo bench -p hs-carddb --bench lookup`（release 档）。
//! 简单循环计时：全部 cardId / dbfId 打乱顺序各查若干轮，取每轮均值的中位数。
//! 常驻增量用 `ps -o rss=` 读本进程 RSS：初始化前 → 初始化 + 全量查询后 → 再读遍全部中英文名与文本后。

use std::hint::black_box;
use std::process::Command;
use std::time::Instant;

use hs_carddb::{CardIdx, DbfId, db};

fn rss_kb() -> u64 {
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0)
}

/// 确定性洗牌（xorshift），避免顺序访问让缓存显得过好。
fn shuffle<T>(v: &mut [T]) {
    let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
    for i in (1..v.len()).rev() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        v.swap(i, (s % (i as u64 + 1)) as usize);
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn main() {
    let rss0 = rss_kb();
    let db = db();
    black_box(db.by_card_id("CS2_231"));
    let rss_init = rss_kb();
    let mut ids: Vec<&'static str> = db.iter().map(|c| c.card_id().as_str()).collect();
    let mut dbfs: Vec<DbfId> = db.iter().map(|c| c.dbf_id()).collect();
    shuffle(&mut ids);
    shuffle(&mut dbfs);
    let n = ids.len();

    const ROUNDS: usize = 21;
    let mut by_id = Vec::new();
    let mut by_dbf = Vec::new();
    for _ in 0..ROUNDS {
        let t = Instant::now();
        let mut acc = 0u64;
        for id in &ids {
            acc += u64::from(db.by_card_id(black_box(id)).map_or(0, |i| i.0));
        }
        black_box(acc);
        by_id.push(t.elapsed().as_nanos() as f64 / n as f64);

        let t = Instant::now();
        let mut acc = 0u64;
        for d in &dbfs {
            acc += u64::from(db.by_dbf_id(black_box(*d)).map_or(0, |i| i.0));
        }
        black_box(acc);
        by_dbf.push(t.elapsed().as_nanos() as f64 / n as f64);
    }
    let rss1 = rss_kb();

    let mut bytes = 0usize;
    for i in 0..n as u32 {
        let c = db.card(CardIdx(i));
        bytes += c.name_zh().len() + c.name_en().len() + c.text_zh().len() + c.text_en().len();
        bytes += c.mechanics().count() + c.races().count();
    }
    black_box(bytes);
    let rss2 = rss_kb();

    println!(
        "hs-carddb lookup（{n} 张，release，{ROUNDS} 轮中位数）：by_card_id {:.1} ns/次，by_dbf_id {:.1} ns/次",
        median(by_id),
        median(by_dbf)
    );
    println!(
        "CardDefs.bin {} 字节；RSS 初始化前 {rss0} KB → 初始化 + 1 次查询后 {rss_init} KB（+{} KB）→ 全量查询后 {rss1} KB（+{} KB）→ 读遍全部文本后 {rss2} KB（+{} KB）",
        hs_carddb_data::CARD_DEFS.len(),
        rss_init.saturating_sub(rss0),
        rss1.saturating_sub(rss0),
        rss2.saturating_sub(rss0)
    );
}
