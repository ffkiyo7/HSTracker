//! `LoadingScreen.log` 词法。行过滤逐字照抄 `LogReaderManager.swift:107-109`：内容以
//! `LoadingScreen.OnSceneLoaded`、`Gameplay`、`LoadingScreen.OnScenePreUnload`、
//! `MulliganManager.HandleGameStart` 开头。语法对照 `LoadingScreenHandler.swift`。

use hs_model::SourceFile;

use crate::clock::SessionClock;
use crate::scan::{Grammar, Lexer};
use crate::text::FastSplit;

/// `LoadingScreen.log` 的词法事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadingScreenEvent<'a> {
    /// `LoadingScreen.OnSceneLoaded() - prevMode=X currMode=Y`
    SceneLoaded {
        /// `prevMode=`
        prev_mode: &'a str,
        /// `currMode=`
        curr_mode: &'a str,
    },
    /// `LoadingScreen.OnSceneLoaded() - <其他>`（`END - …`、`m_assetLoadStartTimestamp=…`）
    SceneLoadedOther(&'a str),
    /// `LoadingScreen.OnScenePreUnload() - prevMode=X nextMode=Y m_phase=Z`
    ScenePreUnload {
        /// `prevMode=`
        prev_mode: &'a str,
        /// `nextMode=`
        next_mode: &'a str,
        /// `m_phase=`
        phase: &'a str,
    },
    /// `MulliganManager.HandleGameStart() - <键>=<值>`（`IsPastBeginPhase()=True` 等）
    MulliganGameStart {
        /// 键（如 `IsPastBeginPhase()`）
        key: &'a str,
        /// 值（如 `True`）
        value: &'a str,
    },
    /// `Gameplay.<方法>()[ - <正文>]`
    Gameplay {
        /// 方法名（如 `Start`）
        method: &'a str,
        /// ` - ` 之后的正文
        body: Option<&'a str>,
    },
    /// 通过过滤但不认识的行。
    Unknown(&'a str),
}

/// `LoadingScreen.log` 语法。
#[derive(Debug, Clone, Copy)]
pub struct LoadingScreenGrammar;

/// `LoadingScreen.log` 词法器。
pub type LoadingScreenLexer<'a> = Lexer<'a, LoadingScreenGrammar>;

/// `LoadingScreen.log` 词法。
pub fn lex_loading_screen<'a>(bytes: &'a [u8], clock: &SessionClock) -> LoadingScreenLexer<'a> {
    Lexer::new(bytes, clock)
}

const FILTERS: [&str; 4] = [
    "LoadingScreen.OnSceneLoaded",
    "Gameplay",
    "LoadingScreen.OnScenePreUnload",
    "MulliganManager.HandleGameStart",
];

impl Grammar for LoadingScreenGrammar {
    type Event<'a> = LoadingScreenEvent<'a>;
    const SOURCE: SourceFile = SourceFile::LoadingScreen;
    const PREFIX: &'static [u8] = b"D ";

    fn keep(content: &[u8]) -> bool {
        FILTERS.iter().any(|f| content.starts_with(f.as_bytes()))
    }

    fn parse(content: &str) -> LoadingScreenEvent<'_> {
        parse(content).unwrap_or(LoadingScreenEvent::Unknown(content))
    }
}

fn parse(c: &str) -> Option<LoadingScreenEvent<'_>> {
    if let Some(b) = c.strip_prefix("LoadingScreen.OnSceneLoaded() - ") {
        let b = b.trim_end_matches(' ');
        if let Some(r) = b.strip_prefix("prevMode=")
            && let Some((prev_mode, curr_mode)) = r.fsplit(" currMode=")
        {
            return Some(LoadingScreenEvent::SceneLoaded {
                prev_mode,
                curr_mode,
            });
        }
        return Some(LoadingScreenEvent::SceneLoadedOther(b));
    }
    if let Some(b) = c.strip_prefix("LoadingScreen.OnScenePreUnload() - prevMode=") {
        let (prev_mode, r) = b.fsplit(" nextMode=")?;
        let (next_mode, phase) = r.fsplit(" m_phase=")?;
        return Some(LoadingScreenEvent::ScenePreUnload {
            prev_mode,
            next_mode,
            phase: phase.trim_end_matches(' '),
        });
    }
    if let Some(b) = c.strip_prefix("MulliganManager.HandleGameStart() - ") {
        let (key, value) = b.trim_end_matches(' ').split_once('=')?;
        return Some(LoadingScreenEvent::MulliganGameStart { key, value });
    }
    let r = c.strip_prefix("Gameplay.")?;
    let (method, rest) = r.fsplit("()")?;
    if method.is_empty()
        || !method
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    let rest = rest.trim_end_matches(' ');
    let body = if rest.is_empty() {
        None
    } else {
        Some(rest.strip_prefix(" - ")?)
    };
    Some(LoadingScreenEvent::Gameplay { method, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(c: &str) -> LoadingScreenEvent<'_> {
        LoadingScreenGrammar::parse(c)
    }

    #[test]
    fn shapes() {
        assert_eq!(
            ev("LoadingScreen.OnSceneLoaded() - prevMode=HUB currMode=GAMEPLAY"),
            LoadingScreenEvent::SceneLoaded {
                prev_mode: "HUB",
                curr_mode: "GAMEPLAY"
            }
        );
        assert_eq!(
            ev("LoadingScreen.OnSceneLoaded() - END - INVALID != Phase.WAITING_FOR_SCENE_LOAD"),
            LoadingScreenEvent::SceneLoadedOther("END - INVALID != Phase.WAITING_FOR_SCENE_LOAD")
        );
        assert_eq!(
            ev("LoadingScreen.OnScenePreUnload() - prevMode=LOGIN nextMode=HUB m_phase=INVALID"),
            LoadingScreenEvent::ScenePreUnload {
                prev_mode: "LOGIN",
                next_mode: "HUB",
                phase: "INVALID"
            }
        );
        assert_eq!(
            ev("MulliganManager.HandleGameStart() - IsPastBeginPhase()=True"),
            LoadingScreenEvent::MulliganGameStart {
                key: "IsPastBeginPhase()",
                value: "True"
            }
        );
        assert_eq!(
            ev("Gameplay.Start()"),
            LoadingScreenEvent::Gameplay {
                method: "Start",
                body: None
            }
        );
        assert_eq!(
            ev("Gameplay.OnPowerHistory() - powerList=3"),
            LoadingScreenEvent::Gameplay {
                method: "OnPowerHistory",
                body: Some("powerList=3")
            }
        );
        assert_eq!(ev("GameplayX"), LoadingScreenEvent::Unknown("GameplayX"));
        assert!(LoadingScreenGrammar::keep(b"Gameplay.Start()"));
        assert!(!LoadingScreenGrammar::keep(b"LoadingScreen.Foo()"));
    }
}
