//! 卡库索引（`CardIdx` / `DbfId` 的主人，T2-02 落地）。
//!
//! T2-01 阶段只是骨架占位。

// 骨架期先占位链接依赖，后续 task 真正用上后删掉对应行。
use hs_carddb_data as _;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-carddb";

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-carddb");
        assert_eq!(hs_carddb_data::CRATE_NAME, "hs-carddb-data");
    }
}
