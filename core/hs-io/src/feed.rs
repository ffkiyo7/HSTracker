//! 会话层喂法（T2-09 §3.4）：从 4 份日志的归并行里实时推出引擎要的会话输入——排队态、绑哪副卡组、
//! MatchInfo——不看后面的行、不按局切分，炉石连开多局时一路喂下去即可。
//!
//! 规则（`GameNetLogger.log` 旧版不读，排队态规则由新版自定，记在 `docs/rewrite/status.md`「待你过目」）：
//! - **卡组**：照抄 `OracleDecks.findingBlocks` 拼出 `Finding Game With Deck:` 块（之后至多 4 行，
//!   `### ` 取名、其余 `#` 行与空行跳过，第一个其他行是 deckstring）。对局入口（`Gameplay.Start`，
//!   且没有进行中的对局）处绑定「上一局 `STATE=COMPLETE` 之后最近的一块」，没有就解绑——与导出器
//!   `gm7Deck` 的时间窗 `(上一局最后一行, 本局 CREATE_GAME]` 等价（上一局截断时除外，见下）。
//! - **排队态**：`GameMgr.ChangeFindGameState()` 每次变化给一次 [`FeedAction::QueueState`]，附当时可绑的
//!   卡组；`SERVER_GAME_STARTED → INVALID`（配上对局、正在进）不给，排队态保持到引擎开局；其余
//!   `→ INVALID`（取消等）照给，引擎据此回到 `Idle`。
//! - **MatchInfo**：本局首段 `GameState.DebugPrintGame() - PlayerID=n, PlayerName=…` 两行，按导出器
//!   `matchInfo` 规则定我方（一方是 `UNKNOWN HUMAN PLAYER` 时取另一方，否则取名字等于配置里我方名字的
//!   一方）；在 `LoadingScreen.OnSceneLoaded … currMode=GAMEPLAY`（且 prevMode 不是 GAMEPLAY）与
//!   `MulliganManager.HandleGameStart() - IsPastBeginPhase()=True` 两个时机给出。
//!
//! 已知边界：上一局没有 `STATE=COMPLETE` 就开了新局（日志截断）时，新局的 `Gameplay.Start` 会被当成
//! 重连入口，不换卡组、不清玩家名；GM7 语料里真 LoadingScreen 开局的会话没有这种情况。

use hs_log::{DecksEvent, GameNetEvent, TimelineLine};
use hs_model::{LineRef, LogTime};

use crate::session::SessionLine;

/// 匿名人类玩家的占位名。
pub const UNKNOWN_HUMAN_PLAYER: &str = "UNKNOWN HUMAN PLAYER";

/// 喂法配置。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedConfig {
    /// 我方玩家名（BattleTag）。双方都是具名玩家时靠它分辨我方；不给时这类对局不出 MatchInfo。
    pub local_player_name: Option<String>,
}

/// 一块 `Finding Game With Deck:`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundDeckOwned {
    /// `Finding Game With Deck:` 行。
    pub at: LineRef,
    /// 该行时间。
    pub time: LogTime,
    /// 卡组名（没有 `### ` 行时为空）。
    pub name: String,
    /// deckstring 行原文。
    pub deck_string: String,
}

/// 由日志补齐的 MatchInfo。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchPlayers {
    /// 我方 PlayerID。
    pub local_id: u8,
    /// 我方名字。
    pub local_name: String,
    /// 对手 PlayerID。
    pub opponent_id: u8,
    /// 对手名字（匿名为空串）。
    pub opponent_name: String,
}

/// 要送进引擎的会话输入。时间轴行（Power / LoadingScreen）的动作要在**该行喂进引擎之后**执行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedAction {
    /// 排队阶段变化（引擎只在不在对局时理会）。
    QueueState {
        /// `state:` 原文
        find_game_state: String,
        /// 此刻可绑的卡组。
        deck: Option<FoundDeckOwned>,
    },
    /// 对局入口：绑定（或解绑）卡组。
    BindDeck(Option<FoundDeckOwned>),
    /// MatchInfo。
    MatchInfo(MatchPlayers),
}

#[derive(Debug, Clone)]
struct PendingFinding {
    at: LineRef,
    time: LogTime,
    name: String,
    /// 还能看的后续行数（导出器看 `i+1 ..= i+4`）。
    remaining: u8,
}

/// 会话层喂法状态机。纯值、确定性，不读文件、不读时钟。
#[derive(Debug, Clone, Default)]
pub struct SessionFeeder {
    config: FeedConfig,
    pending: Option<PendingFinding>,
    latest_deck: Option<FoundDeckOwned>,
    /// 上一局 `STATE=COMPLETE` 行的时间：只有比它晚的卡组块才算本局的。
    deck_floor: Option<LogTime>,
    /// 见过 GameState `CREATE_GAME`、还没见 `STATE=COMPLETE`。
    game_open: bool,
    /// 本局首段的 `(PlayerID, PlayerName)`。
    players: Vec<(u8, String)>,
}

impl SessionFeeder {
    /// 新会话（炉石启动 / 会话目录轮转时换一个新的）。
    pub fn new(config: FeedConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// 当前可绑的卡组（上一局结束之后最近的一块）。
    pub fn candidate_deck(&self) -> Option<&FoundDeckOwned> {
        self.latest_deck
            .as_ref()
            .filter(|d| self.deck_floor.is_none_or(|f| f < d.time))
    }

    /// 是否在对局中（见过 `CREATE_GAME`、还没 `COMPLETE`）。
    pub const fn game_open(&self) -> bool {
        self.game_open
    }

    /// 看一行，返回要执行的动作（时间轴行：在该行喂进引擎之后执行）。
    pub fn on_line(&mut self, line: &SessionLine<'_>) -> Vec<FeedAction> {
        match line {
            SessionLine::Decks(l) => {
                self.on_decks(l.at, l.time, &l.event, l.content);
                Vec::new()
            }
            SessionLine::GameNet(l) => match l.event {
                GameNetEvent::FindGameState { state, previous } => {
                    if state == "INVALID" && previous == "SERVER_GAME_STARTED" {
                        return Vec::new();
                    }
                    vec![FeedAction::QueueState {
                        find_game_state: state.to_owned(),
                        deck: self.candidate_deck().cloned(),
                    }]
                }
                GameNetEvent::Unknown(_) => Vec::new(),
            },
            SessionLine::Power(_) | SessionLine::LoadingScreen(_) => match line.as_timeline() {
                Some(t) => self.on_timeline(&t),
                None => Vec::new(),
            },
        }
    }

    fn on_decks(&mut self, at: LineRef, time: LogTime, ev: &DecksEvent<'_>, content: &str) {
        // 先让上一块吃这一行（`FindingGame` 行本身也能当 deckstring，照抄导出器）。
        if let Some(mut p) = self.pending.take() {
            match *ev {
                DecksEvent::DeckName(n) => {
                    p.name = n.to_owned();
                    p.remaining -= 1;
                    if p.remaining > 0 {
                        self.pending = Some(p);
                    }
                }
                DecksEvent::Comment(_) | DecksEvent::Empty => {
                    p.remaining -= 1;
                    if p.remaining > 0 {
                        self.pending = Some(p);
                    }
                }
                DecksEvent::FindingGame | DecksEvent::Text(_) => {
                    self.latest_deck = Some(FoundDeckOwned {
                        at: p.at,
                        time: p.time,
                        name: p.name,
                        deck_string: content.to_owned(),
                    });
                }
            }
        }
        if matches!(ev, DecksEvent::FindingGame) {
            self.pending = Some(PendingFinding {
                at,
                time,
                name: String::new(),
                remaining: 4,
            });
        }
    }

    fn on_timeline(&mut self, line: &TimelineLine<'_>) -> Vec<FeedAction> {
        let mut out = Vec::new();
        match line {
            TimelineLine::Power(l) => {
                let c = l.content;
                if c.starts_with("GameState.DebugPrintPower() - CREATE_GAME") {
                    if !self.game_open {
                        self.players.clear();
                    }
                    self.game_open = true;
                } else if c.starts_with("PowerTaskList.DebugPrintPower")
                    && c.contains("TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE")
                {
                    self.game_open = false;
                    self.deck_floor = Some(l.time);
                } else if self.game_open
                    && self.players.len() < 2
                    && let Some(pos) = c.find("GameState.DebugPrintGame() - PlayerID=")
                {
                    // 照抄 `OracleStructure.games` 的切法。
                    let rest = &c[pos + "GameState.DebugPrintGame() - PlayerID=".len()..];
                    let mut parts = rest.split(", PlayerName=");
                    if let (Some(id), Some(name), None) = (parts.next(), parts.next(), parts.next())
                        && let Ok(id) = id.parse::<u8>()
                    {
                        self.players.push((id, name.trim().to_owned()));
                    }
                }
            }
            TimelineLine::LoadingScreen(l) => {
                let c = l.content;
                if c.contains("Gameplay.Start") && !self.game_open {
                    out.push(FeedAction::BindDeck(self.candidate_deck().cloned()));
                }
                let trigger = (c.starts_with("LoadingScreen.OnSceneLoaded")
                    && c.contains("currMode=GAMEPLAY")
                    && !c.contains("prevMode=GAMEPLAY"))
                    || (c.starts_with("MulliganManager.HandleGameStart")
                        && c.contains("IsPastBeginPhase()=True"));
                if trigger && let Some(info) = self.match_players() {
                    out.push(FeedAction::MatchInfo(info));
                }
            }
        }
        out
    }

    /// 照抄 `OracleReplayer.matchInfo`。
    fn match_players(&self) -> Option<MatchPlayers> {
        let [a, b] = &self.players[..] else {
            return None;
        };
        let (local, other) = if a.1 == UNKNOWN_HUMAN_PLAYER && b.1 != UNKNOWN_HUMAN_PLAYER {
            (b, a)
        } else if b.1 == UNKNOWN_HUMAN_PLAYER && a.1 != UNKNOWN_HUMAN_PLAYER {
            (a, b)
        } else if let Some(me) = self.config.local_player_name.as_deref()
            && (a.1 == me || b.1 == me)
        {
            if a.1 == me { (a, b) } else { (b, a) }
        } else {
            return None;
        };
        Some(MatchPlayers {
            local_id: local.0,
            local_name: local.1.clone(),
            opponent_id: other.0,
            opponent_name: if other.1 == UNKNOWN_HUMAN_PLAYER {
                String::new()
            } else {
                other.1.clone()
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionLine;
    use hs_log::{SessionClock, lex_decks, lex_game_net, lex_loading_screen, lex_power};

    fn feed_all(f: &mut SessionFeeder, lines: &[SessionLine<'_>]) -> Vec<FeedAction> {
        lines.iter().flat_map(|l| f.on_line(l)).collect()
    }

    #[test]
    fn finding_blocks_match_hs_log() {
        let log = "I 00:31:36.0273070 Finding Game With Deck:\n\
I 00:31:36.0273070 ### 20 暗\n\
I 00:31:36.0273070 # Deck ID: 9598866811\n\
I 00:31:36.0273070 AAEBAYfhBhQe\n\
I 00:31:58.5440160 Finding Game With Deck:\n\
I 00:31:58.5440160 # Deck ID: 1\n\
I 00:31:58.5440160 # a\n\
I 00:31:58.5440160 # b\n\
I 00:31:58.5440160 # c\n\
I 00:31:58.5440160 AAEC\n\
I 00:32:00.0000000 Finding Game With Deck:\n\
I 00:32:00.0000000 Finding Game With Deck:\n\
I 00:32:00.0000000 AAED\n";
        let clock = SessionClock::without_start();
        let lines: Vec<_> = lex_decks(log.as_bytes(), &clock)
            .map(Result::unwrap)
            .collect();
        let want = hs_log::finding_blocks(&lines);
        let mut f = SessionFeeder::default();
        let mut got = Vec::new();
        for l in &lines {
            let before = f.latest_deck.clone();
            f.on_line(&SessionLine::Decks(*l));
            if f.latest_deck != before {
                got.push(f.latest_deck.clone().unwrap());
            }
        }
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(&want) {
            assert_eq!(
                (g.at, g.time, g.name.as_str(), g.deck_string.as_str()),
                (w.at, w.time, w.name, w.deck_string)
            );
        }
    }

    #[test]
    fn queue_deck_bind_and_match_info() {
        let clock = SessionClock::without_start();
        let decks = "I 10:00:00.0000000 Finding Game With Deck:\nI 10:00:00.0000000 ### A\nI 10:00:00.0000000 AAEA\n";
        let net = "I 10:00:00.0000000 GameMgr.ChangeFindGameState() - state: CLIENT_STARTED, previous state: INVALID\n\
I 10:00:09.0000000 GameMgr.ChangeFindGameState() - state: SERVER_GAME_STARTED, previous state: SERVER_GAME_CONNECTING\n\
I 10:00:09.0000000 GameMgr.ChangeFindGameState() - state: INVALID, previous state: SERVER_GAME_STARTED\n";
        let ls = "D 10:00:10.0000000 Gameplay.Start()\n\
D 10:00:12.0000000 LoadingScreen.OnSceneLoaded() - prevMode=TOURNAMENT currMode=GAMEPLAY\n";
        let power = "D 10:00:11.0000000 GameState.DebugPrintPower() - CREATE_GAME\n\
D 10:00:11.0000000 GameState.DebugPrintGame() - PlayerID=1, PlayerName=Me#1\n\
D 10:00:11.0000000 GameState.DebugPrintGame() - PlayerID=2, PlayerName=You#2\n\
D 10:20:00.0000000 PowerTaskList.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=STATE value=COMPLETE \n";
        let d: Vec<_> = lex_decks(decks.as_bytes(), &clock)
            .map(Result::unwrap)
            .collect();
        let n: Vec<_> = lex_game_net(net.as_bytes(), &clock)
            .map(Result::unwrap)
            .collect();
        let l: Vec<_> = lex_loading_screen(ls.as_bytes(), &clock)
            .map(Result::unwrap)
            .collect();
        let p: Vec<_> = lex_power(power.as_bytes(), &clock)
            .map(Result::unwrap)
            .collect();
        let mut f = SessionFeeder::new(FeedConfig {
            local_player_name: Some("Me#1".into()),
        });
        let mut lines: Vec<SessionLine<'_>> = d.iter().map(|x| SessionLine::Decks(*x)).collect();
        lines.extend(n.iter().map(|x| SessionLine::GameNet(*x)));
        lines.push(SessionLine::LoadingScreen(l[0]));
        lines.extend(p[..3].iter().map(|x| SessionLine::Power(*x)));
        lines.push(SessionLine::LoadingScreen(l[1]));
        let acts = feed_all(&mut f, &lines);
        assert_eq!(acts.len(), 4, "{acts:?}");
        assert!(
            matches!(&acts[0], FeedAction::QueueState { find_game_state, deck: Some(dk) } if find_game_state == "CLIENT_STARTED" && dk.name == "A" && dk.deck_string == "AAEA")
        );
        assert!(
            matches!(&acts[1], FeedAction::QueueState { find_game_state, .. } if find_game_state == "SERVER_GAME_STARTED")
        );
        assert!(matches!(&acts[2], FeedAction::BindDeck(Some(dk)) if dk.name == "A"));
        assert_eq!(
            acts[3],
            FeedAction::MatchInfo(MatchPlayers {
                local_id: 1,
                local_name: "Me#1".into(),
                opponent_id: 2,
                opponent_name: "You#2".into()
            })
        );
        assert!(f.game_open());
        // 局末之后旧卡组不再可绑；下一局入口解绑
        assert!(f.on_line(&SessionLine::Power(p[3])).is_empty());
        assert!(!f.game_open() && f.candidate_deck().is_none());
        assert_eq!(
            f.on_line(&SessionLine::LoadingScreen(l[0])),
            vec![FeedAction::BindDeck(None)]
        );
        // 没配我方名字、双方具名：不出 MatchInfo
        let mut f2 = SessionFeeder::default();
        for x in &p[..3] {
            f2.on_line(&SessionLine::Power(*x));
        }
        assert!(f2.on_line(&SessionLine::LoadingScreen(l[1])).is_empty());
    }
}
