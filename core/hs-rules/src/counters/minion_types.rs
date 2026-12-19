//! 随从类型匹配（旧版 `MinionTypesPlayedThisGameCounter.swift:11-160`）。
//!
//! 每打出一张有类型的随从记一条「它能算作哪些类型」，计数 = 这些条目与 12 种类型的最大二分匹配。
//! 旧版用 `Dictionary` / `Set` 存匹配，但增广顺序只看条目次序与卡上的类型次序，取出来的东西又都排过序，
//! 所以结果与字典遍历顺序无关；这里换成按类型下标的数组，逐步照抄。

use hs_carddb::{Card, CardIdx, Race};

/// 旧版 `minionTypes`：参与计数的 12 种类型，保持次序。
pub const MINION_TYPES: [Race; 12] = [
    Race::Beast,
    Race::Demon,
    Race::Draenei,
    Race::Dragon,
    Race::Elemental,
    Race::Mechanical,
    Race::Murloc,
    Race::Naga,
    Race::Pirate,
    Race::Quilboar,
    Race::Totem,
    Race::Undead,
];

/// 一张随从能算作的类型（`MINION_TYPES` 下标，按卡上的次序；全类型为整张表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TypeList {
    items: [u8; 12],
    len: u8,
}

impl TypeList {
    /// 旧版 `getTypes(_:)`。
    pub(super) fn of(card: &Card) -> Self {
        let mut out = Self {
            items: [0; 12],
            len: 0,
        };
        // `isAllRace()` 只看前两个类型。
        if has_race(card, Race::All) {
            for (i, slot) in out.items.iter_mut().enumerate() {
                *slot = i as u8;
            }
            out.len = 12;
            return out;
        }
        for race in card.races() {
            if let Some(i) = MINION_TYPES.iter().position(|&t| t == race)
                && usize::from(out.len) < out.items.len()
            {
                out.items[usize::from(out.len)] = i as u8;
                out.len += 1;
            }
        }
        out
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn as_slice(&self) -> &[u8] {
        &self.items[..usize::from(self.len)]
    }

    /// 换成种族；全类型归成 [`Race::All`] 一项（旧版 `formatTypeSet`）。
    fn races(&self) -> Vec<Race> {
        if usize::from(self.len) == MINION_TYPES.len() {
            return vec![Race::All];
        }
        self.as_slice()
            .iter()
            .map(|&i| MINION_TYPES[usize::from(i)])
            .collect()
    }
}

/// 旧版 `hasRace(_:)`：只看前两个类型。
pub(super) fn has_race(card: &Card, race: Race) -> bool {
    card.races().take(2).any(|r| r == race)
}

/// 打出的一张随从：`(实体 id, 卡)`；类型由卡现算，检查点里少存一份。
pub(super) type PlayedMinion = (u32, CardIdx);

/// 匹配结果：类型下标 → 条目下标。
type Matching = [Option<usize>; 12];

fn types_of(minions: &[PlayedMinion]) -> Vec<TypeList> {
    let db = hs_carddb::db();
    minions
        .iter()
        .map(|&(_, c)| TypeList::of(&db.card(c)))
        .collect()
}

/// 旧版 `tryAugment(_:_:_:)`。
fn try_augment(
    types: &[TypeList],
    minion: usize,
    visited: &mut u16,
    matched: &mut Matching,
) -> bool {
    for &t in types[minion].as_slice() {
        let t = usize::from(t);
        if *visited & (1 << t) != 0 {
            continue;
        }
        *visited |= 1 << t;
        let free = match matched[t] {
            None => true,
            Some(holder) => try_augment(types, holder, visited, matched),
        };
        if free {
            matched[t] = Some(minion);
            return true;
        }
    }
    false
}

/// 旧版 `buildMatching()`。
fn build_matching(types: &[TypeList]) -> Matching {
    let mut matched = Matching::default();
    for i in 0..types.len() {
        try_augment(types, i, &mut 0, &mut matched);
    }
    matched
}

/// 计数：最大匹配的大小。
pub(super) fn count(minions: &[PlayedMinion]) -> i64 {
    build_matching(&types_of(minions)).iter().flatten().count() as i64
}

/// 旧版 `getUnplayedTypes()`：还没锁死的类型（换一种匹配就能空出来），位图。
fn unplayed_mask(types: &[TypeList], matched: &Matching) -> u16 {
    let mut out = 0;
    for t in 0..MINION_TYPES.len() {
        let mut copy = *matched;
        let mut visited = 1 << t;
        let open = match copy[t] {
            None => true,
            Some(holder) => try_augment(types, holder, &mut visited, &mut copy),
        };
        if open {
            out |= 1 << t;
        }
    }
    out
}

/// 还没锁死的类型，按 [`MINION_TYPES`] 次序。
pub(super) fn unplayed(minions: &[PlayedMinion]) -> Vec<Race> {
    let types = types_of(minions);
    let mask = unplayed_mask(&types, &build_matching(&types));
    (0..MINION_TYPES.len())
        .filter(|t| mask & (1 << t) != 0)
        .map(|t| MINION_TYPES[t])
        .collect()
}

/// 显示用：`(确定的类型, 每张还能换着算的随从的类型表)`（旧版 `valueToShow` 的 `definite` / `flexible`，
/// 排序留给渲染）。
pub(super) fn breakdown(minions: &[PlayedMinion]) -> (Vec<Race>, Vec<Vec<Race>>) {
    let types = types_of(minions);
    let matched = build_matching(&types);
    let open = unplayed_mask(&types, &matched);
    let mut definite = Vec::new();
    let mut flexible = Vec::new();
    for (t, holder) in matched.iter().enumerate() {
        match holder {
            Some(_) if open & (1 << t) == 0 => definite.push(MINION_TYPES[t]),
            Some(h) => flexible.push(types[*h].races()),
            None => {}
        }
    }
    (definite, flexible)
}
