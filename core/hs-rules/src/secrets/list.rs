//! 奥秘面板要列的卡（旧版 `SecretsManager.getSecretList()`，:167-456）。状态的纯函数。
//!
//! 活跃的奥秘分两路：套牌里带的，与对局中被造出来的。两路各自把候选收窄到来源可能给出的范围，
//! 同名的合并计数，再按赛制选一版 id，最后按 id 合并。
//!
//! 可用范围是**卡 id** 的集合而不是种类的集合：远程奥秘池、创建者表给的都是 id，旧版也有只摘掉某一版 id
//! 的写法（见 [`created`] 里无面谜题那一支）。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use hs_carddb::{CardIdx, SpellSchool, cards, db};
use hs_model::{Entity, EntityArena, GameTag, StoredCard, Zone};

use super::pools::{Generator, Tutor, generator_of, tutor_of};
use super::state::{ActiveSecret, Secrets};
use super::table::{SecretId, SecretSet};

type Ids = BTreeSet<CardIdx>;

/// 联网取的当期奥秘池（旧版 `AvailableSecretsProvider`）。离线与目前的引擎都没有，按卡库推。
#[derive(Debug, Clone, Default)]
pub struct SecretPools {
    /// `byType`：键为 `GT_ARENA` 这样的对局类型，或 `FT_WILD` 这样的赛制；先查前者。
    pub by_type: Option<BTreeMap<String, Ids>>,
    /// `createdByTypeByCreator`：对局类型（照抄旧版，**小写** `gt_arena`）→ 创建者 → 它能造出的奥秘。
    pub created_by_creator: Option<BTreeMap<String, BTreeMap<CardIdx, Ids>>>,
}

/// 算卡表要看的场面。
#[derive(Debug, Clone)]
pub struct ListInput<'a> {
    /// 实体表。
    pub entities: &'a EntityArena,
    /// 我方 `PlayerID`。
    pub player_id: i64,
    /// `GameType=`，如 `GT_RANKED`。
    pub game_type: &'a str,
    /// `FormatType=`，如 `FT_WILD`。
    pub format: &'a str,
    /// `player.revealedEntities`，按 id 升序。
    pub player_revealed: Vec<&'a Entity>,
    /// `opponent.revealedEntities`，按 id 升序。
    pub opponent_revealed: Vec<&'a Entity>,
    /// 联网奥秘池；`None` 时按卡库推。
    pub pools: Option<&'a SecretPools>,
    /// 当前赛制的合法卡；`None` = 没有卡表，照抄旧版离线时的「全不合法」。
    pub legal: Option<&'a Ids>,
}

/// 要列的卡与张数，按卡 id 升序。两张都见过的仍在表里，张数为 0。
pub fn secret_list(secrets: &Secrets, input: &ListInput<'_>) -> Vec<(CardIdx, u32)> {
    let mut rows: BTreeMap<CardIdx, u32> = BTreeMap::new();
    let parts = [created(secrets, input), from_deck(secrets, input)];
    for (s, n) in parts.into_iter().flatten() {
        *rows.entry(s.card_for_format(input.format)).or_default() += n;
    }
    rows.into_iter().collect()
}

/// 一种奥秘与它的张数。
type Counts = BTreeMap<SecretId, u32>;

fn count(secrets: impl IntoIterator<Item = SecretSet>) -> Counts {
    let mut out = Counts::new();
    for s in secrets.into_iter().flat_map(SecretSet::iter) {
        *out.entry(s).or_default() += 1;
    }
    out
}

impl<'a> ListInput<'a> {
    fn is_arena(&self) -> bool {
        matches!(self.game_type, "GT_ARENA" | "GT_UNDERGROUND_ARENA")
    }

    /// `getAvailableSecrets`（:139）
    fn available(&self) -> Ids {
        static STANDARD: LazyLock<Ids> = LazyLock::new(|| first_ids(SecretId::is_standard));
        static WILD: LazyLock<Ids> = LazyLock::new(|| first_ids(SecretId::is_wild));
        let remote = self.pools.and_then(|p| p.by_type.as_ref()).and_then(|m| {
            [self.game_type, self.format]
                .into_iter()
                .find_map(|k| m.get(k))
        });
        remote
            .unwrap_or_else(|| {
                if self.format == "FT_STANDARD" {
                    &STANDARD
                } else {
                    &WILD
                }
            })
            .clone()
    }

    /// `getCreatedBySecretsByCreator`（:157），只有竞技场有。
    fn arena_created(&self) -> Option<&'a BTreeMap<CardIdx, Ids>> {
        if !self.is_arena() {
            return None;
        }
        self.pools?
            .created_by_creator
            .as_ref()?
            .get(&self.game_type.to_lowercase())
    }

    fn opponent(&self, id: i64) -> Option<&'a Entity> {
        find(&self.opponent_revealed, id)
    }

    fn secret(&self, s: &ActiveSecret) -> Option<&'a Entity> {
        self.entities.get(s.entity)
    }

    /// 抽出这个奥秘的牌若是导师，返回它。
    fn tutor(&self, s: &ActiveSecret) -> Option<&'static Tutor> {
        let drawer = self.secret(s)?.info.drawer_id?;
        tutor_of(self.opponent(i64::from(drawer))?.card.known()?)
    }

    /// 造出这个奥秘的牌（:360 `tryGetCreator`）。我方的只认无面谜题。
    fn creator(&self, s: &ActiveSecret) -> Option<&'a Entity> {
        let id = self.secret(s)?.creator_id();
        self.opponent(id)
            .or_else(|| find(&self.player_revealed, id).filter(|e| e.card.is(cards::TIME_860)))
    }

    /// 源生之石施放的是哪个发现没选中的选项不公开，但发现来自哪张牌是公开的（:374）。
    fn origin_stone_source(&self, s: &ActiveSecret) -> Option<&'static Generator> {
        let option = self.origin_stone_option(s.entity)?;
        let source = self.opponent(option.tag(GameTag::Creator))?;
        generator_of(source.card.known()?)
    }

    /// 那次发现的任意一个选项（:393）：比奥秘小的 id 里最大的那个；没有就从施放前亮出的复制品反查。
    fn origin_stone_option(&self, secret: u32) -> Option<&'a Entity> {
        let newest = |f: &dyn Fn(&Entity) -> bool| {
            self.opponent_revealed
                .iter()
                .copied()
                .filter(|e| e.id < secret && f(e))
                .max_by_key(|e| e.id)
        };
        newest(&|e| e.tag(GameTag::WasDiscoverOption) == 1 && e.has(GameTag::Creator)).or_else(
            || {
                let cast = newest(&|e| {
                    e.has(GameTag::CopiedFromEntityId) && e.is_in_zone(Zone::Setaside)
                })?;
                self.opponent(cast.tag(GameTag::CopiedFromEntityId))
            },
        )
    }
}

fn find<'a>(sorted: &[&'a Entity], id: i64) -> Option<&'a Entity> {
    let id = u32::try_from(id).ok()?;
    sorted
        .binary_search_by_key(&id, |e| e.id)
        .ok()
        .map(|i| sorted[i])
}

fn first_ids(keep: fn(SecretId) -> bool) -> Ids {
    SecretId::all()
        .iter()
        .filter(|&&s| keep(s))
        .map(|s| s.ids()[0])
        .collect()
}

/// 没排除、来源范围里有它的候选；抽出它的牌是导师时再按派系收窄（:333-358）。
///
/// 派系取代表 id 在卡库里的真实值。旧版拿 `Card(id:)` 的空卡去比，恒不匹配，一张都不剩。
fn narrow(s: &ActiveSecret, tutor: Option<&Tutor>, available: &Ids) -> SecretSet {
    let mut out = SecretSet::EMPTY;
    for c in s.candidates().iter() {
        let offered = c.ids().iter().any(|id| available.contains(id));
        let school = |t: &Tutor| t.schools.contains(&school_of(c));
        if offered && tutor.is_none_or(school) {
            out.add(c);
        }
    }
    out
}

fn school_of(s: SecretId) -> SpellSchool {
    db().card(s.ids()[0]).spell_school()
}

/// 套牌里带的（:178 `getSecretsFromDeck`）。
fn from_deck(secrets: &Secrets, input: &ListInput<'_>) -> Counts {
    let is_created = |s: &ActiveSecret| input.secret(s).is_some_and(|e| e.info.created);
    let available = input.available();
    let mut counts = count(
        secrets
            .active()
            .iter()
            .filter(|s| !is_created(s))
            .map(|s| narrow(s, input.tutor(s), &available)),
    );
    if matches!(
        input.game_type,
        "GT_CASUAL" | "GT_RANKED" | "GT_VS_FRIEND" | "GT_VS_AI"
    ) {
        // 一副套牌同名至多两张：开局套牌里的两张都见过了就不会再有；有可能是被造出来的则不敢断言。
        let maybe_created = secrets
            .active()
            .iter()
            .filter(|s| is_created(s))
            .fold(SecretSet::EMPTY, |acc, s| acc.union(s.candidates()));
        for (s, n) in &mut counts {
            let seen = input
                .opponent_revealed
                .iter()
                .filter(|e| {
                    e.id < 68
                        && e.is_secret()
                        && !e.info.created
                        && e.card.known().is_some_and(|c| s.is(c))
                })
                .count();
            if seen >= 2 && !maybe_created.contains(*s) {
                *n = 0;
            }
        }
    }
    counts
}

/// 对局中造出来的（:223 `getSecretsCreatedBy`）。
fn created(secrets: &Secrets, input: &ListInput<'_>) -> Counts {
    let created: Vec<&ActiveSecret> = secrets
        .active()
        .iter()
        .filter(|s| input.secret(s).is_some_and(|e| e.info.created))
        .collect();
    if created.is_empty() {
        return Counts::new();
    }
    let mut available = input.available();
    if input.is_arena() {
        return arena_created(&created, input, &available);
    }
    count(created.into_iter().map(|s| {
        let creator = input.creator(s);
        let card = creator.and_then(|c| c.card.known());
        let from = |g: &Generator| pool_ids(g.pool.secrets(input.legal));
        if let Some(creator) = creator.filter(|_| card == Some(cards::TIME_860)) {
            // 无面谜题：双方各得一个，存着的是我方坟场里可能被选走的奥秘。
            let stored = creator.info.stored_cards.iter().filter_map(|c| match c {
                StoredCard::Card(c) => c.known(),
                StoredCard::Entity(_) => None,
            });
            if creator.info.stored_cards.is_empty() {
                return narrow(s, None, &available);
            }
            if creator.is_controlled_by(input.player_id) {
                return narrow(s, None, &stored.collect());
            }
            // 照抄旧版：摘掉的是 id，只对代表 id 有效；而且摘完一直生效，后面的奥秘也少了它。
            if let Some(StoredCard::Card(last)) = creator.info.stored_cards.last()
                && let Some(last) = last.known()
            {
                available.remove(&last);
            }
            return narrow(s, None, &available);
        }
        if card == Some(cards::TLC_460t) {
            // 源生之石
            return match input.origin_stone_source(s) {
                Some(g) => narrow(s, None, &from(g)),
                None => narrow(s, None, &available),
            };
        }
        let tutor = input.tutor(s);
        match card.and_then(generator_of) {
            Some(g) => narrow(s, tutor, &from(g)),
            None => narrow(s, tutor, &available),
        }
    }))
}

fn pool_ids(set: SecretSet) -> Ids {
    set.iter().flat_map(|s| s.ids().iter().copied()).collect()
}

/// 竞技场（:280 `getArenaCreatedSecrets`）：有创建者表就按表收窄，创建者只认对手的。
fn arena_created(created: &[&ActiveSecret], input: &ListInput<'_>, available: &Ids) -> Counts {
    let by_creator = input.arena_created();
    count(created.iter().map(|s| {
        let pool = by_creator.and_then(|m| {
            let id = input.secret(s)?.creator_id();
            m.get(&input.opponent(id)?.card.known()?)
        });
        narrow(s, input.tutor(s), pool.unwrap_or(available))
    }))
}
