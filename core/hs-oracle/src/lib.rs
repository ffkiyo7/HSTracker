//! Golden Oracle 对账（快档 harness + `xtask oracle-diff` 的实现，T2-04 落地）。
//!
//! 仅给测试和 xtask 用，允许 `serde_json`。T2-01 阶段只是骨架占位。

// 骨架期先占位链接依赖，后续 task 真正用上后删掉对应行。
use hs_carddb as _;
use hs_engine as _;
use hs_log as _;
use hs_model as _;
use serde_json as _;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-oracle";

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-oracle");
        assert_eq!(hs_carddb::CRATE_NAME, "hs-carddb");
        assert_eq!(hs_model::CRATE_NAME, "hs-model");
        assert_eq!(hs_log::CRATE_NAME, "hs-log");
        assert_eq!(hs_engine::CRATE_NAME, "hs-engine");
        let v: serde_json::Value = serde_json::from_str(r#"{"segment":0}"#).unwrap();
        assert_eq!(v["segment"], 0);
    }
}
