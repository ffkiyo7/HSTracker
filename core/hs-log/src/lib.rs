//! 日志词法器（T2-03）：把 `Power.log` / `LoadingScreen.log` / `Decks.log` / `GameNetLogger.log`
//! 的原始字节变成强类型事件。
//!
//! - **零拷贝**：事件字段全部借用输入切片，热路径不分配；
//! - **行过滤与时间轴逐字照抄旧版**（`HSTrackerTests/GoldenOracleExportTests.swift:60-108`、
//!   `LogReaderManager.swift:99-109`）：按 `0x0A` 切行、去尾 `\r`、行号按过滤前计（从 1 开始）、
//!   要求命名空间前缀（`D ` / `I `）且长度 > 20、内容 = 第二个空格之后、比上一行早 12 小时以上
//!   进入下一天；
//! - **绝不 panic**：通过过滤却不认识的行产出 `Unknown`，内容不是合法 UTF-8 的行产出 [`LexError`]。
//!
//! 不做状态推进（T2-05）、文件监听（T2-09；分批续读见 [`Lexer::resume`]）。零 serde、零正则、零 `unsafe`。

mod clock;
pub mod decks;
pub mod deckstring;
mod entity;
pub mod game_net;
pub mod loading_screen;
mod num;
pub mod power;
mod scan;
mod text;
pub mod timeline;

pub use clock::SessionClock;
pub use decks::{DecksEvent, FoundDeck, finding_blocks, lex_decks};
pub use entity::{BracketEntity, EntityRef};
pub use game_net::{GameNetEvent, lex_game_net};
pub use loading_screen::{LoadingScreenEvent, lex_loading_screen};
pub use power::{PowerEvent, PowerSource, TagKey, TagValue, lex_power};
pub use scan::{LexResume, LexStats, Lexer};
pub use timeline::{TimelineLine, merge_timeline};

use hs_model::{LineRef, LogTime};

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-log";

/// 一条通过过滤的日志行及其事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line<'a, E> {
    /// 来源文件与过滤前的原始行号。
    pub at: LineRef,
    /// 跨日单调时间。
    pub time: LogTime,
    /// 行内容（第二个空格之后，同旧版 `LogLine.content`），供对账、报错与旧版正则怪癖复刻。
    pub content: &'a str,
    /// 词法事件。
    pub event: E,
}

/// 词法错误：通过过滤的行无法借用成 `&str`。不会中断迭代。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// 出错的行。
    pub at: LineRef,
    /// 错误种类。
    pub kind: LexErrorKind,
}

/// 词法错误种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexErrorKind {
    /// 行内容不是合法 UTF-8（旧版按 U+FFFD 有损解码；新版不复制，直接报错）。
    InvalidUtf8,
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.kind {
            LexErrorKind::InvalidUtf8 => write!(
                f,
                "{} 第 {} 行不是合法 UTF-8",
                self.at.source.file_name(),
                self.at.line_no
            ),
        }
    }
}

impl std::error::Error for LexError {}

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-log");
        assert_eq!(hs_model::CRATE_NAME, "hs-model");
    }
}
