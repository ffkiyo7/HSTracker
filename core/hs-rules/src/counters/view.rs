//! 计数器视图：可见性、数值与要列出的卡（旧版各计数器的 `shouldShow` / `valueToShow` /
//! `getCardsToDisplay`，加 `BaseCounter` 的公共部分）。状态与上下文的纯函数，不改状态。
//!
//! # 合法卡表
//!
//! 对手一侧多半要猜「他可能带这张牌吗」（`opponentMayHaveRelevantCards`）：先按赛制合法性过滤，再按职业
//! 过滤。旧版的合法卡表是联网取的；没有网络时的兜底 `isCardFromFormatFallback(card: Card(id:))`
//! （`CardLegalityChecker.swift:47-54`）拿的是不查卡库的空卡，`set` 恒为 nil，于是**恒为不合法**。
//! 离线导出的 Oracle 就是这种状态。[`ViewInput::legal`] 为 `None` 时照抄这个结果；有卡表时按卡表判断。

use std::collections::BTreeSet;
use std::sync::LazyLock;

use hs_carddb::{Card, CardClass, CardIdx, CardSet, CardType, GameTag, MultiClassGroup};
use hs_model::{EntityCardRef, Side};

use super::ids;
use super::minion_types;
use super::registry::CounterId;
use super::state::{Counters, SideCounters, side_index, stats_slot};
use super::value::CounterValue;
use crate::related::hidden_from_by_card_id;

/// 算视图要的外部信息。只在构筑对局里才有计数器可显示，见 [`ViewInput::is_traditional`]。
#[derive(Debug, Clone, Default)]
pub struct ViewInput<'a> {
    /// `isTraditionalHearthstoneMatch`；否则全部不可见。
    pub is_traditional: bool,
    /// 「在我方套牌里或已知在我方手上」的牌（旧版 `inDeckOrKnown`）。双方计数器查的都是我方。
    pub known: KnownCards,
    /// 当前赛制的合法卡；`None` = 没有卡表，照抄旧版离线时的「全不合法」。
    pub legal: Option<&'a BTreeSet<CardIdx>>,
    /// 双方 `originalClass`。
    pub classes: [Option<CardClass>; 2],
    /// 双方场上的英雄（旧版 `player.hero?.cardId ?? ""`）。
    pub heroes: [EntityCardRef; 2],
    /// `opponent.deckCopiedFromEnemy`（艾萨琳娜把我方半副套牌塞给了对手）。
    pub opponent_deck_copied: bool,
    /// 对手手牌 / 战场 / 牌库里由别的牌造出来的实体：`(它的卡, 造它的卡)`。
    pub opponent_generated: Vec<(&'a EntityCardRef, CardIdx)>,
}

/// 我方已知卡的集合。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownCards(Vec<CardIdx>);

impl FromIterator<CardIdx> for KnownCards {
    fn from_iter<T: IntoIterator<Item = CardIdx>>(iter: T) -> Self {
        let mut v: Vec<CardIdx> = iter.into_iter().collect();
        v.sort_unstable();
        v.dedup();
        Self(v)
    }
}

impl KnownCards {
    fn contains(&self, card: CardIdx) -> bool {
        self.0.binary_search(&card).is_ok()
    }

    /// `inPlayerDeckOrKnown(cardIds:)`
    fn any(&self, cards: &[CardIdx]) -> bool {
        cards.iter().any(|&c| self.contains(c))
    }

    /// `getCardsInDeckOrKnown(cardIds:)`
    fn filter(&self, cards: &[CardIdx]) -> Vec<EntityCardRef> {
        refs(cards.iter().copied().filter(|&c| self.contains(c)))
    }
}

/// 一个计数器要显示的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterView {
    /// 哪个计数器。
    pub counter: CounterId,
    /// 属于哪一方。
    pub side: Side,
    /// 自动判断的可见性（用户覆盖归阶段 4）。
    pub visible: bool,
    /// 旧版 `hasValue`。
    pub has_value: bool,
    /// 数值；中文文本见 [`super::text::render`]。
    pub value: CounterValue,
    /// 旧版 `sortValue`。
    pub sort_value: i64,
    /// 旧版 `getCardsToDisplay()`，保持次序；不可见又没有值时不算，为空。
    pub cards: Vec<EntityCardRef>,
    /// 艾萨琳娜镜像补的卡（旧版 `cardsToDisplay` 另外并进去的那部分）；没镜像时为空。
    pub mirrored_cards: Vec<EntityCardRef>,
}

fn refs(cards: impl IntoIterator<Item = CardIdx>) -> Vec<EntityCardRef> {
    cards.into_iter().map(EntityCardRef::Known).collect()
}

/// 全部可收藏的星灵牌（旧版 `_protossMinions`，`Cards.collectible()` 的口径）。
static PROTOSS_CARDS: LazyLock<Vec<CardIdx>> = LazyLock::new(|| {
    hs_carddb::db()
        .iter()
        .filter(|c| c.faction() == Some(GameTag::Protoss) && listed_collectible(c))
        .map(|c| c.idx())
        .collect()
});

/// `Cards.collectible()`（`Cards.swift:130-136`）。
fn listed_collectible(c: &Card) -> bool {
    let hidden = match c.card_type() {
        CardType::HeroPower => true,
        CardType::Hero => matches!(c.set(), Some(CardSet::Expert1 | CardSet::HeroSkins)),
        _ => false,
    };
    (c.collectible() && !hidden) || c.set() == Some(CardSet::WildEvent)
}

/// 双职业组（`Card.swift:219-244`）。
pub(crate) fn group_has_class(group: MultiClassGroup, class: CardClass) -> bool {
    use CardClass as K;
    use MultiClassGroup as G;
    let classes: &[CardClass] = match group {
        G::GrimyGoons => &[K::Hunter, K::Paladin, K::Warrior],
        G::JadeLotus => &[K::Druid, K::Rogue, K::Shaman],
        G::Kabal => &[K::Mage, K::Priest, K::Warlock],
        G::PaladinPriest => &[K::Paladin, K::Priest],
        G::PriestWarlock => &[K::Priest, K::Warlock],
        G::WarlockDemonhunter => &[K::Warlock, K::Demonhunter],
        G::HunterDemonhunter => &[K::Hunter, K::Demonhunter],
        G::DruidHunter => &[K::Druid, K::Hunter],
        G::DruidShaman => &[K::Druid, K::Shaman],
        G::MageShaman => &[K::Mage, K::Shaman],
        G::MageRogue => &[K::Mage, K::Rogue],
        G::RogueWarrior => &[K::Rogue, K::Warrior],
        G::PaladinWarrior => &[K::Paladin, K::Warrior],
        G::MageHunter => &[K::Mage, K::Hunter],
        G::HunterDeathknight => &[K::Hunter, K::Deathknight],
        G::DeathknightPaladin => &[K::Deathknight, K::Paladin],
        G::PaladinShaman => &[K::Paladin, K::Shaman],
        G::ShamanWarrior => &[K::Shaman, K::Warrior],
        G::WarriorDemonhunter => &[K::Warrior, K::Demonhunter],
        G::DemonhunterRogue => &[K::Demonhunter, K::Rogue],
        G::RoguePriest => &[K::Rogue, K::Priest],
        G::PriestDruid => &[K::Priest, K::Druid],
        G::DruidWarlock => &[K::Druid, K::Warlock],
        G::WarlockMage => &[K::Warlock, K::Mage],
        _ => &[],
    };
    classes.contains(&class)
}

/// 游客能带走这张胜地历险记的牌的职业（`Card.swift:259-270`、`:337-351`）。
fn tourist_visit_class(c: &Card) -> Option<CardClass> {
    use CardClass as K;
    if c.tourist() > 0 || c.set() != Some(CardSet::IslandVacation) {
        return None;
    }
    Some(match c.class() {
        K::Rogue => K::Paladin,
        K::Warlock => K::Rogue,
        K::Deathknight => K::Warlock,
        K::Shaman => K::Deathknight,
        K::Demonhunter => K::Shaman,
        K::Priest => K::Demonhunter,
        K::Hunter => K::Priest,
        K::Warrior => K::Hunter,
        K::Druid => K::Warrior,
        K::Mage => K::Druid,
        _ => return None,
    })
}

impl ViewInput<'_> {
    fn is_legal(&self, card: CardIdx) -> bool {
        self.legal.is_some_and(|l| l.contains(&card))
    }

    /// `filterCardsByClassAndFormat`。
    fn relevant<'c>(
        &self,
        cards: &'c [CardIdx],
        side: Side,
        ignore_neutral: bool,
    ) -> impl Iterator<Item = CardIdx> + use<'_, 'c> {
        let class = self.classes[side_index(side)];
        cards.iter().copied().filter(move |&idx| {
            let Some(class) = class else {
                return false;
            };
            if !self.is_legal(idx) || hidden_from_by_card_id(idx) {
                return false;
            }
            let c = hs_carddb::db().card(idx);
            c.class() == class
                || group_has_class(c.multi_class_group(), class)
                || tourist_visit_class(&c) == Some(class)
                || (!ignore_neutral && c.class() == CardClass::Neutral)
        })
    }

    /// `opponentMayHaveRelevantCards(ignoreNeutral:)`。
    fn opponent_may_have(&self, cards: &[CardIdx], ignore_neutral: bool) -> bool {
        self.relevant(cards, Side::Opponent, ignore_neutral)
            .next()
            .is_some()
    }

    /// 最常见的一种列法：我方列已知的，对手列职业与赛制对得上的。
    fn usual_cards(&self, cards: &[CardIdx], side: Side) -> Vec<EntityCardRef> {
        match side {
            Side::Player => self.known.filter(cards),
            Side::Opponent => refs(self.relevant(cards, side, false)),
        }
    }

    /// 对手手上有没有 `maker` 造出来的、`card_ok` 认得的牌。
    fn opponent_generated_by(
        &self,
        maker: CardIdx,
        card_ok: impl Fn(&EntityCardRef) -> bool,
    ) -> bool {
        self.opponent_generated
            .iter()
            .any(|(card, creator)| *creator == maker && card_ok(card))
    }
}

/// 旧版 `mirrorsPlayerDeck = false` 的三个：只给我方看的本回合计数。
const fn mirrors_player_deck(id: CounterId) -> bool {
    !matches!(
        id,
        CounterId::CardsDrawnThisTurn
            | CounterId::CardsPlayedThisTurn
            | CounterId::MinionsDiedThisTurn
    )
}

/// 旧版 `shouldShow()`（不含构筑闸门）。
fn should_show(id: CounterId, side: Side, s: &SideCounters, input: &ViewInput<'_>) -> bool {
    use CounterId as C;
    let related = id.spec().related;
    let n = s.n[id as usize];
    let player = side == Side::Player;
    let known = || input.known.any(related);
    // 对手：数值超过 `min` 且可能带相关牌
    let opponent_over = |min: i64| n > min && input.opponent_may_have(related, false);
    // 我方只看带没带，对手看数值
    let usual = |min: i64| {
        if player { known() } else { opponent_over(min) }
    };
    // 同上，但我方有了数值也显示
    let usual_or_counted = || {
        if player {
            n > 0 || known()
        } else {
            opponent_over(0)
        }
    };
    match id {
        C::AbyssalCurse
        | C::AsteroidExtraDamage
        | C::ExtraAnimalCompanion
        | C::Imbue
        | C::LeylineCostReduction
        | C::LeylineEffectIncrease
        | C::LeylineExtraTrigger => n > 0,
        C::DeathwingDiscount => n != 0,
        C::DiveTheGolakkaDepthsBuff | C::Kiljaeden | C::SilverHandRecruitBuff => {
            n > 0 || stats_slot(id).is_some_and(|i| s.health[i] > 0)
        }
        C::AnachronosTurn => s.anachronos_in_play > 0,
        C::AnimalCompanion => n > 3,
        C::AshalonRidgeGuardian => !s.adapts.is_empty(),
        C::AvianaElunesChosenTurn => s.aviana_in_play > 0,
        C::TyrandeSpellsPlayed => s.tyrande_in_play > 0,
        C::WheelOfDeathTurns => s.wheel_in_play,
        // 只给我方看
        C::AmountHealedThisGame
        | C::BeastsSummonedThisGame
        | C::CardsDrawnThisTurn
        | C::CardsPlayedThisTurn
        | C::CardsThatDidntStartInDeckPlayed
        | C::ExpensiveSpellsPlayed
        | C::FriendlyAttacksThisGame
        | C::MinionsDiedThisTurn
        | C::OverloadThisGame => player && known(),
        C::CapturedArchmage
        | C::CthunAbilitiesTriggered
        | C::ElwynnBoar
        | C::Galakrond
        | C::Herald
        | C::HolySpellsPlayed
        | C::InfestTheScullery
        | C::PaladinCardsPlayed
        | C::SpellsPlayedInCharacters
        | C::TimethiefRafaam => usual(0),
        C::DiscoversThisGame | C::HeroPowersThisGame | C::PlayedDragons | C::SummonedDragons => {
            usual(1)
        }
        C::CardsPlayedFor2Mana => usual(2),
        C::DeathrattleMinionsSummonedThisGame => usual(4),
        C::BloodRunesPlayed => usual(5),
        C::SelfDamage => usual(7),
        C::ManaSpentOnMinionsThisGame => usual(20),
        C::AstralAutomaton
        | C::ChaoticTendril
        | C::ExcavateTier
        | C::JadeDisplay
        | C::JadeGolem
        | C::LibramCostReduction
        | C::PogoHopper => usual_or_counted(),
        C::ProtossMinionCostReduction => {
            if player {
                n > 0 || input.known.any(&PROTOSS_CARDS)
            } else {
                opponent_over(0)
            }
        }
        C::Cthun => {
            if player {
                known()
            } else {
                (n > 2 || s.health[0] > 2) && input.opponent_may_have(related, false)
            }
        }
        // 对手只认职业牌，不认中立牌
        C::MinionTypesPlayedThisGame | C::PlayedSpellSchools => {
            if player {
                known()
            } else {
                n > 1 && input.opponent_may_have(related, true)
            }
        }
        C::PlayedSpells => {
            if player {
                known()
            } else {
                n > 7 && input.opponent_may_have(related, true)
            }
        }
        // 旧版显示过一次就一直显示（`shownBefore`）
        C::ElementalTurnSequence => {
            if player {
                known()
            } else {
                s.elemental_reached_three && input.opponent_may_have(related, true)
            }
        }
        // CardsDrawnThisGameCounter.swift:34-38：对手只认潜行者
        C::CardsDrawnThisGame => {
            if player {
                known()
            } else {
                input.classes[1] == Some(CardClass::Rogue)
                    && input.is_legal(id.spec().display_card)
                    && n >= 10
            }
        }
        // ColossusCounter.swift:29-50：也可能是母舰造的
        C::Colossus => {
            if player {
                known()
            } else {
                opponent_over(1)
                    || input.opponent_generated_by(ids::MOTHERSHIP, |c| {
                        c.is_none() || c.is(id.spec().display_card)
                    })
            }
        }
        C::Fatigue => {
            n > 0
                || if player {
                    known()
                } else {
                    input.known.any(&ids::FATIGUE_FOR_OPPONENT)
                }
        }
        // FriendlyMinionsDiedThisGameCounter.swift:31-48
        C::FriendlyMinionsDiedThisGame => {
            if player {
                known() || (n >= 10 && input.known.any(&[ids::MALORNE]))
            } else {
                opponent_over(9)
                    || input.opponent_generated_by(ids::MALORNE, |c| c.is(ids::AESSINA))
            }
        }
        // 我方带着同一张牌时，对手那份就是重复的
        C::MinionsDiedThisGame => {
            if player {
                known()
            } else {
                !known() && input.opponent_may_have(related, false)
            }
        }
        C::TheCeaselessExpanse => {
            if player {
                known()
            } else {
                !known() && opponent_over(49)
            }
        }
        C::VoidSoul => {
            if player {
                known()
            } else {
                n > 1
            }
        }
        C::Ysondre => {
            if player {
                known()
            } else {
                opponent_over(0) || s.opponent_had_ysondre
            }
        }
    }
}

/// 旧版 `getCardsToDisplay()`。
fn cards_to_display(
    id: CounterId,
    side: Side,
    s: &SideCounters,
    input: &ViewInput<'_>,
) -> Vec<EntityCardRef> {
    use CounterId as C;
    let spec = id.spec();
    let n = s.n[id as usize];
    let player = side == Side::Player;
    match id {
        C::AbyssalCurse if !player => refs([spec.display_card]),
        // 固定列自己那张
        C::AsteroidExtraDamage
        | C::AvianaElunesChosenTurn
        | C::DiveTheGolakkaDepthsBuff
        | C::JadeGolem
        | C::Kiljaeden
        | C::TyrandeSpellsPlayed
        | C::WheelOfDeathTurns => refs([spec.display_card]),
        // 固定列全部关联卡
        C::AstralAutomaton
        | C::CapturedArchmage
        | C::CardsPlayedFor2Mana
        | C::ChaoticTendril
        | C::Cthun
        | C::ElwynnBoar
        | C::ExtraAnimalCompanion
        | C::FriendlyAttacksThisGame
        | C::InfestTheScullery
        | C::JadeDisplay
        | C::LeylineCostReduction
        | C::LeylineEffectIncrease
        | C::LeylineExtraTrigger
        | C::PogoHopper
        | C::Ysondre => refs(spec.related.iter().copied()),
        // 双方都只列我方已知的
        C::CardsPlayedThisTurn
        | C::CardsThatDidntStartInDeckPlayed
        | C::MinionsDiedThisTurn
        | C::OverloadThisGame
        | C::VoidSoul => input.known.filter(spec.related),
        C::AnachronosTurn => {
            let [player_hero, opponent_hero] = &input.heroes;
            let mut out = Vec::new();
            for (hero, minions) in [
                (opponent_hero, &s.anachronos_opponent_minions),
                (player_hero, &s.anachronos_player_minions),
            ] {
                if !minions.is_empty() {
                    out.push(hero.clone());
                    out.extend(minions.iter().cloned());
                }
            }
            out
        }
        C::AnimalCompanion if player => refs(s.companions),
        C::AnimalCompanion => refs(s.known_companions.iter().copied()),
        C::AshalonRidgeGuardian => refs(s.adapts.iter().copied()),
        C::CthunAbilitiesTriggered if n > 0 => refs(
            ids::CTHUN_ABILITIES
                .into_iter()
                .enumerate()
                .filter(|(i, _)| s.cthun_used & (1 << i) != 0)
                .map(|(_, c)| c),
        ),
        C::ExcavateTier => {
            let rewards = usize::try_from(n)
                .ok()
                .and_then(|i| ids::EXCAVATE_REWARDS.get(i))
                .copied()
                .unwrap_or_default();
            refs(input.relevant(rewards, side, false))
        }
        C::Fatigue if !player => {
            let mut out = input.known.filter(&ids::FATIGUE_FOR_OPPONENT);
            out.extend(input.usual_cards(spec.related, side));
            out
        }
        C::FriendlyMinionsDiedThisGame => {
            let mut out = input.usual_cards(spec.related, side);
            if player {
                out.extend(input.known.filter(&[ids::MALORNE]));
            } else if out.is_empty() {
                out.push(EntityCardRef::Known(ids::AESSINA));
            }
            out
        }
        C::TimethiefRafaam => refs(s.rafaams.iter().map(|r| r.1)),
        _ => input.usual_cards(spec.related, side),
    }
}

/// 旧版 `valueToShow()` 的结构化值。
fn value(id: CounterId, s: &SideCounters) -> CounterValue {
    use CounterId as C;
    use CounterValue as V;
    let n = s.n[id as usize];
    match id {
        C::AnachronosTurn => V::Turns { done: n, of: 2 },
        C::AvianaElunesChosenTurn | C::TyrandeSpellsPlayed => V::Turns { done: n, of: 3 },
        C::CthunAbilitiesTriggered => V::Progress { done: n, of: 4 },
        C::ManaSpentOnMinionsThisGame => V::Progress {
            done: n.min(30),
            of: 30,
        },
        C::AnimalCompanion => V::Cost(n),
        C::FriendlyAttacksThisGame => V::CostNow((9 - n).max(0)),
        C::AshalonRidgeGuardian => V::Empty,
        C::AsteroidExtraDamage => V::Damage(2 + n),
        C::Colossus => V::DoubleDamage(n + 1),
        C::AstralAutomaton => V::Stats(n + 1, n + 2),
        C::Cthun => V::Stats(n + 6, s.health[0] + 6),
        C::JadeDisplay => V::Stats(n + 1, n + 1),
        C::JadeGolem => {
            let size = (n + 1).min(30);
            V::Stats(size, size)
        }
        C::PogoHopper => V::Stats(2 * n + 1, 2 * n + 1),
        C::DiveTheGolakkaDepthsBuff | C::Kiljaeden | C::SilverHandRecruitBuff => {
            let health = stats_slot(id).map_or(0, |i| s.health[i]);
            V::Buff(n.max(0), health.max(0))
        }
        C::ChaoticTendril => V::Number((n + 1).min(10)),
        C::InfestTheScullery => V::Number((n + 2).min(10)),
        C::Fatigue | C::Ysondre => V::Number(n + 1),
        C::ExcavateTier => V::ExcavateTier(n),
        C::Imbue if s.is_hamuul => V::ImbueWithHamuul {
            imbued: n,
            toward_next: s.imbue_sub,
        },
        C::PlayedSpellSchools if n == 0 => V::Nothing,
        C::PlayedSpellSchools => V::SpellSchools(s.spell_schools),
        C::MinionTypesPlayedThisGame if n == 0 => V::Nothing,
        C::MinionTypesPlayedThisGame => {
            let (definite, flexible) = minion_types::breakdown(&s.minions_played);
            V::MinionTypes {
                count: n,
                definite,
                flexible,
            }
        }
        _ => V::Number(n),
    }
}

impl Counters {
    /// 图标卡（旧版 `cardIdToShowInUI`）：除了灌注，都是注册表里那张。
    pub fn display_card(&self, id: CounterId, side: Side) -> CardIdx {
        // ImbueCounter.swift:12-14
        if id == CounterId::Imbue && self.side(side).is_hamuul {
            return ids::BLESSING_OF_THE_GOLEM;
        }
        id.spec().display_card
    }

    /// 一个计数器的视图。
    pub fn view(&self, id: CounterId, side: Side, input: &ViewInput<'_>) -> CounterView {
        let s = self.side(side);
        let n = s.n[id as usize];
        let health = stats_slot(id).map_or(0, |i| s.health[i]);
        let has_value = n > 0 || health > 0;
        let related = id.spec().related;
        // BaseCounter.swift:119-133
        let mirrored = input.is_traditional
            && side == Side::Opponent
            && input.opponent_deck_copied
            && has_value
            && mirrors_player_deck(id)
            && input.known.any(related);
        let visible = input.is_traditional && (mirrored || should_show(id, side, s, input));
        CounterView {
            counter: id,
            side,
            visible,
            has_value,
            value: value(id, s),
            sort_value: n + health,
            cards: if has_value || visible {
                cards_to_display(id, side, s, input)
            } else {
                Vec::new()
            },
            mirrored_cards: if mirrored {
                input.known.filter(related)
            } else {
                Vec::new()
            },
        }
    }

    /// 一方全部计数器的视图，按 [`super::CounterSpec::id`] 升序。
    pub fn views(&self, side: Side, input: &ViewInput<'_>) -> Vec<CounterView> {
        CounterId::ALL
            .into_iter()
            .map(|id| self.view(id, side, input))
            .collect()
    }
}
