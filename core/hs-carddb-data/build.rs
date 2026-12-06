//! 只做一件事：`data/CardDefs.bin` 缺失或与 `carddb.lock.toml` 记录的 sha256 对不上就报错，
//! 提示先跑 `scripts/build-rust.sh xtask sync-cards`。

#[path = "build_support/sha256.rs"]
mod sha256;

use std::process::exit;

const HINT: &str = "先跑 `scripts/build-rust.sh xtask sync-cards` 生成 / 更新卡库";

fn fail(msg: &str) -> ! {
    eprintln!("hs-carddb-data：{msg}\nhs-carddb-data：{HINT}");
    exit(1);
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=build_support/sha256.rs");
    println!("cargo::rerun-if-changed=carddb.lock.toml");
    println!("cargo::rerun-if-changed=data/CardDefs.bin");

    let lock = std::fs::read_to_string("carddb.lock.toml")
        .unwrap_or_else(|e| fail(&format!("读不到 carddb.lock.toml：{e}")));
    let expected = lock
        .lines()
        .find_map(|l| l.trim().strip_prefix("bin_sha256 = "))
        .map(|v| v.trim().trim_matches('"').to_owned())
        .unwrap_or_else(|| fail("carddb.lock.toml 里没有 bin_sha256"));
    let bin = std::fs::read("data/CardDefs.bin").unwrap_or_else(|e| {
        fail(&format!(
            "缺少 data/CardDefs.bin（gitignored，需本地生成）：{e}"
        ))
    });
    let actual = sha256::hex_digest(&bin);
    if actual != expected {
        fail(&format!(
            "data/CardDefs.bin 的 sha256 {actual} 与 carddb.lock.toml 记录的 {expected} 不一致"
        ));
    }
}
