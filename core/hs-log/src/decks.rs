//! `Decks.log` 词法：命名空间前缀 `I `，不过滤内容（同导出器 `info: nil`）。
//! `Finding Game With Deck:` 块的识别照抄 `OracleDecks.findingBlocks`。

use hs_model::{LineRef, LogTime, SourceFile};

use crate::Line;
use crate::clock::SessionClock;
use crate::scan::{Grammar, Lexer};

const FINDING: &str = "Finding Game With Deck:";

/// `Decks.log` 的词法事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecksEvent<'a> {
    /// `Finding Game With Deck:`
    FindingGame,
    /// `### <卡组名>`
    DeckName(&'a str),
    /// 其他以 `#` 开头的行（`# Deck ID: N` 等），原文。
    Comment(&'a str),
    /// 空内容。
    Empty,
    /// 其余行（deckstring 与其他段落），原文。`Decks.log` 不过滤，这类行不算未知。
    Text(&'a str),
}

/// `Decks.log` 语法。
#[derive(Debug, Clone, Copy)]
pub struct DecksGrammar;

/// `Decks.log` 词法器。
pub type DecksLexer<'a> = Lexer<'a, DecksGrammar>;

/// `Decks.log` 词法。
pub fn lex_decks<'a>(bytes: &'a [u8], clock: &SessionClock) -> DecksLexer<'a> {
    Lexer::new(bytes, clock)
}

impl Grammar for DecksGrammar {
    type Event<'a> = DecksEvent<'a>;
    const SOURCE: SourceFile = SourceFile::Decks;
    const PREFIX: &'static [u8] = b"I ";

    fn keep(_content: &[u8]) -> bool {
        true
    }

    fn parse(c: &str) -> DecksEvent<'_> {
        if c.starts_with(FINDING) {
            DecksEvent::FindingGame
        } else if let Some(name) = c.strip_prefix("### ") {
            DecksEvent::DeckName(name)
        } else if c.starts_with('#') {
            DecksEvent::Comment(c)
        } else if c.is_empty() {
            DecksEvent::Empty
        } else {
            DecksEvent::Text(c)
        }
    }
}

/// 一个 `Finding Game With Deck:` 块。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundDeck<'a> {
    /// `Finding Game With Deck:` 行。
    pub at: LineRef,
    /// `Finding Game With Deck:` 行的时间（旧版按它匹配对局）。
    pub time: LogTime,
    /// 卡组名（没有 `### ` 行时为空）。
    pub name: &'a str,
    /// deckstring 原文。
    pub deck_string: &'a str,
    /// deckstring 所在行。
    pub deck_string_at: LineRef,
}

/// 照抄 `OracleDecks.findingBlocks`：`Finding Game With Deck:` 之后至多 4 行里，`### ` 行取名字、
/// 其余 `#` 行跳过，第一个非空的其他行就是 deckstring。
pub fn finding_blocks<'a>(lines: &[Line<'a, DecksEvent<'a>>]) -> Vec<FoundDeck<'a>> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.event != DecksEvent::FindingGame {
            continue;
        }
        let mut name = "";
        for next in lines.iter().take(i + 5).skip(i + 1) {
            match next.event {
                DecksEvent::DeckName(n) => name = n,
                DecksEvent::Comment(_) | DecksEvent::Empty => {}
                DecksEvent::FindingGame | DecksEvent::Text(_) => {
                    out.push(FoundDeck {
                        at: line.at,
                        time: line.time,
                        name,
                        deck_string: next.content,
                        deck_string_at: next.at,
                    });
                    break;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks() {
        let log = "I 00:31:36.0273070 Finding Game With Deck:\n\
I 00:31:36.0273070 ### 20 暗\n\
I 00:31:36.0273070 # Deck ID: 9598866811\n\
I 00:31:36.0273070 AAEBAYfhBhQe\n\
I 00:31:58.5440160 Finding Game With Deck:\n\
I 00:31:58.5440160 # Deck ID: 1\n\
I 00:31:58.5440160 AAEC\n";
        let lines: Vec<_> = lex_decks(log.as_bytes(), &SessionClock::without_start())
            .map(Result::unwrap)
            .collect();
        let found = finding_blocks(&lines);
        assert_eq!(found.len(), 2);
        assert_eq!(
            (found[0].name, found[0].deck_string),
            ("20 暗", "AAEBAYfhBhQe")
        );
        assert_eq!(found[0].at.line_no, 1);
        assert_eq!(found[0].deck_string_at.line_no, 4);
        assert_eq!((found[1].name, found[1].deck_string), ("", "AAEC"));
    }
}
