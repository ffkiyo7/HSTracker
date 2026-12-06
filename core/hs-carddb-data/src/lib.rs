//! 卡库数据（`CardDefs.bin` 生成物的载体，T2-02 落地）。
//!
//! T2-01 阶段只是骨架占位。

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-carddb-data";

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-carddb-data");
    }
}
