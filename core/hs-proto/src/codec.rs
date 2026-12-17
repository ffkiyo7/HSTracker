//! 编解码运行时：小端写入器、带边界的读取器、基础类型的 [`Encode`] / [`Decode`]。
//!
//! 解码器的安全红线（T2-08 §3.2）：任何畸形 / 截断输入都只返回 [`ProtoError`]，不 panic；
//! 长度前缀先按「每个元素至少 `MIN_SIZE` 字节」对剩余长度做下界检查，不按不可信长度预分配。

use std::fmt;

/// 协议解码错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoError {
    /// 字节不够。
    Truncated {
        /// 还需要的字节数。
        need: usize,
        /// 实际剩余。
        have: usize,
    },
    /// bool 字节不是 0 / 1。
    InvalidBool(u8),
    /// Option 前缀不是 0 / 1。
    InvalidOption(u8),
    /// 枚举 tag 未定义。
    InvalidTag {
        /// 枚举名。
        ty: &'static str,
        /// 读到的 tag。
        tag: u8,
    },
    /// 字符串不是合法 UTF-8。
    InvalidUtf8,
    /// 长度前缀超过剩余字节能容纳的元素数。
    LengthTooLarge {
        /// 声明的元素数。
        len: u64,
        /// 剩余字节。
        remaining: usize,
    },
    /// 解完还有多余字节。
    TrailingBytes(usize),
    /// 快照帧魔数不对。
    BadMagic(u32),
    /// 两端 schema 不一致（协议强握手，不变量 7）。
    SchemaMismatch {
        /// 本端。
        expected: u64,
        /// 对端。
        found: u64,
    },
    /// 帧头目录里的面板切片越界。
    PanelOutOfBounds {
        /// 面板 id。
        panel_id: u16,
    },
    /// 同一面板出现两次。
    DuplicatePanel(u16),
    /// 未知面板 id。
    UnknownPanel(u16),
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { need, have } => write!(f, "字节不够：需要 {need}，剩 {have}"),
            Self::InvalidBool(b) => write!(f, "非法 bool 字节 {b}"),
            Self::InvalidOption(b) => write!(f, "非法 Option 前缀 {b}"),
            Self::InvalidTag { ty, tag } => write!(f, "{ty} 没有 tag {tag}"),
            Self::InvalidUtf8 => f.write_str("字符串不是合法 UTF-8"),
            Self::LengthTooLarge { len, remaining } => {
                write!(f, "长度前缀 {len} 超过剩余 {remaining} 字节")
            }
            Self::TrailingBytes(n) => write!(f, "多出 {n} 字节"),
            Self::BadMagic(m) => write!(f, "快照帧魔数不对：0x{m:08x}"),
            Self::SchemaMismatch { expected, found } => {
                write!(
                    f,
                    "SCHEMA_HASH 不一致：本端 0x{expected:016x}，对端 0x{found:016x}"
                )
            }
            Self::PanelOutOfBounds { panel_id } => write!(f, "面板 {panel_id} 的切片越界"),
            Self::DuplicatePanel(id) => write!(f, "面板 {id} 重复"),
            Self::UnknownPanel(id) => write!(f, "未知面板 {id}"),
        }
    }
}

impl std::error::Error for ProtoError {}

/// 小端写入器。
#[derive(Debug, Default, Clone)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    /// 空写入器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 已写入的字节。
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    /// 取走字节。
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// 已写入的长度。
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// 写 u8。
    pub fn put_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    /// 写原始字节。
    pub fn put_raw(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }

    /// 写长度前缀（u32）。超过 u32 的长度不可能出现在快照里，出现即是调用方 bug。
    pub fn put_len(&mut self, n: usize) {
        let n = u32::try_from(n).expect("协议长度超过 u32");
        self.put_raw(&n.to_le_bytes());
    }

    /// 回填已写位置（帧头目录用）。
    pub(crate) fn patch(&mut self, at: usize, b: &[u8]) {
        self.buf[at..at + b.len()].copy_from_slice(b);
    }
}

/// 带边界的读取器。
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    /// 从切片开头读。
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    /// 剩余字节数。
    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// 取 `n` 字节。
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], ProtoError> {
        if n > self.remaining() {
            return Err(ProtoError::Truncated {
                need: n,
                have: self.remaining(),
            });
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ProtoError> {
        let s = self.take(N)?;
        let mut a = [0; N];
        a.copy_from_slice(s);
        Ok(a)
    }

    /// 读 u8。
    pub fn u8(&mut self) -> Result<u8, ProtoError> {
        Ok(self.array::<1>()?[0])
    }

    /// 读 u16。
    pub fn u16(&mut self) -> Result<u16, ProtoError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    /// 读 u32。
    pub fn u32(&mut self) -> Result<u32, ProtoError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /// 读 u64。
    pub fn u64(&mut self) -> Result<u64, ProtoError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// 读元素数前缀，并按每个元素至少 `min_size` 字节做剩余长度下界检查。
    pub fn count(&mut self, min_size: usize) -> Result<usize, ProtoError> {
        let n = self.u32()?;
        let remaining = self.remaining();
        let n_usize = usize::try_from(n).map_err(|_| ProtoError::LengthTooLarge {
            len: u64::from(n),
            remaining,
        })?;
        if n_usize > remaining / min_size.max(1) {
            return Err(ProtoError::LengthTooLarge {
                len: u64::from(n),
                remaining,
            });
        }
        Ok(n_usize)
    }

    /// 要求已读完。
    pub fn finish(&self) -> Result<(), ProtoError> {
        match self.remaining() {
            0 => Ok(()),
            n => Err(ProtoError::TrailingBytes(n)),
        }
    }
}

/// 编码。
pub trait Encode {
    /// 追加到写入器。
    fn encode(&self, w: &mut Writer);

    /// 编码成独立字节串。
    fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::new();
        self.encode(&mut w);
        w.into_bytes()
    }
}

/// 解码。
pub trait Decode: Sized {
    /// 编码后的最少字节数（长度前缀下界检查用）。
    const MIN_SIZE: usize;

    /// 从读取器解出一个值。
    fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError>;

    /// 从独立字节串解码，必须正好用完全部字节。
    fn from_bytes(b: &[u8]) -> Result<Self, ProtoError> {
        let mut r = Reader::new(b);
        let v = Self::decode(&mut r)?;
        r.finish()?;
        Ok(v)
    }
}

macro_rules! int_codec {
    ($($t:ty => $read:ident),*) => {$(
        impl Encode for $t {
            fn encode(&self, w: &mut Writer) {
                w.put_raw(&self.to_le_bytes());
            }
        }
        impl Decode for $t {
            const MIN_SIZE: usize = size_of::<$t>();
            fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
                r.$read().map(|v| v as $t)
            }
        }
    )*};
}

int_codec!(u8 => u8, u16 => u16, u32 => u32, u64 => u64);

impl Encode for i32 {
    fn encode(&self, w: &mut Writer) {
        w.put_raw(&self.to_le_bytes());
    }
}
impl Decode for i32 {
    const MIN_SIZE: usize = 4;
    fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
        Ok(i32::from_le_bytes(r.array()?))
    }
}

impl Encode for i64 {
    fn encode(&self, w: &mut Writer) {
        w.put_raw(&self.to_le_bytes());
    }
}
impl Decode for i64 {
    const MIN_SIZE: usize = 8;
    fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
        Ok(i64::from_le_bytes(r.array()?))
    }
}

impl Encode for f32 {
    fn encode(&self, w: &mut Writer) {
        w.put_raw(&self.to_bits().to_le_bytes());
    }
}
impl Decode for f32 {
    const MIN_SIZE: usize = 4;
    fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
        Ok(f32::from_bits(r.u32()?))
    }
}

impl Encode for bool {
    fn encode(&self, w: &mut Writer) {
        w.put_u8(u8::from(*self));
    }
}
impl Decode for bool {
    const MIN_SIZE: usize = 1;
    fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
        match r.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            b => Err(ProtoError::InvalidBool(b)),
        }
    }
}

impl Encode for String {
    fn encode(&self, w: &mut Writer) {
        w.put_len(self.len());
        w.put_raw(self.as_bytes());
    }
}
impl Decode for String {
    const MIN_SIZE: usize = 4;
    fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
        let n = r.count(1)?;
        let b = r.take(n)?;
        std::str::from_utf8(b)
            .map(str::to_owned)
            .map_err(|_| ProtoError::InvalidUtf8)
    }
}

impl<T: Encode> Encode for Vec<T> {
    fn encode(&self, w: &mut Writer) {
        w.put_len(self.len());
        for v in self {
            v.encode(w);
        }
    }
}
impl<T: Decode> Decode for Vec<T> {
    const MIN_SIZE: usize = 4;
    fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
        let n = r.count(T::MIN_SIZE)?;
        let mut out = Vec::with_capacity(n.min(4096));
        for _ in 0..n {
            out.push(T::decode(r)?);
        }
        Ok(out)
    }
}

impl<T: Encode> Encode for Option<T> {
    fn encode(&self, w: &mut Writer) {
        match self {
            None => w.put_u8(0),
            Some(v) => {
                w.put_u8(1);
                v.encode(w);
            }
        }
    }
}
impl<T: Decode> Decode for Option<T> {
    const MIN_SIZE: usize = 1;
    fn decode(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
        match r.u8()? {
            0 => Ok(None),
            1 => T::decode(r).map(Some),
            b => Err(ProtoError::InvalidOption(b)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitives_round_trip_and_are_little_endian() {
        assert_eq!(0x0102_0304u32.to_bytes(), [4, 3, 2, 1]);
        assert_eq!((-1i32).to_bytes(), [0xff; 4]);
        assert_eq!(i64::from_bytes(&i64::MIN.to_bytes()), Ok(i64::MIN));
        assert_eq!(u64::from_bytes(&u64::MAX.to_bytes()), Ok(u64::MAX));
        assert_eq!(
            f32::from_bytes(&1.5f32.to_bytes()).map(f32::to_bits),
            Ok(1.5f32.to_bits())
        );
        assert_eq!("中".to_owned().to_bytes(), [3, 0, 0, 0, 0xe4, 0xb8, 0xad]);
        assert_eq!(Some(7u8).to_bytes(), [1, 7]);
        assert_eq!(None::<u8>.to_bytes(), [0]);
        assert_eq!(vec![1u16, 2].to_bytes(), [2, 0, 0, 0, 1, 0, 2, 0]);
    }

    #[test]
    fn malformed_inputs_are_errors() {
        assert_eq!(bool::from_bytes(&[2]), Err(ProtoError::InvalidBool(2)));
        assert_eq!(
            Option::<u8>::from_bytes(&[9]),
            Err(ProtoError::InvalidOption(9))
        );
        assert_eq!(
            String::from_bytes(&[2, 0, 0, 0, 0xff, 0xfe]),
            Err(ProtoError::InvalidUtf8)
        );
        assert!(matches!(
            Vec::<u64>::from_bytes(&[0xff, 0xff, 0xff, 0xff, 0]),
            Err(ProtoError::LengthTooLarge { .. })
        ));
        assert!(matches!(
            u32::from_bytes(&[1, 2]),
            Err(ProtoError::Truncated { need: 4, have: 2 })
        ));
        assert_eq!(u8::from_bytes(&[1, 2]), Err(ProtoError::TrailingBytes(1)));
    }
}
