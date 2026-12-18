//! `CardDefs.bin` 编码器（格式见 `hs-carddb/src/format.rs`）。输出只取决于输入，逐字节确定。

use std::collections::HashMap;

use super::cards::Card;
use super::format::{self, rec};

#[derive(Debug, Default)]
struct Strings {
    blob: Vec<u8>,
    interned: HashMap<String, (u32, u32)>,
}

impl Strings {
    fn add(&mut self, s: &str) -> Result<(u32, u32), String> {
        if let Some(&r) = self.interned.get(s) {
            return Ok(r);
        }
        let off = u32::try_from(self.blob.len()).map_err(|_| "字符串池超过 4 GiB")?;
        let len = u32::try_from(s.len()).map_err(|_| "字符串过长")?;
        self.blob.extend_from_slice(s.as_bytes());
        self.interned.insert(s.to_owned(), (off, len));
        Ok((off, len))
    }
}

fn put_u32(buf: &mut [u8], at: usize, v: u32) {
    buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_i32(buf: &mut [u8], at: usize, v: i32) {
    buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_u16(buf: &mut [u8], at: usize, v: u16) {
    buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put_str(buf: &mut [u8], at: usize, r: (u32, u32)) {
    put_u32(buf, at, r.0);
    put_u32(buf, at + 4, r.1);
}

fn len_u8(n: usize, what: &str, card: &str) -> Result<u8, String> {
    u8::try_from(n).map_err(|_| format!("{card} 的 {what} 有 {n} 项，超过 255"))
}

/// 烘焙好的一条 L1 静态卡池（下标均为 `CardIdx`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BakedPool {
    pub(crate) source: u32,
    pub(crate) flags: u32,
    pub(crate) targets: Vec<u32>,
}

/// `SEC_STATIC_POOLS` 段：按 source 升序（调用方保证 source 不重复）。
fn encode_pools(pools: &[BakedPool]) -> Result<Vec<u8>, String> {
    let mut sorted: Vec<&BakedPool> = pools.iter().collect();
    sorted.sort_by_key(|p| p.source);
    if sorted.windows(2).any(|w| w[0].source == w[1].source) {
        return Err("静态卡池源卡重复".into());
    }
    let count = u32::try_from(sorted.len()).map_err(|_| "静态卡池条数超过 u32")?;
    let mut head = Vec::with_capacity(format::POOL_HEADER + sorted.len() * format::POOL_ENTRY);
    head.extend_from_slice(&count.to_le_bytes());
    head.extend_from_slice(&0u32.to_le_bytes());
    let mut targets: Vec<u32> = Vec::new();
    for p in sorted {
        let start = u32::try_from(targets.len()).map_err(|_| "静态卡池关联卡超过 u32")?;
        let len = u32::try_from(p.targets.len()).map_err(|_| "静态卡池关联卡超过 u32")?;
        for x in [p.source, start, len, p.flags] {
            head.extend_from_slice(&x.to_le_bytes());
        }
        targets.extend_from_slice(&p.targets);
    }
    head.extend(targets.iter().flat_map(|v| v.to_le_bytes()));
    Ok(head)
}

/// 编码整份 `.bin`。`terms` 须已按 key 排好序。
pub(crate) fn encode(
    build: u32,
    cards: &[Card],
    terms: &[(String, String)],
    pools: &[BakedPool],
) -> Result<Vec<u8>, String> {
    let count = u32::try_from(cards.len()).map_err(|_| "卡牌数超过 u32")?;
    let mut strings = Strings::default();
    let mut lists: Vec<u32> = Vec::new();
    let mut records = vec![0u8; cards.len() * rec::SIZE];

    // 按访问冷热分区放字符串：先全部 cardId（按 id 查询只碰这一小块页），再卡名，最后卡牌文本。
    for c in cards {
        strings.add(&c.card_id)?;
    }
    for c in cards {
        strings.add(&c.name_zh)?;
        strings.add(&c.name_en)?;
    }
    for c in cards {
        strings.add(&c.text_zh)?;
        strings.add(&c.text_en)?;
    }

    for (i, c) in cards.iter().enumerate() {
        let r = &mut records[i * rec::SIZE..(i + 1) * rec::SIZE];
        put_str(r, rec::CARD_ID, strings.add(&c.card_id)?);
        put_u32(r, rec::DBF_ID, c.dbf_id as u32);
        put_i32(r, rec::COST, c.cost);
        put_i32(r, rec::ATTACK, c.attack);
        put_i32(r, rec::HEALTH, c.health);
        put_i32(r, rec::OVERLOAD, c.overload);
        put_i32(r, rec::COST_BLOOD, c.cost_blood);
        put_i32(r, rec::COST_FROST, c.cost_frost);
        put_i32(r, rec::COST_UNHOLY, c.cost_unholy);
        put_i32(r, rec::MULTIPLE_CLASSES, c.multiple_classes);
        put_i32(r, rec::TOURIST, c.tourist);
        put_i32(r, rec::HERO_POWER_DBF_ID, c.hero_power_dbf_id);
        put_u32(r, rec::SET, c.set.unwrap_or(format::NO_SET));
        put_u16(r, rec::CARD_TYPE, c.card_type);
        put_u16(r, rec::FACTION, c.faction);
        r[rec::RARITY] = c.rarity;
        r[rec::CLASS] = c.class;
        r[rec::RACE] = c.race;
        r[rec::MULTI_CLASS_GROUP] = c.multi_class_group;
        r[rec::SPELL_SCHOOL] = c.spell_school;
        let mut flags = 0u8;
        for (on, bit) in [
            (c.collectible, format::FLAG_COLLECTIBLE),
            (c.is_standard, format::FLAG_IS_STANDARD),
            (c.hide_stats, format::FLAG_HIDE_STATS),
            (c.zilliax_functional_module, format::FLAG_ZILLIAX_FUNCTIONAL),
            (c.zilliax_cosmetic_module, format::FLAG_ZILLIAX_COSMETIC),
            (c.is_old_god, format::FLAG_OLD_GOD),
            (c.hide_cost, format::FLAG_HIDE_COST),
        ] {
            if on {
                flags |= bit;
            }
        }
        r[rec::FLAGS] = flags;
        r[rec::RACES_LEN] = len_u8(c.races.len(), "races", &c.card_id)?;
        r[rec::RACE_TAGS_LEN] = len_u8(c.race_tags.len(), "race_tags", &c.card_id)?;
        r[rec::MECHANICS_LEN] = len_u8(c.mechanics.len(), "mechanics", &c.card_id)?;
        let start = u32::try_from(lists.len()).map_err(|_| "列表池超过 u32")?;
        put_u32(r, rec::LISTS_START, start);
        lists.extend_from_slice(&c.races);
        lists.extend_from_slice(&c.race_tags);
        lists.extend_from_slice(&c.mechanics);
        put_str(r, rec::NAME_ZH, strings.add(&c.name_zh)?);
        put_str(r, rec::NAME_EN, strings.add(&c.name_en)?);
        put_str(r, rec::TEXT_ZH, strings.add(&c.text_zh)?);
        put_str(r, rec::TEXT_EN, strings.add(&c.text_en)?);
    }

    // card_id 索引：同一 card_id 旧版 `cardsById` 后写覆盖先写，只留最后一张。
    let mut last_by_id: HashMap<&str, u32> = HashMap::new();
    for (i, c) in cards.iter().enumerate() {
        last_by_id.insert(&c.card_id, i as u32);
    }
    let mut id_index: Vec<(u64, u32)> = last_by_id
        .iter()
        .map(|(id, &i)| (format::fnv64(id.as_bytes()), i))
        .collect();
    id_index.sort_unstable();
    let mut id_bytes = Vec::with_capacity(id_index.len() * format::ID_INDEX_ENTRY);
    for (h, i) in &id_index {
        id_bytes.extend_from_slice(&h.to_le_bytes());
        id_bytes.extend_from_slice(&i.to_le_bytes());
        id_bytes.extend_from_slice(&0u32.to_le_bytes());
    }

    let mut dbf_index: Vec<(u32, u32)> = cards
        .iter()
        .enumerate()
        .map(|(i, c)| (c.dbf_id as u32, i as u32))
        .collect();
    dbf_index.sort_unstable();
    let mut dbf_bytes = Vec::with_capacity(dbf_index.len() * format::DBF_INDEX_ENTRY);
    for (d, i) in &dbf_index {
        dbf_bytes.extend_from_slice(&d.to_le_bytes());
        dbf_bytes.extend_from_slice(&i.to_le_bytes());
    }

    let mut bitmap = vec![0u64; cards.len().div_ceil(64)];
    for (i, c) in cards.iter().enumerate() {
        if c.collectible {
            bitmap[i / 64] |= 1 << (i % 64);
        }
    }
    let bitmap_bytes: Vec<u8> = bitmap.iter().flat_map(|w| w.to_le_bytes()).collect();

    let mut term_bytes = Vec::with_capacity(4 + terms.len() * format::TERM_ENTRY);
    term_bytes.extend_from_slice(
        &u32::try_from(terms.len())
            .map_err(|_| "词条数超过 u32")?
            .to_le_bytes(),
    );
    for (k, v) in terms {
        let k = strings.add(k)?;
        let v = strings.add(v)?;
        for x in [k.0, k.1, v.0, v.1] {
            term_bytes.extend_from_slice(&x.to_le_bytes());
        }
    }

    let list_bytes: Vec<u8> = lists.iter().flat_map(|v| v.to_le_bytes()).collect();
    let pool_bytes = encode_pools(pools)?;

    let mut sections: [&[u8]; format::SECTION_COUNT] = [&[]; format::SECTION_COUNT];
    sections[format::SEC_CARDS] = &records;
    sections[format::SEC_STRINGS] = &strings.blob;
    sections[format::SEC_LISTS] = &list_bytes;
    sections[format::SEC_ID_INDEX] = &id_bytes;
    sections[format::SEC_DBF_INDEX] = &dbf_bytes;
    sections[format::SEC_COLLECTIBLE] = &bitmap_bytes;
    sections[format::SEC_TERMS] = &term_bytes;
    sections[format::SEC_STATIC_POOLS] = &pool_bytes;

    let mut out = vec![0u8; format::HEADER_SIZE];
    out[0..8].copy_from_slice(&format::MAGIC);
    put_u32(&mut out, 8, format::VERSION);
    put_u32(&mut out, 12, build);
    put_u32(&mut out, 16, count);
    put_u32(&mut out, 20, format::SECTION_COUNT as u32);
    for (s, data) in sections.iter().enumerate() {
        while !out.len().is_multiple_of(8) {
            out.push(0);
        }
        let off = u32::try_from(out.len()).map_err(|_| ".bin 超过 4 GiB")?;
        let len = u32::try_from(data.len()).map_err(|_| "段超过 4 GiB")?;
        put_u32(&mut out, 24 + s * 8, off);
        put_u32(&mut out, 24 + s * 8 + 4, len);
        out.extend_from_slice(data);
    }
    Ok(out)
}
