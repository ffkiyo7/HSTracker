//! Golden Oracle 对账库：语料清单、对局切分、重放驱动、采样对齐、字段差异与报告（T2-04）。
//!
//! 仅给测试与独立 CLI 包 `oracle-diff` 使用，允许 `serde` / `serde_json`。
//! `hs-model` / `hs-log` / `hs-engine` / `hs-carddb` 仍保持运行期零 `serde`。

#[path = "../../hs-carddb-data/build_support/sha256.rs"]
pub(crate) mod sha256;

pub mod align;
pub mod diff;
pub mod driver;
pub mod manifest;
pub mod project;
pub mod record;
pub mod report;
pub mod structure;

// T2-05 起 `EngineAdapter` 接入 `hs-engine` 后删去此占位行。
use hs_engine as _;

use std::fmt;
use std::path::PathBuf;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-oracle";

/// 对账与语料加载错误。
#[derive(Debug)]
pub enum OracleError {
    /// 语料根目录、`manifest.json` 或 `games/` 缺失（CLI 映射到退出码 2）。
    CorpusMissing {
        /// 缺失路径。
        path: PathBuf,
        /// 可读说明。
        message: String,
    },
    /// 默认真引擎尚未实现（T2-04 阶段，CLI 映射到退出码 1）。
    EngineNotImplemented,
    /// 文件 SHA-256 与 manifest 不一致（CLI 映射到退出码 2）。
    Sha256Mismatch {
        /// 出错文件路径。
        path: PathBuf,
        /// 期望摘要。
        expected: String,
        /// 实际摘要。
        actual: String,
    },
    /// 文件读写错误。
    Io {
        /// 出错文件路径。
        path: PathBuf,
        /// 底层错误。
        source: std::io::Error,
    },
    /// JSON 解析或序列化错误。
    Json {
        /// 上下文说明（文件/行号等）。
        context: String,
        /// 底层错误。
        source: serde_json::Error,
    },
    /// 数据格式、清单或参数错误。
    InvalidData(String),
}

impl fmt::Display for OracleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CorpusMissing { path, message } => {
                write!(f, "Oracle 语料缺失（{}）：{message}", path.display())
            }
            Self::EngineNotImplemented => f.write_str(
                "引擎未实现：hs-engine 由 T2-05 起落地；当前阶段可用 `--engine echo` 或 `--engine null` 验证对账工具",
            ),
            Self::Sha256Mismatch {
                path,
                expected,
                actual,
            } => write!(
                f,
                "SHA-256 校验失败（{}）：期望 {expected}，实际 {actual}",
                path.display()
            ),
            Self::Io { path, source } => write!(f, "读取 {} 失败：{source}", path.display()),
            Self::Json { context, source } => write!(f, "JSON 错误（{context}）：{source}"),
            Self::InvalidData(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for OracleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-oracle");
        assert_eq!(hs_carddb::CRATE_NAME, "hs-carddb");
        assert_eq!(hs_model::CRATE_NAME, "hs-model");
        assert_eq!(hs_log::CRATE_NAME, "hs-log");
        assert_eq!(hs_engine::CRATE_NAME, "hs-engine");
    }
}
