//! `Power.log` 与 `LoadingScreen.log` 按时间归并，照抄 `OracleTimeline.merge`：两边各自保持原序，
//! 时间相同时 Power 在前（`LogReaderManager.readers` 的顺序）。

use std::iter::Peekable;

use hs_model::{LineRef, LogTime};

use crate::Line;
use crate::loading_screen::LoadingScreenEvent;
use crate::power::PowerEvent;

/// 归并后的一行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineLine<'a> {
    /// 来自 `Power.log`
    Power(Line<'a, PowerEvent<'a>>),
    /// 来自 `LoadingScreen.log`
    LoadingScreen(Line<'a, LoadingScreenEvent<'a>>),
}

impl TimelineLine<'_> {
    /// 时间。
    pub const fn time(&self) -> LogTime {
        match self {
            Self::Power(l) => l.time,
            Self::LoadingScreen(l) => l.time,
        }
    }

    /// 位置。
    pub const fn at(&self) -> LineRef {
        match self {
            Self::Power(l) => l.at,
            Self::LoadingScreen(l) => l.at,
        }
    }
}

/// 归并迭代器。
pub struct MergeTimeline<P: Iterator, L: Iterator> {
    power: Peekable<P>,
    loading: Peekable<L>,
}

impl<P: Iterator, L: Iterator> std::fmt::Debug for MergeTimeline<P, L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MergeTimeline").finish_non_exhaustive()
    }
}

impl<'a, P, L> Iterator for MergeTimeline<P, L>
where
    P: Iterator<Item = Line<'a, PowerEvent<'a>>>,
    L: Iterator<Item = Line<'a, LoadingScreenEvent<'a>>>,
{
    type Item = TimelineLine<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let take_power = match (self.power.peek(), self.loading.peek()) {
            (None, None) => return None,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            // `!(loading.time < power.time)`：等时 Power 先。
            (Some(p), Some(l)) => l.time >= p.time,
        };
        if take_power {
            self.power.next().map(TimelineLine::Power)
        } else {
            self.loading.next().map(TimelineLine::LoadingScreen)
        }
    }
}

/// 归并两路已通过过滤的行（词法错误行由调用方先处理掉）。
pub fn merge_timeline<'a, P, L>(power: P, loading: L) -> MergeTimeline<P::IntoIter, L::IntoIter>
where
    P: IntoIterator<Item = Line<'a, PowerEvent<'a>>>,
    L: IntoIterator<Item = Line<'a, LoadingScreenEvent<'a>>>,
{
    MergeTimeline {
        power: power.into_iter().peekable(),
        loading: loading.into_iter().peekable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SessionClock, lex_loading_screen, lex_power};

    #[test]
    fn equal_times_power_first() {
        let power = b"D 10:00:00.0000000 GameState.DebugPrintPower() - CREATE_GAME\n\
D 10:00:02.0000000 GameState.DebugPrintPower() - BLOCK_END\n";
        let loading = b"D 10:00:00.0000000 Gameplay.Start()\n\
D 10:00:01.0000000 Gameplay.Awake()\n\
D 10:00:02.0000000 Gameplay.Unload()\n";
        let c = SessionClock::without_start();
        let merged: Vec<_> = merge_timeline(
            lex_power(power, &c).map(Result::unwrap),
            lex_loading_screen(loading, &c).map(Result::unwrap),
        )
        .map(|l| (l.at().source, l.at().line_no))
        .collect();
        use hs_model::SourceFile::{LoadingScreen as L, Power as P};
        assert_eq!(merged, [(P, 1), (L, 1), (L, 2), (P, 2), (L, 3)]);
    }
}
