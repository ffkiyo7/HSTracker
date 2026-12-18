//! 只读卡库：`CardDefs.bin`（`hs-carddb-data` 嵌入）的查询层。
//!
//! - 三个互不隐式转换的新类型：[`CardIdx`]（`.bin` 内序号）、[`DbfId`]、[`CardId`]（借用 `&'static str`）；
//! - [`cards`]：每张卡一个 `CardIdx` 常量，以 `cardId` 命名，拼错或删卡直接编不过；
//! - [`enums`]：由 Swift 枚举源生成的 `GameTag` / `CardSet` / `CardType` 等，均带 `Other(u32)` 兜底；
//! - 查询语义对齐旧版 Swift `Cards`：`by_card_id` 同 `cardsById`（同 id 后者覆盖），
//!   `by_dbf_id` 同 `cards.first { $0.dbfId == x }`（文档顺序第一张）。
//!
//! 零依赖（除 `hs-carddb-data`）、零 `unsafe`、零 serde。

mod format;
mod generated;

pub use generated::cards;
pub use generated::enums;
pub use generated::enums::{
    CardClass, CardSet, CardType, GameTag, MECHANIC_NAMES, MultiClassGroup, Race, Rarity,
    SpellSchool,
};

use std::fmt;
use std::sync::OnceLock;

use format::rec;

/// 本 crate 名，供冒烟测试与依赖链自检使用。
pub const CRATE_NAME: &str = "hs-carddb";

/// 卡在 `CardDefs.bin` 里的序号（= XML 文档顺序，同旧版 `Cards.cards` 下标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardIdx(pub u32);

/// 卡牌 `dbfId`（XML `<Entity ID>`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DbfId(pub u32);

/// 卡牌 `cardId`（XML `<Entity CardID>`），借用卡库里的字符串。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardId(&'static str);

impl CardId {
    /// 字符串形式。
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for CardId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// `CardDefs.bin` 结构错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatError(String);

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CardDefs.bin 格式错误：{}", self.0)
    }
}

impl std::error::Error for FormatError {}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn i32_at(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

/// 已校验结构的卡库视图。
#[derive(Clone, Copy)]
pub struct CardDb {
    build: u32,
    count: u32,
    cards: &'static [u8],
    strings: &'static [u8],
    lists: &'static [u8],
    id_index: &'static [u8],
    dbf_index: &'static [u8],
    collectible: &'static [u8],
    terms: &'static [u8],
    pools: &'static [u8],
}

impl fmt::Debug for CardDb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardDb")
            .field("build", &self.build)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}

static DB: OnceLock<CardDb> = OnceLock::new();

/// 内嵌卡库（首次调用时校验结构，之后零开销）。
///
/// # Panics
/// 内嵌的 `.bin` 结构损坏、或与 `generated/` 的 build / 卡数不一致时 panic——
/// 这两者都由 `sync-cards` 同时生成，不一致说明生成物没一起更新。
pub fn db() -> &'static CardDb {
    DB.get_or_init(|| {
        let db = CardDb::from_bytes(hs_carddb_data::CARD_DEFS)
            .unwrap_or_else(|e| panic!("内嵌卡库损坏：{e}"));
        assert!(
            db.build == generated::BUILD && db.count == generated::CARD_COUNT,
            "CardDefs.bin（build {} / {} 张）与 hs-carddb 生成物（build {} / {} 张）不一致，请重跑 scripts/build-rust.sh xtask sync-cards",
            db.build,
            db.count,
            generated::BUILD,
            generated::CARD_COUNT
        );
        db
    })
}

/// 生成物记录的 `CardDefs.bin` sha256（测试用来核对嵌入字节）。
pub const CARD_DEFS_SHA256: &str = generated::CARD_DEFS_SHA256;

impl CardDb {
    /// 解析并校验一份 `CardDefs.bin`。
    pub fn from_bytes(b: &'static [u8]) -> Result<Self, FormatError> {
        let err = |m: &str| FormatError(m.to_owned());
        if b.len() < format::HEADER_SIZE || b[..8] != format::MAGIC {
            return Err(err("magic 不对"));
        }
        let version = u32_at(b, 8);
        if version != format::VERSION {
            return Err(FormatError(format!(
                "版本 {version} 不是 {}（版本 2 起含 L1 静态卡池段；旧版本不能当作空卡池读），请重跑 scripts/build-rust.sh xtask sync-cards",
                format::VERSION
            )));
        }
        if u32_at(b, 20) as usize != format::SECTION_COUNT {
            return Err(err("段数不对"));
        }
        let mut secs: [&'static [u8]; format::SECTION_COUNT] = [&[]; format::SECTION_COUNT];
        for (i, sec) in secs.iter_mut().enumerate() {
            let off = u32_at(b, 24 + i * 8) as usize;
            let len = u32_at(b, 24 + i * 8 + 4) as usize;
            *sec = b
                .get(off..off.checked_add(len).ok_or_else(|| err("段越界"))?)
                .ok_or_else(|| err("段越界"))?;
        }
        let count = u32_at(b, 16);
        let n = count as usize;
        let db = Self {
            build: u32_at(b, 12),
            count,
            cards: secs[format::SEC_CARDS],
            strings: secs[format::SEC_STRINGS],
            lists: secs[format::SEC_LISTS],
            id_index: secs[format::SEC_ID_INDEX],
            dbf_index: secs[format::SEC_DBF_INDEX],
            collectible: secs[format::SEC_COLLECTIBLE],
            terms: secs[format::SEC_TERMS],
            pools: secs[format::SEC_STATIC_POOLS],
        };
        if db.cards.len() != n * rec::SIZE
            || !db.id_index.len().is_multiple_of(format::ID_INDEX_ENTRY)
            || db.id_index.len() / format::ID_INDEX_ENTRY > n
            || db.dbf_index.len() != n * format::DBF_INDEX_ENTRY
            || db.collectible.len() != n.div_ceil(64) * 8
            || !db.lists.len().is_multiple_of(4)
            || db.terms.len() < 4
        {
            return Err(err("段长度与卡数不符"));
        }
        let term_count = u32_at(db.terms, 0) as usize;
        if db.terms.len() != 4 + term_count * format::TERM_ENTRY {
            return Err(err("词条段长度不符"));
        }
        if db.pools.len() < format::POOL_HEADER {
            return Err(err("静态卡池段长度不符"));
        }
        let pool_count = u32_at(db.pools, 0) as usize;
        let head = format::POOL_HEADER + pool_count * format::POOL_ENTRY;
        if db.pools.len() < head || !(db.pools.len() - head).is_multiple_of(4) {
            return Err(err("静态卡池段长度不符"));
        }
        Ok(db)
    }

    /// 逐卡、逐条索引、逐个字符串引用的完整校验（会读遍整份数据，只在测试里用）。
    ///
    /// [`CardDb::from_bytes`] 只查头部与段长度，不碰卡牌数据页——内嵌卡库由
    /// `hs-carddb-data/build.rs` 按 lock 的 sha256 把关，运行期不必为校验把 6 MB 全部换入内存。
    /// 即使数据损坏，访问器也只会越界 panic，不会有未定义行为（零 `unsafe`）。
    pub fn validate(&self) -> Result<(), FormatError> {
        let err = |m: &str| FormatError(m.to_owned());
        let db = self;
        let count = self.count;
        let str_ok = |r: &[u8], at: usize| {
            let off = u32_at(r, at) as usize;
            let len = u32_at(r, at + 4) as usize;
            off.checked_add(len)
                .and_then(|end| db.strings.get(off..end))
                .is_some_and(|s| std::str::from_utf8(s).is_ok())
        };
        for r in db.cards.as_chunks::<{ rec::SIZE }>().0 {
            for at in [
                rec::CARD_ID,
                rec::NAME_ZH,
                rec::NAME_EN,
                rec::TEXT_ZH,
                rec::TEXT_EN,
            ] {
                if !str_ok(r, at) {
                    return Err(err("卡牌字符串引用越界或不是 UTF-8"));
                }
            }
            let start = u32_at(r, rec::LISTS_START) as usize;
            let len = usize::from(r[rec::RACES_LEN])
                + usize::from(r[rec::RACE_TAGS_LEN])
                + usize::from(r[rec::MECHANICS_LEN]);
            if (start + len) * 4 > db.lists.len() {
                return Err(err("卡牌列表引用越界"));
            }
        }
        for e in db.id_index.as_chunks::<{ format::ID_INDEX_ENTRY }>().0 {
            if u32_at(e, 8) >= count {
                return Err(err("cardId 索引越界"));
            }
        }
        for e in db.dbf_index.as_chunks::<{ format::DBF_INDEX_ENTRY }>().0 {
            if u32_at(e, 4) >= count {
                return Err(err("dbfId 索引越界"));
            }
        }
        for t in db.terms[4..].as_chunks::<{ format::TERM_ENTRY }>().0 {
            if !str_ok(t, 0) || !str_ok(t, 8) {
                return Err(err("词条字符串引用越界"));
            }
        }
        let targets = (db.pools.len() - db.pool_targets_at()) / 4;
        let mut prev: Option<u32> = None;
        for e in db.pool_entries() {
            let (source, start, len) = (u32_at(e, 0), u32_at(e, 4), u32_at(e, 8));
            if source >= count || prev.is_some_and(|p| p >= source) {
                return Err(err("静态卡池源卡越界或没有严格升序"));
            }
            prev = Some(source);
            if start as usize + len as usize > targets
                || u32_at(e, 12) & !format::POOL_LOOKUP_BY != 0
            {
                return Err(err("静态卡池关联卡引用越界或 flags 非法"));
            }
        }
        for t in db.pools[db.pool_targets_at()..].as_chunks::<4>().0 {
            if u32::from_le_bytes(*t) >= count {
                return Err(err("静态卡池关联卡越界"));
            }
        }
        Ok(())
    }

    fn pool_count(&self) -> usize {
        u32_at(self.pools, 0) as usize
    }

    fn pool_targets_at(&self) -> usize {
        format::POOL_HEADER + self.pool_count() * format::POOL_ENTRY
    }

    fn pool_entries(&self) -> impl Iterator<Item = &'static [u8]> + use<> {
        let pools = self.pools;
        let n = self.pool_count();
        (0..n).map(move |i| {
            let at = format::POOL_HEADER + i * format::POOL_ENTRY;
            &pools[at..at + format::POOL_ENTRY]
        })
    }

    fn pool_from_entry(&self, e: &[u8]) -> StaticPool {
        let start = self.pool_targets_at() + u32_at(e, 4) as usize * 4;
        let len = u32_at(e, 8) as usize;
        StaticPool {
            source: CardIdx(u32_at(e, 0)),
            lookup: if u32_at(e, 12) & format::POOL_LOOKUP_BY != 0 {
                PoolLookup::By
            } else {
                PoolLookup::Any
            },
            targets: &self.pools[start..start + len * 4],
        }
    }

    /// L1 静态卡池（`rules/static_pools.toml` 烘焙进来的表）：按源卡查。
    ///
    /// 源卡按 `cardsById`（同 id 后者覆盖）的 [`CardIdx`] 存；拿 [`CardDb::by_card_id`] 的结果来查。
    pub fn static_pool(&self, source: CardIdx) -> Option<StaticPool> {
        let n = self.pool_count();
        let key = |i: usize| u32_at(self.pools, format::POOL_HEADER + i * format::POOL_ENTRY);
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match key(mid).cmp(&source.0) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    let at = format::POOL_HEADER + mid * format::POOL_ENTRY;
                    return Some(self.pool_from_entry(&self.pools[at..at + format::POOL_ENTRY]));
                }
            }
        }
        None
    }

    /// 按源卡 [`CardIdx`] 升序遍历全部 L1 静态卡池。
    pub fn static_pools(&self) -> impl Iterator<Item = StaticPool> + '_ {
        self.pool_entries().map(|e| self.pool_from_entry(e))
    }

    /// 卡库对应的客户端 build。
    pub fn build(&self) -> u32 {
        self.build
    }

    /// 卡牌数。
    pub fn len(&self) -> usize {
        self.count as usize
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn str_bytes(&self, b: &[u8], at: usize) -> &'static [u8] {
        let strings = self.strings;
        let off = u32_at(b, at) as usize;
        let len = u32_at(b, at + 4) as usize;
        &strings[off..off + len]
    }

    fn str_ref(&self, b: &[u8], at: usize) -> &'static str {
        // sync-cards 只写合法 UTF-8（validate() 在测试里全量核过）；损坏时退化为空串
        std::str::from_utf8(self.str_bytes(b, at)).unwrap_or_default()
    }

    /// 按序号取卡；越界返回 `None`。
    pub fn get(&self, idx: CardIdx) -> Option<Card> {
        (idx.0 < self.count).then(|| Card {
            db: *self,
            idx,
            rec: &self.cards[idx.0 as usize * rec::SIZE..(idx.0 as usize + 1) * rec::SIZE],
        })
    }

    /// 按序号取卡。
    ///
    /// # Panics
    /// 序号越界时 panic（`CardIdx` 只应来自本卡库或 [`cards`] 常量）。
    pub fn card(&self, idx: CardIdx) -> Card {
        self.get(idx)
            .unwrap_or_else(|| panic!("CardIdx({}) 越界（共 {} 张）", idx.0, self.count))
    }

    /// 文档顺序遍历全部卡。
    pub fn iter(&self) -> impl Iterator<Item = Card> + '_ {
        (0..self.count).map(|i| self.card(CardIdx(i)))
    }

    /// 按 `cardId` 查（同旧版 `Cards.cardsById`）。
    pub fn by_card_id(&self, card_id: &str) -> Option<CardIdx> {
        let hash = format::fnv64(card_id.as_bytes());
        let n = self.id_index.len() / format::ID_INDEX_ENTRY;
        if n == 0 {
            return None;
        }
        let key = |i: usize| u64_at(self.id_index, i * format::ID_INDEX_ENTRY);
        // FNV 哈希近似均匀分布：先按比例猜位置，再向外倍增夹出区间，最后二分取 lower_bound，
        // 比整表二分少一半以上的缓存缺失。
        let guess = ((u128::from(hash) * n as u128) >> 64) as usize;
        let (mut lo, mut hi);
        if key(guess) < hash {
            let mut step = 1;
            lo = guess + 1;
            hi = guess + 1;
            while hi < n && key(hi) < hash {
                lo = hi + 1;
                hi = (hi + step).min(n);
                step *= 2;
            }
        } else {
            let mut step = 1;
            hi = guess;
            lo = guess;
            while lo > 0 && key(lo - 1) >= hash {
                hi = lo - 1;
                lo = lo.saturating_sub(step);
                step *= 2;
            }
        }
        while lo < hi {
            let mid = (lo + hi) / 2;
            if key(mid) < hash {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut i = lo;
        while i < n && key(i) == hash {
            let idx = u32_at(self.id_index, i * format::ID_INDEX_ENTRY + 8);
            let r = &self.cards[idx as usize * rec::SIZE..];
            if self.str_bytes(r, rec::CARD_ID) == card_id.as_bytes() {
                return Some(CardIdx(idx));
            }
            i += 1;
        }
        None
    }

    fn dbf_lower_bound(&self, dbf: u32) -> usize {
        let n = self.count as usize;
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if u32_at(self.dbf_index, mid * format::DBF_INDEX_ENTRY) < dbf {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    fn dbf_range(&self, dbf: DbfId) -> impl Iterator<Item = CardIdx> + '_ {
        let start = self.dbf_lower_bound(dbf.0);
        (start..self.count as usize)
            .take_while(move |&i| u32_at(self.dbf_index, i * format::DBF_INDEX_ENTRY) == dbf.0)
            .map(|i| CardIdx(u32_at(self.dbf_index, i * format::DBF_INDEX_ENTRY + 4)))
    }

    /// 按 `dbfId` 查：文档顺序第一张（同旧版 `Cards.by(dbfId:collectible: false)`）。
    pub fn by_dbf_id(&self, dbf: DbfId) -> Option<CardIdx> {
        self.dbf_range(dbf).next()
    }

    /// 按 `dbfId` 查可收藏卡：文档顺序第一张可收藏的（同旧版 `Cards.by(dbfId:)` 默认参数）。
    pub fn by_dbf_id_collectible(&self, dbf: DbfId) -> Option<CardIdx> {
        self.dbf_range(dbf).find(|&i| self.is_collectible(i))
    }

    /// 是否可收藏（位图）。
    pub fn is_collectible(&self, idx: CardIdx) -> bool {
        let i = idx.0 as usize;
        i < self.count as usize && (self.collectible[i / 8] >> (i % 8)) & 1 == 1
    }

    /// 文档顺序遍历全部可收藏卡。
    pub fn collectible(&self) -> impl Iterator<Item = CardIdx> + '_ {
        (0..self.count)
            .map(CardIdx)
            .filter(|&i| self.is_collectible(i))
    }

    /// 游戏词条（`GLOBAL.txt` 的 `GLOBAL_CARD_SET_*` / `GLOBAL_CLASS_*` / `GLOBAL_KEYWORD_*`）。
    pub fn term(&self, key: &str) -> Option<&'static str> {
        let n = u32_at(self.terms, 0) as usize;
        let entry = |i: usize| &self.terms[4 + i * format::TERM_ENTRY..];
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.str_ref(entry(mid), 0).cmp(key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(self.str_ref(entry(mid), 8)),
            }
        }
        None
    }

    /// 按 key 升序遍历全部游戏词条。
    pub fn terms(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        let n = u32_at(self.terms, 0) as usize;
        (0..n).map(move |i| {
            let e = &self.terms[4 + i * format::TERM_ENTRY..];
            (self.str_ref(e, 0), self.str_ref(e, 8))
        })
    }
}

/// 旧版取卡方式（决定关联卡在当前卡库里能不能取到）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolLookup {
    /// `Cards.any(byId:)`：卡库里有就取到。
    Any,
    /// `Cards.by(cardId:)`：英雄技能、英雄皮肤（`HERO_SKINS` 系列的英雄）取不到。
    By,
}

/// 一条 L1 静态卡池（`rules/static_pools.toml` 的一条 `[[pool]]`）。
#[derive(Debug, Clone, Copy)]
pub struct StaticPool {
    source: CardIdx,
    lookup: PoolLookup,
    targets: &'static [u8],
}

impl StaticPool {
    /// 源卡。
    pub fn source(&self) -> CardIdx {
        self.source
    }

    /// 旧版取卡方式。
    pub fn lookup(&self) -> PoolLookup {
        self.lookup
    }

    /// 关联卡槽位数（含取不到的）。
    pub fn len(&self) -> usize {
        self.targets.len() / 4
    }

    /// 是否没有槽位（烘焙时已拒绝空列表，正常恒为 `false`）。
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    /// 关联卡，保持旧版顺序、可重复。
    pub fn targets(&self) -> impl Iterator<Item = CardIdx> + use<> {
        let t = self.targets;
        (0..t.len() / 4).map(move |i| CardIdx(u32_at(t, i * 4)))
    }
}

/// 常规抽牌来源（抽滤这类，旧版远程配置 `draw_card_blacklist`）的 dbfId，升序。
fn routine_draw_sources() -> &'static [DbfId] {
    static LIST: OnceLock<Vec<DbfId>> = OnceLock::new();
    LIST.get_or_init(|| {
        include_str!("../data/draw_source_blacklist.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| {
                let (id, _) = l.split_once(' ').expect("每行是“dbfId 名字”");
                DbfId(id.parse().expect("dbfId 是整数"))
            })
            .collect()
    })
}

/// 是不是常规抽牌来源：由它抽上来的对手手牌不值得标“由某牌抽到”。
pub fn is_routine_draw_source(id: DbfId) -> bool {
    routine_draw_sources().binary_search(&id).is_ok()
}

/// 旧版 `Database.mechanics` 的机制名（如 `"TAUNT"`、`"ImmuneToSpellpower"`）。
pub fn mechanic_name(tag: GameTag) -> Option<&'static str> {
    let id = tag.to_u32();
    MECHANIC_NAMES
        .binary_search_by_key(&id, |&(t, _)| t)
        .ok()
        .map(|i| MECHANIC_NAMES[i].1)
}

/// 一张卡的只读视图（字段语义同旧版 Swift `Card`）。
#[derive(Clone, Copy)]
pub struct Card {
    db: CardDb,
    idx: CardIdx,
    rec: &'static [u8],
}

impl fmt::Debug for Card {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Card")
            .field("idx", &self.idx.0)
            .field("card_id", &self.card_id().as_str())
            .field("dbf_id", &self.dbf_id().0)
            .finish_non_exhaustive()
    }
}

impl Card {
    fn i32(&self, at: usize) -> i32 {
        i32_at(self.rec, at)
    }

    fn flag(&self, bit: u8) -> bool {
        self.rec[rec::FLAGS] & bit != 0
    }

    fn list(&self, skip: usize, len: usize) -> impl Iterator<Item = u32> + use<> {
        let start = u32_at(self.rec, rec::LISTS_START) as usize + skip;
        let lists = self.db.lists;
        (start..start + len).map(move |i| u32_at(lists, i * 4))
    }

    /// 序号。
    pub fn idx(&self) -> CardIdx {
        self.idx
    }
    /// `cardId`。
    pub fn card_id(&self) -> CardId {
        CardId(self.db.str_ref(self.rec, rec::CARD_ID))
    }
    /// `dbfId`。
    pub fn dbf_id(&self) -> DbfId {
        DbfId(u32_at(self.rec, rec::DBF_ID))
    }
    /// 费用（`COST`）。
    pub fn cost(&self) -> i32 {
        self.i32(rec::COST)
    }
    /// 攻击力（`ATK`）。
    pub fn attack(&self) -> i32 {
        self.i32(rec::ATTACK)
    }
    /// 生命值（`HEALTH`）。
    pub fn health(&self) -> i32 {
        self.i32(rec::HEALTH)
    }
    /// 过载（`OVERLOAD`）。
    pub fn overload(&self) -> i32 {
        self.i32(rec::OVERLOAD)
    }
    /// 鲜血符文（`COST_BLOOD`）。
    pub fn cost_blood(&self) -> i32 {
        self.i32(rec::COST_BLOOD)
    }
    /// 冰霜符文（`COST_FROST`）。
    pub fn cost_frost(&self) -> i32 {
        self.i32(rec::COST_FROST)
    }
    /// 邪恶符文（`COST_UNHOLY`）。
    pub fn cost_unholy(&self) -> i32 {
        self.i32(rec::COST_UNHOLY)
    }
    /// `MULTIPLE_CLASSES` 位掩码。
    pub fn multiple_classes(&self) -> i32 {
        self.i32(rec::MULTIPLE_CLASSES)
    }
    /// `TOURIST`（游客的职业）。
    pub fn tourist(&self) -> i32 {
        self.i32(rec::TOURIST)
    }
    /// 英雄技能 dbfId（`HERO_POWER`，旧版 `heroPowerDbfId`）。
    pub fn hero_power_dbf_id(&self) -> i32 {
        self.i32(rec::HERO_POWER_DBF_ID)
    }
    /// 系列；没有 `CARD_SET` 标签时为 `None`（旧版 `set == nil`）。
    pub fn set(&self) -> Option<CardSet> {
        match u32_at(self.rec, rec::SET) {
            format::NO_SET => None,
            v => Some(CardSet::from_db_id(v)),
        }
    }
    /// 卡牌类型（不认识的取 `Invalid`）。
    pub fn card_type(&self) -> CardType {
        CardType::from_u32(u32::from(u16_at(self.rec, rec::CARD_TYPE)))
    }
    /// 阵营标签（`KABAL` / `PROTOSS` 等，旧版 `faction`）。
    pub fn faction(&self) -> Option<GameTag> {
        match u16_at(self.rec, rec::FACTION) {
            0 => None,
            v => Some(GameTag::from_u32(u32::from(v))),
        }
    }
    /// 稀有度（默认 `Free`，越界取 `Invalid`）。
    pub fn rarity(&self) -> Rarity {
        Rarity::from_u32(u32::from(self.rec[rec::RARITY]))
    }
    /// 职业（默认 `Neutral`，越界取 `Invalid`；多职业乱斗英雄按旧版补职业）。
    pub fn class(&self) -> CardClass {
        CardClass::from_u32(u32::from(self.rec[rec::CLASS]))
    }
    /// 主种族（最后一个 `CARDRACE`，旧版 `race`）。
    pub fn race(&self) -> Race {
        Race::from_u32(u32::from(self.rec[rec::RACE]))
    }
    /// 全部种族（`CARDRACE` 与种族标签按文档顺序混排，旧版 `races`）。
    pub fn races(&self) -> impl Iterator<Item = Race> + use<> {
        self.list(0, usize::from(self.rec[rec::RACES_LEN]))
            .map(Race::from_u32)
    }
    /// 种族标签（旧版 `raceTags`）。
    pub fn race_tags(&self) -> impl Iterator<Item = GameTag> + use<> {
        self.list(
            usize::from(self.rec[rec::RACES_LEN]),
            usize::from(self.rec[rec::RACE_TAGS_LEN]),
        )
        .map(GameTag::from_u32)
    }
    /// 多职业组。
    pub fn multi_class_group(&self) -> MultiClassGroup {
        MultiClassGroup::from_u32(u32::from(self.rec[rec::MULTI_CLASS_GROUP]))
    }
    /// 法术派系（不认识的取 `None` 变体）。
    pub fn spell_school(&self) -> SpellSchool {
        SpellSchool::from_u32(u32::from(self.rec[rec::SPELL_SCHOOL]))
    }
    /// 机制（文档顺序，可重复，含 `<ReferencedTag>`；旧版 `mechanics`）。
    pub fn mechanics(&self) -> impl Iterator<Item = GameTag> + use<> {
        self.list(
            usize::from(self.rec[rec::RACES_LEN]) + usize::from(self.rec[rec::RACE_TAGS_LEN]),
            usize::from(self.rec[rec::MECHANICS_LEN]),
        )
        .map(GameTag::from_u32)
    }
    /// 是否带某机制。
    pub fn has_mechanic(&self, tag: GameTag) -> bool {
        self.mechanics().any(|m| m == tag)
    }
    /// 可收藏。
    pub fn collectible(&self) -> bool {
        self.flag(format::FLAG_COLLECTIBLE)
    }
    /// 标准模式（系列不在 `wildSets` / `classicSets`）。
    pub fn is_standard(&self) -> bool {
        self.flag(format::FLAG_IS_STANDARD)
    }
    /// `HIDE_STATS`。
    pub fn hide_stats(&self) -> bool {
        self.flag(format::FLAG_HIDE_STATS)
    }
    /// 奇利亚斯功能模块。
    pub fn zilliax_functional_module(&self) -> bool {
        self.flag(format::FLAG_ZILLIAX_FUNCTIONAL)
    }
    /// 奇利亚斯外观模块。
    pub fn zilliax_cosmetic_module(&self) -> bool {
        self.flag(format::FLAG_ZILLIAX_COSMETIC)
    }
    /// 上古之神（`OLD_GOD`）。
    pub fn is_old_god(&self) -> bool {
        self.flag(format::FLAG_OLD_GOD)
    }
    /// `HIDE_COST == 1`。
    pub fn hide_cost(&self) -> bool {
        self.flag(format::FLAG_HIDE_COST)
    }
    /// 中文名（无 zhCN 时同旧版为 `"unknown"`）。
    pub fn name_zh(&self) -> &'static str {
        self.db.str_ref(self.rec, rec::NAME_ZH)
    }
    /// 英文名（旧版 `enName`）。
    pub fn name_en(&self) -> &'static str {
        self.db.str_ref(self.rec, rec::NAME_EN)
    }
    /// 中文卡牌文本。
    pub fn text_zh(&self) -> &'static str {
        self.db.str_ref(self.rec, rec::TEXT_ZH)
    }
    /// 英文卡牌文本（旧版 `enText`）。
    pub fn text_en(&self) -> &'static str {
        self.db.str_ref(self.rec, rec::TEXT_EN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routine_draw_sources_are_sorted_and_searchable() {
        let list = routine_draw_sources();
        assert_eq!(list.len(), 400);
        assert!(list.is_sorted_by(|a, b| a < b), "要按 dbfId 严格升序");
        assert!(list.iter().all(|&d| is_routine_draw_source(d)));
        assert!(!is_routine_draw_source(DbfId(0)));
    }

    #[test]
    fn smoke() {
        assert_eq!(super::CRATE_NAME, "hs-carddb");
        assert_eq!(hs_carddb_data::CRATE_NAME, "hs-carddb-data");
        assert_eq!(db().len(), generated::CARD_COUNT as usize);
    }

    #[test]
    fn constants_and_lookups_agree() {
        let db = db();
        let wisp = db.card(cards::CS2_231);
        assert_eq!(wisp.card_id().as_str(), "CS2_231");
        assert_eq!(db.by_card_id("CS2_231"), Some(cards::CS2_231));
        assert_eq!(db.by_dbf_id(wisp.dbf_id()), Some(cards::CS2_231));
        assert_eq!(db.by_card_id("NO_SUCH_CARD"), None);
        assert_eq!(db.by_dbf_id(DbfId(u32::MAX)), None);
        assert!(db.get(CardIdx(db.len() as u32)).is_none());
        // 每张卡都能按 cardId / dbfId 查回自己
        for c in db.iter() {
            assert_eq!(db.by_card_id(c.card_id().as_str()), Some(c.idx()));
            assert_eq!(db.by_dbf_id(c.dbf_id()), Some(c.idx()));
            assert_eq!(db.is_collectible(c.idx()), c.collectible());
        }
        assert_eq!(
            db.collectible().count(),
            db.iter().filter(|c| c.collectible()).count()
        );
    }

    #[test]
    fn terms_and_mechanics() {
        let db = db();
        assert_eq!(db.term("GLOBAL_CLASS_MAGE"), Some("法师"));
        assert_eq!(db.term("GLOBAL_NO_SUCH"), None);
        let keys: Vec<&str> = db.terms().map(|(k, _)| k).collect();
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
        assert!(keys.iter().all(|k| db.term(k).is_some()));
        assert_eq!(mechanic_name(GameTag::Taunt), Some("TAUNT"));
        assert_eq!(
            mechanic_name(GameTag::Immunetospellpower),
            Some("ImmuneToSpellpower")
        );
        assert_eq!(mechanic_name(GameTag::Health), None);
    }

    #[test]
    fn enums_round_trip() {
        assert_eq!(GameTag::from_u32(199), GameTag::Class);
        assert_eq!(GameTag::Class.swift_name(), Some("class"));
        assert_eq!(GameTag::from_u32(999_999), GameTag::Other(999_999));
        assert_eq!(GameTag::Other(999_999).to_u32(), 999_999);
        assert_eq!(CardSet::from_db_id(1994), CardSet::Be);
        assert_eq!(CardSet::All.db_id(), None);
        assert!(CardSet::Brm.is_wild_set() && !CardSet::Be.is_wild_set());
        assert!(CardSet::Vanilla.is_classic_set());
        assert_eq!(CardSet::from_db_id(1), CardSet::Other(1));
    }

    #[test]
    fn static_pools_lookup() {
        let db = db();
        let husk = db.by_card_id("EDR_810").expect("丑恶的残躯");
        let pool = db.static_pool(husk).expect("EDR_810 是 L1 卡");
        assert_eq!(pool.source(), husk);
        assert_eq!(pool.lookup(), PoolLookup::Any);
        let ids: Vec<_> = pool
            .targets()
            .map(|t| db.card(t).card_id().as_str())
            .collect();
        assert_eq!(ids, ["EDR_810t"]);
        assert!(db.static_pool(cards::CS2_231).is_none());
        let all: Vec<_> = db.static_pools().collect();
        assert!(!all.is_empty());
        assert!(all.windows(2).all(|w| w[0].source() < w[1].source()));
        for p in &all {
            assert!(!p.is_empty());
            assert_eq!(
                db.static_pool(p.source()).map(|q| q.source()),
                Some(p.source())
            );
            assert_eq!(p.targets().count(), p.len());
        }
    }

    /// B5：旧版本（1 = T3-02 之前、没有静态卡池段）的 `.bin` 读入时明确报错，不当空卡池读。
    #[test]
    fn rejects_old_version_explicitly() {
        let mut v = hs_carddb_data::CARD_DEFS.to_vec();
        v[8..12].copy_from_slice(&1u32.to_le_bytes());
        let leaked: &'static [u8] = Box::leak(v.into_boxed_slice());
        let err = CardDb::from_bytes(leaked)
            .expect_err("版本 1 必须报错")
            .to_string();
        assert!(
            err.contains("版本 1 不是 2") && err.contains("sync-cards"),
            "{err}"
        );
    }

    #[test]
    fn rejects_corrupt_bytes() {
        db().validate().expect("内嵌卡库完整校验");
        assert!(CardDb::from_bytes(b"nope").is_err());
        let mut v = hs_carddb_data::CARD_DEFS.to_vec();
        v[8] = 99; // version
        let leaked: &'static [u8] = Box::leak(v.into_boxed_slice());
        assert!(CardDb::from_bytes(leaked).is_err());
    }
}
