//! `GameNetLogger.log` 词法：命名空间前缀 `I `，只认 `GameMgr.ChangeFindGameState()` 状态行
//! （blueprint §3.2，给 T2-09 的排队态用；旧版不读这个文件，规则由新版自定）。

use hs_model::SourceFile;

use crate::clock::SessionClock;
use crate::scan::{Grammar, Lexer};
use crate::text::FastSplit;

const PREFIX: &str = "GameMgr.ChangeFindGameState()";

/// `GameNetLogger.log` 的词法事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameNetEvent<'a> {
    /// `GameMgr.ChangeFindGameState() - state: X, previous state: Y`
    FindGameState {
        /// `state:`
        state: &'a str,
        /// `previous state:`
        previous: &'a str,
    },
    /// 通过过滤但不认识的行。
    Unknown(&'a str),
}

/// `GameNetLogger.log` 语法。
#[derive(Debug, Clone, Copy)]
pub struct GameNetGrammar;

/// `GameNetLogger.log` 词法器。
pub type GameNetLexer<'a> = Lexer<'a, GameNetGrammar>;

/// `GameNetLogger.log` 词法。
pub fn lex_game_net<'a>(bytes: &'a [u8], clock: &SessionClock) -> GameNetLexer<'a> {
    Lexer::new(bytes, clock)
}

impl Grammar for GameNetGrammar {
    type Event<'a> = GameNetEvent<'a>;
    const SOURCE: SourceFile = SourceFile::GameNet;
    const PREFIX: &'static [u8] = b"I ";

    fn keep(content: &[u8]) -> bool {
        content.starts_with(PREFIX.as_bytes())
    }

    fn parse(c: &str) -> GameNetEvent<'_> {
        let parsed = c
            .strip_prefix(PREFIX)
            .and_then(|r| r.strip_prefix(" - state: "))
            .and_then(|r| r.fsplit(", previous state: "));
        match parsed {
            Some((state, previous)) => GameNetEvent::FindGameState {
                state,
                previous: previous.trim_end_matches(' '),
            },
            None => GameNetEvent::Unknown(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_game_state() {
        let log = b"I 00:31:36.0273070 GameMgr.ChangeFindGameState() - state: BNET_QUEUE_DELAYED, previous state: CLIENT_STARTED\n\
I 00:31:36.0273070 Network.Foo() - bar baz\n";
        let lines: Vec<_> = lex_game_net(log, &SessionClock::without_start())
            .map(Result::unwrap)
            .collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].event,
            GameNetEvent::FindGameState {
                state: "BNET_QUEUE_DELAYED",
                previous: "CLIENT_STARTED"
            }
        );
    }
}
