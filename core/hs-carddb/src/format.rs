//! `CardDefs.bin` 二进制格式常量（读写两端共用的唯一来源）。
//!
//! 写端 `xtask sync-cards` 通过 `#[path]` 引入本文件；读端是本 crate。只放常量，不放逻辑。
//!
//! 全部整数小端、位置式：
//!
//! ```text
//! header      HEADER_SIZE 字节
//!   0  magic           [u8; 8] = b"HSCARDDB"
//!   8  version         u32     = VERSION
//!   12 build           u32     客户端 build（Info.plist CFBundleVersion 末段）
//!   16 card_count      u32
//!   20 section_count   u32     = SECTION_COUNT
//!   24 sections        SECTION_COUNT × (offset u32, len u32)，按 SEC_* 顺序
//! sections    每段起点 8 字节对齐
//!   SEC_CARDS        card_count × RECORD_SIZE，顺序即 CardIdx（= XML 文档顺序，同旧版 Cards.cards）
//!   SEC_STRINGS      UTF-8 字符串池（去重），以 (offset u32, len u32) 引用
//!   SEC_LISTS        u32 池：每张卡的 races、race_tags、mechanics 依次连续存放
//!   SEC_ID_INDEX     card_count × (fnv64(card_id) u64, idx u32, 0u32)，按 (hash, idx) 升序
//!   SEC_DBF_INDEX    card_count × (dbf_id u32, idx u32)，按 (dbf_id, idx) 升序
//!   SEC_COLLECTIBLE  ceil(card_count / 64) × u64 位图，bit i = CardIdx(i) 可收藏
//!   SEC_TERMS        count u32 + count × (key 串引用, value 串引用)，按 key 字节序升序
//!   SEC_STATIC_POOLS L1 静态卡池（T3-02，`rules/static_pools.toml`）：
//!                    count u32 + 0u32 + count × (source u32, start u32, len u32, flags u32)，按 source 升序；
//!                    随后是 u32 关联卡池（CardIdx，保持旧版顺序、可重复），start / len 按 u32 计；
//!                    flags 见 POOL_*
//! ```
//!
//! 版本：1 = T2-02 原始 7 段；2 = T3-02 加 `SEC_STATIC_POOLS`。读端只认 [`VERSION`]，旧版本明确报错。

pub(crate) const MAGIC: [u8; 8] = *b"HSCARDDB";
pub(crate) const VERSION: u32 = 2;

pub(crate) const SEC_CARDS: usize = 0;
pub(crate) const SEC_STRINGS: usize = 1;
pub(crate) const SEC_LISTS: usize = 2;
pub(crate) const SEC_ID_INDEX: usize = 3;
pub(crate) const SEC_DBF_INDEX: usize = 4;
pub(crate) const SEC_COLLECTIBLE: usize = 5;
pub(crate) const SEC_TERMS: usize = 6;
pub(crate) const SEC_STATIC_POOLS: usize = 7;
pub(crate) const SECTION_COUNT: usize = 8;

pub(crate) const HEADER_SIZE: usize = 24 + SECTION_COUNT * 8;

pub(crate) const ID_INDEX_ENTRY: usize = 16;
pub(crate) const DBF_INDEX_ENTRY: usize = 8;
pub(crate) const TERM_ENTRY: usize = 16;
/// `SEC_STATIC_POOLS` 段头（count u32 + 保留 u32）。
pub(crate) const POOL_HEADER: usize = 8;
pub(crate) const POOL_ENTRY: usize = 16;

/// 静态卡池 flags：旧版用 `Cards.by(cardId:)` 取卡（英雄技能、英雄皮肤取不到）；不置位 = `Cards.any(byId:)`。
pub(crate) const POOL_LOOKUP_BY: u32 = 1 << 0;

/// 卡牌记录字段偏移（字节）。
pub(crate) mod rec {
    pub(crate) const CARD_ID: usize = 0; // 串引用 (off u32, len u32)
    pub(crate) const DBF_ID: usize = 8; // u32
    pub(crate) const COST: usize = 12; // i32
    pub(crate) const ATTACK: usize = 16; // i32
    pub(crate) const HEALTH: usize = 20; // i32
    pub(crate) const OVERLOAD: usize = 24; // i32
    pub(crate) const COST_BLOOD: usize = 28; // i32
    pub(crate) const COST_FROST: usize = 32; // i32
    pub(crate) const COST_UNHOLY: usize = 36; // i32
    pub(crate) const MULTIPLE_CLASSES: usize = 40; // i32
    pub(crate) const TOURIST: usize = 44; // i32
    pub(crate) const HERO_POWER_DBF_ID: usize = 48; // i32
    pub(crate) const SET: usize = 52; // u32，CardSetInt 原值；NO_SET = 无 CARD_SET 标签
    pub(crate) const CARD_TYPE: usize = 56; // u16，CardType 原值
    pub(crate) const FACTION: usize = 58; // u16，GameTag 原值；0 = 无
    pub(crate) const RARITY: usize = 60; // u8，Rarity.allCases 下标
    pub(crate) const CLASS: usize = 61; // u8，CardClass.allCases 下标
    pub(crate) const RACE: usize = 62; // u8，Race.allCases 下标（最后一个 CARDRACE）
    pub(crate) const MULTI_CLASS_GROUP: usize = 63; // u8，MultiClassGroup 原值
    pub(crate) const SPELL_SCHOOL: usize = 64; // u8，SpellSchool 原值
    pub(crate) const FLAGS: usize = 65; // u8，见 FLAG_*
    pub(crate) const RACES_LEN: usize = 66; // u8
    pub(crate) const RACE_TAGS_LEN: usize = 67; // u8
    pub(crate) const MECHANICS_LEN: usize = 68; // u8
    pub(crate) const LISTS_START: usize = 72; // u32，SEC_LISTS 中的下标（按 u32 计）
    pub(crate) const NAME_ZH: usize = 76; // 串引用
    pub(crate) const NAME_EN: usize = 84; // 串引用
    pub(crate) const TEXT_ZH: usize = 92; // 串引用
    pub(crate) const TEXT_EN: usize = 100; // 串引用
    pub(crate) const SIZE: usize = 112;
}

pub(crate) const NO_SET: u32 = u32::MAX;

pub(crate) const FLAG_COLLECTIBLE: u8 = 1 << 0;
pub(crate) const FLAG_IS_STANDARD: u8 = 1 << 1;
pub(crate) const FLAG_HIDE_STATS: u8 = 1 << 2;
pub(crate) const FLAG_ZILLIAX_FUNCTIONAL: u8 = 1 << 3;
pub(crate) const FLAG_ZILLIAX_COSMETIC: u8 = 1 << 4;
pub(crate) const FLAG_OLD_GOD: u8 = 1 << 5;
pub(crate) const FLAG_HIDE_COST: u8 = 1 << 6;

/// FNV-1a 64 位，`SEC_ID_INDEX` 的键。
pub(crate) const fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    hash
}
