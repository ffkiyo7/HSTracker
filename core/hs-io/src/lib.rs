//! 会话发现、日志追尾、`.hsrec` 录制与回放（T2-09 落地）。
//!
//! T2-01 阶段只是骨架占位。

// 骨架期先占位链接依赖，后续 task 真正用上后删掉对应行。
use hs_log as _;
use hs_model as _;
use hs_proto as _;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-io";

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-io");
        assert_eq!(hs_model::CRATE_NAME, "hs-model");
        assert_eq!(hs_log::CRATE_NAME, "hs-log");
        assert_eq!(hs_proto::CRATE_NAME, "hs-proto");
    }
}
