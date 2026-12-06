//! 领域类型（T2-03 落地；`CardIdx` / `DbfId` 由 `hs-carddb` 定义、本 crate 重导出）。
//!
//! T2-01 阶段只是骨架占位。

// 骨架期先占位链接依赖，后续 task 真正用上后删掉对应行。
use hs_carddb as _;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-model";

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-model");
        assert_eq!(hs_carddb::CRATE_NAME, "hs-carddb");
    }
}
