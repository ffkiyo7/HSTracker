//! 会话时钟：跨日判定需要的会话开始时刻。

/// 会话上下文：会话开始时刻（当天秒数）。
///
/// 跨日规则照抄 `OracleTimeline.read`：每个文件独立计天数；比上一条保留行早 12 小时以上算进入
/// 下一天；文件第一条保留行早于会话开始时刻，也算下一天。没有会话开始时刻（fixture）时只用前一条。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionClock {
    /// 会话开始时刻（当天秒数）；fixture 没有。
    pub session_start_secs: Option<u32>,
}

impl SessionClock {
    /// 没有会话开始时刻（fixture）。
    pub const fn without_start() -> Self {
        Self {
            session_start_secs: None,
        }
    }

    /// 由会话目录名 `Hearthstone_YYYY_MM_DD_HH_MM_SS` 解析，同 `GoldenOracleExporter.sessionStart`：
    /// 按 `_` 切分后能解析成整数的段恰好 6 个。返回 `(年, 月, 日)` 与时钟。
    pub fn from_session_dir(name: &str) -> Option<((i64, i64, i64), Self)> {
        let parts: Vec<i64> = name.split('_').filter_map(crate::num::swift_int).collect();
        let [y, mo, d, h, mi, s] = parts[..] else {
            return None;
        };
        let secs = h * 3600 + mi * 60 + s;
        Some((
            (y, mo, d),
            Self {
                session_start_secs: u32::try_from(secs).ok(),
            },
        ))
    }
}

/// 单个文件的跨日状态机。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DayCounter {
    start: Option<i64>,
    previous: Option<i64>,
    day: u16,
}

impl DayCounter {
    pub(crate) fn new(clock: &SessionClock) -> Self {
        Self {
            start: clock.session_start_secs.map(i64::from),
            previous: None,
            day: 0,
        }
    }

    /// 天数固定为 `day`：`previous` 取极小值，任何当天秒数都不会比它早 12 小时以上，不进位。
    pub(crate) const fn pinned(day: u16) -> Self {
        Self {
            start: None,
            previous: Some(i64::MIN / 2),
            day,
        }
    }

    /// 喂入一条保留行的当天秒数，返回它所在的天数偏移。
    pub(crate) fn advance(&mut self, secs: i64) -> u16 {
        match self.previous {
            Some(prev) => {
                if secs < prev - 12 * 3600 {
                    self.day = self.day.saturating_add(1);
                }
            }
            None => {
                if let Some(start) = self.start
                    && secs < start
                {
                    self.day = self.day.saturating_add(1);
                }
            }
        }
        self.previous = Some(secs);
        self.day
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_dir() {
        let (date, c) = SessionClock::from_session_dir("Hearthstone_2026_12_03_23_55_37").unwrap();
        assert_eq!(date, (2026, 12, 3));
        assert_eq!(c.session_start_secs, Some(23 * 3600 + 55 * 60 + 37));
        assert!(SessionClock::from_session_dir("Hearthstone_2026_12_03").is_none());
        assert!(SessionClock::from_session_dir("RedDragon").is_none());
    }

    #[test]
    fn rollover() {
        let clock = SessionClock {
            session_start_secs: Some(23 * 3600),
        };
        let mut d = DayCounter::new(&clock);
        assert_eq!(d.advance(23 * 3600 + 10), 0);
        assert_eq!(d.advance(10), 1); // 跨午夜
        assert_eq!(d.advance(5), 1); // 回退不到 12 小时不进位
        assert_eq!(d.advance(13 * 3600), 1);
        assert_eq!(d.advance(0), 2); // 比上一行早 13 小时
        // 首行早于会话开始：第二天
        let mut d = DayCounter::new(&clock);
        assert_eq!(d.advance(60), 1);
        // fixture：首行不判
        let mut d = DayCounter::new(&SessionClock::without_start());
        assert_eq!(d.advance(60), 0);
    }
}
