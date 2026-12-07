//! 热路径用的子串查找：标准库 `str::split_once(&str)` 每次都要构造双向搜索器，对百字节的短行
//! 太重；`memchr` 对几十字节的距离也不划算。这里直接逐字节比首字节、再逐字节比较余下部分。
//! 针（needle）一律是非空 ASCII，切出的下标必然落在字符边界上。

#[inline]
fn matches_at(hb: &[u8], at: usize, nb: &[u8]) -> bool {
    hb.len() - at >= nb.len() && hb[at..at + nb.len()].iter().zip(nb).all(|(a, b)| a == b)
}

/// 第一次出现的位置。
#[inline]
pub(crate) fn find(h: &str, n: &str) -> Option<usize> {
    let (hb, nb) = (h.as_bytes(), n.as_bytes());
    let first = *nb.first()?;
    (0..hb.len()).find(|&i| hb[i] == first && matches_at(hb, i, nb))
}

/// 最后一次出现的位置。
#[inline]
pub(crate) fn rfind(h: &str, n: &str) -> Option<usize> {
    let (hb, nb) = (h.as_bytes(), n.as_bytes());
    let first = *nb.first()?;
    (0..hb.len())
        .rev()
        .find(|&i| hb[i] == first && matches_at(hb, i, nb))
}

/// `str::split_once` 的快速版本。
pub(crate) trait FastSplit<'a> {
    /// 按第一次出现切开。
    fn fsplit(self, n: &str) -> Option<(&'a str, &'a str)>;
    /// 按最后一次出现切开。
    fn frsplit(self, n: &str) -> Option<(&'a str, &'a str)>;
}

impl<'a> FastSplit<'a> for &'a str {
    #[inline]
    fn fsplit(self, n: &str) -> Option<(&'a str, &'a str)> {
        let i = find(self, n)?;
        Some((&self[..i], &self[i + n.len()..]))
    }

    #[inline]
    fn frsplit(self, n: &str) -> Option<(&'a str, &'a str)> {
        let i = rfind(self, n)?;
        Some((&self[..i], &self[i + n.len()..]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds() {
        assert_eq!(find("a tag=1 tag=2", " tag="), Some(1));
        assert_eq!(rfind("a tag=1 tag=2", " tag="), Some(7));
        assert_eq!(find("abc", " x"), None);
        assert_eq!(rfind("", " x"), None);
        assert_eq!("k= v= w".fsplit("="), Some(("k", " v= w")));
        assert_eq!("k= v= w".frsplit("="), Some(("k= v", " w")));
        assert_eq!("名字 id=3".frsplit(" id="), Some(("名字", "3")));
    }
}
