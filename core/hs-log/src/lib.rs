//! 日志词法器（`Power.log` / `Decks.log` 等，T2-03 落地）。
//!
//! T2-01 阶段只是骨架占位。

// 骨架期先占位链接依赖，后续 task 真正用上后删掉对应行。
use hs_model as _;
use memchr as _;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-log";

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-log");
        assert_eq!(hs_model::CRATE_NAME, "hs-model");
        assert_eq!(memchr::memchr(b'\n', b"D 00:00:00\nnext"), Some(10));
    }
}
