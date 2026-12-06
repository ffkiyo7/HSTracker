//! 卡库数据：只嵌入 `CardDefs.bin`（由 `scripts/build-rust.sh xtask sync-cards` 生成，gitignored）。
//!
//! 独立成叶子 crate，查询逻辑全在 `hs-carddb`：改查询代码不会触发这份大文件重编。
//! `build.rs` 保证这里嵌入的字节与入库的 `carddb.lock.toml` 一致。

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-carddb-data";

/// `CardDefs.bin` 全文（编译期嵌入只读常量段）。格式见 `hs-carddb/src/format.rs`。
pub static CARD_DEFS: &[u8] =
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/CardDefs.bin"));

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-carddb-data");
        assert_eq!(&super::CARD_DEFS[..8], b"HSCARDDB");
    }
}
