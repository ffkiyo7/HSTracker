//! 跨日单调的日志时间轴。

/// 日志行时间：会话首日起的天数偏移 + 当天的纳秒数。不依赖时区。
///
/// 旧版 `LogDate` 比较的是「整秒日期 + 原样整数小数」；日志小数恒为 7 位（100 ns），此时
/// `nanos_of_day = 秒 × 10⁹ + 小数 × 100` 与旧版比较顺序一致。非 7 位小数由词法器计为异常。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct LogTime {
    /// 相对会话首日（目录名日期；fixture 为文件日期）的天数。
    pub day_offset: u16,
    /// 当天 0 点起的纳秒数。
    pub nanos_of_day: u64,
}

impl LogTime {
    /// 由天数、当天秒数与 7 位小数（单位 100 ns）组成。
    pub const fn new(day_offset: u16, secs_of_day: u32, frac_100ns: u32) -> Self {
        Self {
            day_offset,
            nanos_of_day: secs_of_day as u64 * 1_000_000_000 + frac_100ns as u64 * 100,
        }
    }

    /// 当天秒数（整数部分）。
    pub const fn secs_of_day(self) -> u32 {
        (self.nanos_of_day / 1_000_000_000) as u32
    }

    /// 小数部分（单位 100 ns，即日志里的 7 位小数）。
    pub const fn frac_100ns(self) -> u32 {
        ((self.nanos_of_day % 1_000_000_000) / 100) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::LogTime;

    #[test]
    fn ordering_is_day_then_time() {
        let a = LogTime::new(0, 86_399, 9_999_999);
        let b = LogTime::new(1, 0, 0);
        assert!(a < b);
        assert!(LogTime::new(0, 5, 1) > LogTime::new(0, 5, 0));
        let t = LogTime::new(0, 3_600, 572_520);
        assert_eq!((t.secs_of_day(), t.frac_100ns()), (3_600, 572_520));
    }
}
