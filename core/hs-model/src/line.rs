//! 行定位。

/// 日志来源文件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceFile {
    /// `Power.log`
    Power,
    /// `LoadingScreen.log`
    LoadingScreen,
    /// `Decks.log`
    Decks,
    /// `GameNetLogger.log`
    GameNet,
}

impl SourceFile {
    /// 文件名（与 Oracle 的 `source_file` 字段一致）。
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Power => "Power.log",
            Self::LoadingScreen => "LoadingScreen.log",
            Self::Decks => "Decks.log",
            Self::GameNet => "GameNetLogger.log",
        }
    }
}

/// 一行日志的位置：来源文件 + 过滤前的原始行号（从 1 开始），供对账和报错定位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineRef {
    /// 来源文件。
    pub source: SourceFile,
    /// 过滤前的原始行号（从 1 开始）。
    pub line_no: u32,
}
