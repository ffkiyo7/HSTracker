//! 计数器状态与分发（旧版各计数器的 `handleTagChange` / `handleChoicePicked`，逐个照抄）。
//!
//! 有 7 个不照抄：旧版有错、这里改成符合卡面的行为，分支注释里写「旧版」错在哪——`CardsPlayedFor2Mana`、
//! `PaladinCardsPlayed`、`HolySpellsPlayed`、`TheCeaselessExpanse`、`ChaoticTendril`、`PogoHopper`、
//! `TimethiefRafaam`。与 Oracle 的差异登记在 `hs-oracle/src/deviation.rs`。
//!
//! 每个分支的注释写旧文件行号（`Counters/<类名>.swift`）。控制者的判断旧版有几种写法、互不等价，
//! 收在 [`Cx`] 的四个方法里，逐个照抄原文用的那种，不统一。

use std::sync::LazyLock;

use hs_carddb::{Card, CardClass, CardIdx, CardType, DbfId, Race, SpellSchool};
use hs_model::{Entity, EntityArena, EntityCardRef, GameTag, GuessedCardState, Side, Zone};

use super::ids;
use super::minion_types::{self, PlayedMinion, TypeList, has_race};
use super::registry::{COUNTER_COUNT, CounterId, SPECS, Subscription};

/// 当前区块里计数器要看的部分。
#[derive(Debug, Clone, Copy)]
pub struct BlockRef<'a> {
    /// 区块 id。
    pub id: u32,
    /// `BlockType=`。
    pub block_type: Option<&'a str>,
    /// 区块实体的卡。
    pub card: &'a EntityCardRef,
}

/// 一条标签变化（标签动作执行**之后**的状态）。只在构筑对局、实体存在时才该构造。
#[derive(Debug, Clone, Copy)]
pub struct TagEvent<'a> {
    /// 全部实体。
    pub entities: &'a EntityArena,
    /// 我方 `PlayerID`。
    pub player_id: i64,
    /// 对手 `PlayerID`。
    pub opponent_id: i64,
    /// 变化的实体。
    pub entity: &'a Entity,
    /// 标签。
    pub tag: GameTag,
    /// 新值。
    pub value: i64,
    /// 旧值。
    pub prev: i64,
    /// `currentBlock`。
    pub block: Option<BlockRef<'a>>,
    /// `isMulliganDone()`。只有 `ZONE` / `NUM_TURNS_IN_PLAY` 用到。
    pub mulligan_done: bool,
    /// `turnNumber()`。只有 `ZONE` 用到。
    pub turn: i64,
    /// `playerEntity` / `opponentEntity` 带 `CURRENT_PLAYER`。只有 `CURRENT_PLAYER`、`PREDAMAGE`、
    /// `DAMAGE` 用到。
    pub is_current: [bool; 2],
}

/// 一方计数器的状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SideCounters {
    /// 主数值（旧版 `counter`；属性类计数器是 `attackCounter`）。
    pub(super) n: [i64; COUNTER_COUNT],
    /// 属性类计数器的 `healthCounter`，下标见 [`stats_slot`]。
    pub(super) health: [i64; 4],
    /// `lastEntityToCount` 的实体 id（0 = 无），打出被撤销时用。
    last: [u32; COUNTER_COUNT],
    pub(super) anachronos_in_play: i64,
    /// 阿纳克洛斯把随从送走的那个区块（-1 = 无）。
    anachronos_block: i64,
    pub(super) anachronos_player_minions: Vec<EntityCardRef>,
    pub(super) anachronos_opponent_minions: Vec<EntityCardRef>,
    pub(super) companions: [CardIdx; 3],
    pub(super) known_companions: Vec<CardIdx>,
    pub(super) adapts: Vec<CardIdx>,
    pub(super) aviana_in_play: i64,
    pub(super) tyrande_in_play: i64,
    pub(super) wheel_in_play: bool,
    pub(super) cthun_used: u8,
    elemental_last_turn: i64,
    elemental_this_turn: bool,
    /// 旧版 `shownBefore` 在 `shouldShow` 里改状态；这里改成数到 3 时锁存，视图保持纯函数。
    pub(super) elemental_reached_three: bool,
    pub(super) is_hamuul: bool,
    pub(super) imbue_sub: i64,
    pub(super) minions_played: Vec<PlayedMinion>,
    /// 打出过的法术派系，按枚举值的位图。
    pub(super) spell_schools: u16,
    pre_damage: i64,
    /// `playedRafaams`：费用 → 卡，按费用升序。
    pub(super) rafaams: Vec<(i32, CardIdx)>,
    pub(super) opponent_had_ysondre: bool,
}

impl Default for SideCounters {
    fn default() -> Self {
        let mut n = [0; COUNTER_COUNT];
        // AnimalCompanionCounter.swift:42、VoidSoulCounter.swift:26
        n[CounterId::AnimalCompanion as usize] = 3;
        n[CounterId::VoidSoul as usize] = 1;
        Self {
            n,
            health: [0; 4],
            last: [0; COUNTER_COUNT],
            anachronos_in_play: 0,
            anachronos_block: -1,
            anachronos_player_minions: Vec::new(),
            anachronos_opponent_minions: Vec::new(),
            companions: ids::DEFAULT_COMPANIONS,
            known_companions: Vec::new(),
            adapts: Vec::new(),
            aviana_in_play: 0,
            tyrande_in_play: 0,
            wheel_in_play: false,
            cthun_used: 0,
            elemental_last_turn: 0,
            elemental_this_turn: false,
            elemental_reached_three: false,
            is_hamuul: false,
            imbue_sub: 0,
            minions_played: Vec::new(),
            spell_schools: 0,
            pre_damage: 0,
            rafaams: Vec::new(),
            opponent_had_ysondre: false,
        }
    }
}

/// 属性类计数器（旧版 `StatsCounter` 子类）在 `health` 里的下标；数值类为 `None`。
pub(super) const fn stats_slot(id: CounterId) -> Option<usize> {
    match id {
        CounterId::Cthun => Some(0),
        CounterId::DiveTheGolakkaDepthsBuff => Some(1),
        CounterId::Kiljaeden => Some(2),
        CounterId::SilverHandRecruitBuff => Some(3),
        _ => None,
    }
}

/// 双方全部计数器的状态（旧版 `CounterManager` 的 66 × 2 个实例）。纯值，随 `RulesState` 克隆。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counters {
    pub(super) sides: [SideCounters; 2],
}

pub(super) const fn side_index(side: Side) -> usize {
    match side {
        Side::Player => 0,
        Side::Opponent => 1,
    }
}

// ---- 订阅表 ----

type Mask = u128;

struct Dispatch {
    /// `(标签, 订阅它的计数器位图)`，按标签数值升序。
    by_tag: Vec<(u32, Mask)>,
    /// `(卡, 计数器)`：不看标签、只认卡的。
    by_card: Vec<(CardIdx, CounterId)>,
}

static DISPATCH: LazyLock<Dispatch> = LazyLock::new(|| {
    let mut by_tag: Vec<(u32, Mask)> = Vec::new();
    let mut by_card = Vec::new();
    for spec in &SPECS {
        match spec.subscription {
            Subscription::Tags(tags) => {
                for tag in tags {
                    let bit = 1 << spec.counter as u32;
                    let key = tag.to_u32();
                    match by_tag.binary_search_by_key(&key, |e| e.0) {
                        Ok(i) => by_tag[i].1 |= bit,
                        Err(i) => by_tag.insert(i, (key, bit)),
                    }
                }
            }
            Subscription::AnyTagOf(card) => by_card.push((card, spec.counter)),
        }
    }
    Dispatch { by_tag, by_card }
});

fn subscribers(tag: GameTag, entity: &Entity) -> Mask {
    let d = &*DISPATCH;
    let key = tag.to_u32();
    let mut mask = d
        .by_tag
        .binary_search_by_key(&key, |e| e.0)
        .map_or(0, |i| d.by_tag[i].1);
    if let Some(card) = entity.card.known() {
        for &(c, id) in &d.by_card {
            if c == card {
                mask |= 1 << id as u32;
            }
        }
    }
    mask
}

/// 有没有计数器关心这条变化；没有就不必构造 [`TagEvent`]。
pub fn wants(tag: GameTag, entity: &Entity) -> bool {
    subscribers(tag, entity) != 0
}

/// 订阅了这条变化的计数器（按枚举序）。
pub fn subscribed(tag: GameTag, entity: &Entity) -> impl Iterator<Item = CounterId> + use<> {
    let mask = subscribers(tag, entity);
    CounterId::ALL
        .into_iter()
        .filter(move |&c| mask & (1 << c as u32) != 0)
}

// ---- 事件上下文 ----

const fn z(zone: Zone) -> i64 {
    zone.to_u32() as i64
}

/// [`TagEvent`] 加上每条只算一次的判断。
struct Cx<'a> {
    ev: &'a TagEvent<'a>,
    /// `currentBlock?.type == "PLAY"`。
    play_block: bool,
    controller: i64,
    by_player: bool,
    by_opponent: bool,
}

impl<'a> Cx<'a> {
    fn new(ev: &'a TagEvent<'a>) -> Self {
        Self {
            ev,
            play_block: ev.block.is_some_and(|b| b.block_type == Some("PLAY")),
            controller: ev.entity.tag(GameTag::Controller),
            by_player: ev.entity.is_controlled_by(ev.player_id),
            by_opponent: ev.entity.is_controlled_by(ev.opponent_id),
        }
    }

    /// 写法一：我方计数器比我方 id、对手计数器比对手 id（`entity[.controller]`）。
    fn own(&self, side: Side) -> bool {
        self.controller
            == match side {
                Side::Player => self.ev.player_id,
                Side::Opponent => self.ev.opponent_id,
            }
    }

    /// 写法二：`entity.isControlled(by: game.player.id) == isPlayerCounter`。
    /// 不受我方控制的一律算对手，包括中立实体与 id 未知的时候。
    fn player_or_else(&self, side: Side) -> bool {
        self.by_player == (side == Side::Player)
    }

    /// 写法三：`(entity[.controller] == game.player.id) == isPlayerCounter`。
    /// 同写法二，但不看 `LETTUCE_CONTROLLER`。
    fn player_tag_or_else(&self, side: Side) -> bool {
        (self.controller == self.ev.player_id) == (side == Side::Player)
    }

    /// 写法四：`entity.isControlled(by: isPlayerCounter ? game.player.id : game.opponent.id)`。
    fn controlled(&self, side: Side) -> bool {
        match side {
            Side::Player => self.by_player,
            Side::Opponent => self.by_opponent,
        }
    }

    fn tag(&self) -> GameTag {
        self.ev.tag
    }

    fn zone(&self) -> bool {
        self.ev.tag == GameTag::Zone
    }

    fn to_play(&self) -> bool {
        self.zone() && self.ev.value == z(Zone::Play)
    }

    /// 进战场或奥秘区。
    fn to_play_or_secret(&self) -> bool {
        self.zone() && (self.ev.value == z(Zone::Play) || self.ev.value == z(Zone::Secret))
    }

    fn moved(&self, from: Zone, to: Zone) -> bool {
        self.zone() && self.ev.prev == z(from) && self.ev.value == z(to)
    }

    /// 从手牌打出：打出块里直接从手牌进战场。块里还有别的换区（烧牌、弃牌、被反制后移走、重连重发）。
    fn played_from_hand(&self) -> bool {
        self.play_block && self.moved(Zone::Hand, Zone::Play)
    }

    /// 当前区块是在用英雄技能（它也是 `PLAY` 块，但不是一张牌）。
    fn using_hero_power(&self) -> bool {
        self.ev.block.is_some_and(|b| {
            b.card
                .card()
                .is_some_and(|c| c.card_type() == CardType::HeroPower)
        })
    }

    fn card_is(&self, card: CardIdx) -> bool {
        self.ev.entity.card.is(card)
    }

    fn latest_is(&self, card: CardIdx) -> bool {
        self.ev.entity.latest_card().is(card)
    }

    /// `entity.latestCard` 的卡面属性。旧版只有 `latestCardId == cardId` 时才查卡库，否则是
    /// `Card(id:)`——只有 id、没有任何属性的空卡（`Entity.swift:215`、`Card.swift:394`）。
    fn latest_card(&self) -> Option<Card> {
        let e = self.ev.entity;
        if e.latest_card() == &e.card {
            e.card.card()
        } else {
            None
        }
    }

    /// `entity.latestCard.cost`：空卡为 0，占位牌带着猜到的费用。
    fn latest_cost(&self) -> i32 {
        let e = self.ev.entity;
        match (self.latest_card(), e.latest_card()) {
            (Some(c), _) => c.cost(),
            (None, EntityCardRef::Fake(f)) if e.latest_card() != &e.card => f.cost.unwrap_or(0),
            _ => 0,
        }
    }

    fn latest_has_race(&self, race: Race) -> bool {
        self.latest_card().is_some_and(|c| has_race(&c, race))
    }
}

impl SideCounters {
    fn at(&mut self, id: CounterId) -> &mut i64 {
        &mut self.n[id as usize]
    }

    /// 计一次，并记住是哪个实体（撤销时用）。
    fn count_entity(&mut self, id: CounterId, cx: &Cx<'_>) {
        self.last[id as usize] = cx.ev.entity.id;
        self.n[id as usize] += 1;
    }

    /// 旧版 `discountIfCantPlay`（`NumericCounter.swift:46-52`）：刚计的那张其实没打出来。
    /// 记住的实体不清，照抄。
    fn discount_if_cant_play(&mut self, id: CounterId, cx: &Cx<'_>) -> bool {
        let last = self.last[id as usize];
        if last == 0 || last != cx.ev.entity.id || cx.tag() != GameTag::CantPlay || cx.ev.value <= 0
        {
            return false;
        }
        self.n[id as usize] -= 1;
        true
    }

    /// 同 [`Self::discount_if_cant_play`]，撤销后忘掉那个实体：重连会把 `CANT_PLAY` 重发一遍，不能再减一次。
    fn undo_countered(&mut self, id: CounterId, cx: &Cx<'_>) -> bool {
        let undone = self.discount_if_cant_play(id, cx);
        if undone {
            self.last[id as usize] = 0;
        }
        undone
    }

    fn set_stats(&mut self, id: CounterId, value: i64) {
        self.n[id as usize] = value;
        if let Some(i) = stats_slot(id) {
            self.health[i] = value;
        }
    }

    /// 某个计数器处理一条标签变化。
    #[allow(clippy::too_many_lines)] // 一个计数器一个分支，拆开反而不好对照旧文件
    fn handle(&mut self, id: CounterId, side: Side, cx: &Cx<'_>) {
        use CounterId as C;
        let ev = cx.ev;
        let e = ev.entity;
        let tag = ev.tag;
        match id {
            // AbyssalCurseCounter.swift:53-68：诅咒在谁手里，就算另一方的进度
            C::AbyssalCurse => {
                if cx.card_is(ids::ABYSSAL_CURSE)
                    && tag == GameTag::TagScriptDataNum1
                    && cx.own(side.other())
                {
                    *self.at(id) = ev.value;
                }
            }
            // AmountHealedThisGameCounter.swift:47-63
            C::AmountHealedThisGame => {
                self.set_nonzero(id, side, cx, GameTag::AmountHealedThisGame)
            }
            C::AnachronosTurn => self.anachronos(side, cx),
            C::AnimalCompanion => self.animal_companion(side, cx),
            // AshalonRidgeGuardianCounter.swift:34-48
            C::AshalonRidgeGuardian => {
                if cx.card_is(ids::PERFECT_EVOLUTION)
                    && cx.own(side)
                    && matches!(tag, GameTag::TagScriptDataNum1 | GameTag::TagScriptDataNum2)
                    && let Some(card) = by_dbf(ev.value)
                {
                    self.adapts.push(card);
                }
            }
            // AsteroidExtraDamageCounter.swift:44-50
            C::AsteroidExtraDamage => {
                if cx.player_or_else(side) && tag == GameTag::Gametag3559 {
                    *self.at(id) = ev.value;
                }
            }
            // AstralAutomatonCounter.swift:44-60
            C::AstralAutomaton => {
                if cx.to_play() && cx.card_is(ids::DEFENSE_MATRIX_ONLINE) && cx.own(side) {
                    *self.at(id) += 1;
                }
            }
            // AvianaElunesChosenTurnCounter.swift:38-64
            C::AvianaElunesChosenTurn => {
                if !cx.card_is(ids::MOON_CYCLE) || !cx.own(side) {
                    return;
                }
                if cx.to_play() {
                    self.aviana_in_play += 1;
                }
                if self.aviana_in_play < 2 && tag == GameTag::TagScriptDataNum1 {
                    *self.at(id) = 3 - ev.value;
                }
            }
            // BeastsSummonedThisGameCounter.swift:49-73
            C::BeastsSummonedThisGame => {
                if cx.to_play()
                    && cx.player_or_else(side)
                    && e.is_minion()
                    && cx.latest_has_race(Race::Beast)
                {
                    *self.at(id) += 1;
                }
            }
            // BloodRunesPlayedCounter.swift:49-74
            C::BloodRunesPlayed => {
                if cx.to_play_or_secret() && cx.play_block && cx.player_or_else(side) {
                    let runes = cx.latest_card().map_or(0, |c| c.cost_blood());
                    if runes > 0 {
                        *self.at(id) += i64::from(runes);
                    }
                }
            }
            // CapturedArchmageCounter.swift:37-53
            C::CapturedArchmage => {
                if cx.moved(Zone::Play, Zone::Graveyard)
                    && ev.mulligan_done
                    && cx.latest_is(id.spec().display_card)
                    && cx.player_tag_or_else(side)
                {
                    *self.at(id) += 1;
                }
            }
            // CardsDrawnThisGameCounter.swift:53-67
            C::CardsDrawnThisGame => {
                if cx.moved(Zone::Deck, Zone::Hand) && ev.mulligan_done && cx.player_or_else(side) {
                    *self.at(id) += 1;
                }
            }
            // CardsDrawnThisTurnCounter.swift:55-70
            C::CardsDrawnThisTurn => {
                if !ev.mulligan_done || !cx.player_or_else(side) {
                    return;
                }
                if tag == GameTag::NumTurnsInPlay {
                    *self.at(id) = 0;
                } else if cx.moved(Zone::Deck, Zone::Hand) {
                    *self.at(id) += 1;
                }
            }
            // CardsPlayedFor2ManaCounter.swift:41-57。花费记在玩家实体上，所以记住的也是玩家实体。
            // 卡面说的是「使用过的牌」，英雄技能不算；旧版也想排除，但查的是空卡（`Card(id:)` 不查卡库），排不掉。
            C::CardsPlayedFor2Mana => {
                if cx.player_or_else(side)
                    && !self.discount_if_cant_play(id, cx)
                    && tag == GameTag::NumResourcesSpentThisGame
                    && cx.play_block
                    && ev.value - ev.prev == 2
                    && !cx.using_hero_power()
                {
                    self.count_entity(id, cx);
                }
            }
            // CardsPlayedThisTurnCounter.swift:63-92
            C::CardsPlayedThisTurn => {
                if !cx.player_or_else(side) || self.discount_if_cant_play(id, cx) {
                    return;
                }
                if tag == GameTag::NumTurnsInPlay {
                    *self.at(id) = 0;
                } else if cx.to_play_or_secret() && ev.prev == z(Zone::Hand) && cx.play_block {
                    self.count_entity(id, cx);
                }
            }
            // CardsThatDidntStartInDeckPlayedCounter.swift:39-69
            C::CardsThatDidntStartInDeckPlayed => {
                if cx.player_or_else(side)
                    && e.info.created
                    && !self.discount_if_cant_play(id, cx)
                    && cx.to_play_or_secret()
                    && ev.prev == z(Zone::Hand)
                    && cx.play_block
                {
                    self.count_entity(id, cx);
                }
            }
            // ChaoticTendrilCounter.swift:45-54、PogoHopperCounter.swift:46-55。只数打出的，被反制的撤销；
            // 旧版不看去了哪个区，打出块里任何换区都算，被反制的能算两次。
            C::ChaoticTendril | C::PogoHopper => {
                if cx.controlled(side)
                    && cx.latest_is(id.spec().display_card)
                    && !self.undo_countered(id, cx)
                    && cx.played_from_hand()
                {
                    self.count_entity(id, cx);
                }
            }
            // ColossusCounter.swift:64-79。不看区块。
            C::Colossus => {
                if cx.own(side)
                    && !self.discount_if_cant_play(id, cx)
                    && cx.to_play_or_secret()
                    && e.is_spell()
                    && e.has(GameTag::Protoss)
                {
                    self.count_entity(id, cx);
                }
            }
            // CthunAbilitiesTriggeredCounter.swift:61-86
            C::CthunAbilitiesTriggered => {
                let bit = match tag {
                    GameTag::CthunAbility1Used => 1,
                    GameTag::CthunAbility2Used => 2,
                    GameTag::CthunAbility3Used => 4,
                    GameTag::CthunAbility4Used => 8,
                    _ => return,
                };
                if ev.value > 0 && cx.player_or_else(side) && self.cthun_used & bit == 0 {
                    self.cthun_used |= bit;
                    *self.at(id) += 1;
                }
            }
            // CthunCounter.swift:45-58
            C::Cthun => {
                if ev.value == 0 || !cx.own(side) {
                    return;
                }
                match tag {
                    GameTag::CthunAttackBuff => *self.at(id) = ev.value,
                    GameTag::CthunHealthBuff => self.health[0] = ev.value,
                    _ => {}
                }
            }
            // DeathrattleMinionsSummonedThisGameCounter.swift:49-69
            C::DeathrattleMinionsSummonedThisGame => {
                if cx.to_play()
                    && cx.player_or_else(side)
                    && e.is_minion()
                    && (e.has(GameTag::Deathrattle)
                        || cx
                            .latest_card()
                            .is_some_and(|c| c.has_mechanic(GameTag::Deathrattle)))
                {
                    *self.at(id) += 1;
                }
            }
            // DeathwingDiscount.swift:47-67
            C::DeathwingDiscount => {
                if cx.card_is(ids::ULTRAXION_HERALDED)
                    && tag == GameTag::TagScriptDataNum1
                    && ev.value != 0
                    && cx.own(side)
                {
                    *self.at(id) -= ev.value;
                }
            }
            // 只看抉择，见 `Counters::on_choice`。
            C::DiscoversThisGame => {}
            // DiveTheGolakkaDepthsBuffCounter.swift:36-46
            C::DiveTheGolakkaDepthsBuff => {
                if tag == GameTag::TagScriptDataNum1
                    && cx.latest_is(id.spec().display_card)
                    && cx.player_or_else(side)
                {
                    self.set_stats(id, e.tag(GameTag::TagScriptDataNum1));
                }
            }
            C::ElementalTurnSequence => self.elemental_sequence(side, cx),
            // ElwynnBoarCounter.swift:41-70
            C::ElwynnBoar => {
                if cx.moved(Zone::Play, Zone::Graveyard)
                    && ev.mulligan_done
                    && cx.latest_is(id.spec().display_card)
                    && cx.own(side)
                {
                    *self.at(id) += 1;
                }
            }
            // ExcavateTierCounter.swift:118-128。0 也照写。
            C::ExcavateTier => {
                if tag == GameTag::CurrentExcavateTier && cx.own(side) {
                    *self.at(id) = ev.value;
                }
            }
            // ExpensiveSpellsPlayedCounter.swift:42-70
            C::ExpensiveSpellsPlayed => {
                if cx.to_play_or_secret()
                    && cx.play_block
                    && cx.player_or_else(side)
                    && e.is_spell()
                    && cx.latest_cost() >= 5
                {
                    *self.at(id) += 1;
                }
            }
            // ExtraAnimalCompanionCounter.swift:36-51
            C::ExtraAnimalCompanion => {
                self.set_nonzero_or_else(id, side, cx, GameTag::Gametag4629);
            }
            // FatigueCounter.swift:60-69
            C::Fatigue => self.set_nonzero(id, side, cx, GameTag::Fatigue),
            // FriendlyAttacksThisGameCounter.swift:38-51
            C::FriendlyAttacksThisGame => {
                if tag == GameTag::Attacking && ev.value != 0 && cx.player_or_else(side) {
                    *self.at(id) += 1;
                }
            }
            // FriendlyMinionsDiedThisGameCounter.swift:63-77
            C::FriendlyMinionsDiedThisGame => {
                if cx.moved(Zone::Play, Zone::Graveyard)
                    && ev.mulligan_done
                    && e.is_minion()
                    && cx.own(side)
                {
                    *self.at(id) += 1;
                }
            }
            // GalakrondCounter.swift:48-57
            C::Galakrond => self.set_nonzero(id, side, cx, GameTag::InvokeCounter),
            // HeraldCounter.swift:77-93
            C::Herald => self.set_nonzero(id, side, cx, GameTag::HeraldColossalAmount),
            // HeroPowersThisGameCounter.swift:42-53
            C::HeroPowersThisGame => {
                if tag == GameTag::NumTimesHeroPowerUsedThisGame && ev.value > 0 && cx.own(side) {
                    *self.at(id) = ev.value;
                }
            }
            // HolySpellsPlayedCounter.swift:44-69。卡面是「你施放的」，各数各的；旧版控制者条件写反了一半：
            // 我方计数器不看控制者，对手计数器反而只数我方打出的。
            C::HolySpellsPlayed => {
                if cx.own(side)
                    && !self.discount_if_cant_play(id, cx)
                    && cx.to_play_or_secret()
                    && cx.play_block
                    && e.is_spell()
                    && e.tag(GameTag::SpellSchool) == i64::from(SpellSchool::Holy.to_u32())
                {
                    self.count_entity(id, cx);
                }
            }
            // ImbueCounter.swift:59-82
            C::Imbue => {
                if !cx.own(side) {
                    return;
                }
                if cx.latest_is(ids::HAMUUL) && tag == GameTag::HasActivatePower && ev.value == 1 {
                    self.is_hamuul = true;
                } else if tag == GameTag::ImbueSubCounter && self.is_hamuul {
                    self.imbue_sub = ev.value;
                } else if tag == GameTag::Gametag3527 && ev.value != 0 {
                    *self.at(id) = ev.value;
                }
            }
            // InfestTheSculleryCounter.swift:46-53
            C::InfestTheScullery => {
                if tag == GameTag::Attacking
                    && ev.value != 0
                    && e.is_hero()
                    && cx.player_or_else(side)
                {
                    *self.at(id) += 1;
                }
            }
            // JadeDisplayCounter.swift:43-56
            C::JadeDisplay => {
                if cx.to_play() && cx.card_is(ids::JADE_SALES) && cx.own(side) {
                    *self.at(id) += 1;
                }
            }
            // JadeGolemCounter.swift:62-71
            C::JadeGolem => {
                if tag == GameTag::JadeGolem
                    && e.tag(GameTag::Cardtype) == i64::from(CardType::Player.to_u32())
                    && ev.value > 0
                    && cx.own(side)
                {
                    *self.at(id) = ev.value;
                }
            }
            // KiljaedenCounter.swift:36-43。不看标签：传送门附魔上任何变化都重读一遍。
            C::Kiljaeden => {
                if let Subscription::AnyTagOf(portal) = id.spec().subscription
                    && cx.card_is(portal)
                    && cx.player_or_else(side)
                {
                    self.set_stats(id, e.tag(GameTag::TagScriptDataNum2));
                }
            }
            // LeylineCostReductionCounter.swift:38-51
            C::LeylineCostReduction => {
                if cx.to_play() && cx.card_is(ids::UNBLOCK_LEYLINE) && cx.player_or_else(side) {
                    *self.at(id) += 1;
                }
            }
            // LeylineEffectIncreaseCounter.swift:39-55
            C::LeylineEffectIncrease => {
                self.set_nonzero_or_else(id, side, cx, GameTag::Gametag4288);
            }
            // LeylineExtraTriggerCounter.swift:39-55
            C::LeylineExtraTrigger => {
                self.set_nonzero_or_else(id, side, cx, GameTag::Gametag4283);
            }
            // LibramCostReductionCounter.swift:63-75
            C::LibramCostReduction => {
                if cx.to_play()
                    && cx.own(side)
                    && let Some(&(_, amount)) = ids::LIBRAM_ENCHANTMENTS
                        .iter()
                        .find(|(c, _)| cx.card_is(*c))
                {
                    *self.at(id) += amount;
                }
            }
            // ManaSpentOnMinionsThisGameCounter.swift:48-74
            C::ManaSpentOnMinionsThisGame => {
                let spent = ev.value - ev.prev;
                if tag == GameTag::NumResourcesSpentThisGame
                    && cx.player_or_else(side)
                    && cx.play_block
                    && ev.block.is_some_and(|b| {
                        b.card
                            .card()
                            .is_some_and(|c| c.card_type() == CardType::Minion)
                    })
                    && spent > 0
                {
                    *self.at(id) += spent;
                }
            }
            C::MinionTypesPlayedThisGame => self.minion_types(side, cx),
            // MinionsDiedThisGameCounter.swift:47-56。双方都算。
            C::MinionsDiedThisGame => {
                if cx.moved(Zone::Play, Zone::Graveyard) && ev.mulligan_done && e.is_minion() {
                    *self.at(id) += 1;
                }
            }
            // MinionsDiedThisTurnCounter.swift:47-78。双方都算，清零也不看控制者。
            C::MinionsDiedThisTurn => {
                if !ev.mulligan_done {
                    return;
                }
                if tag == GameTag::NumTurnsInPlay {
                    *self.at(id) = 0;
                } else if cx.moved(Zone::Play, Zone::Graveyard) && e.is_minion() {
                    *self.at(id) += 1;
                }
            }
            // OverloadThisGameCounter.swift:40-58
            C::OverloadThisGame => self.set_nonzero(id, side, cx, GameTag::OverloadThisGame),
            // PaladinCardsPlayedCounter.swift:43-80。英雄技能不算，旧版同样因为查的是空卡而排不掉。
            C::PaladinCardsPlayed => {
                if cx.own(side)
                    && !self.discount_if_cant_play(id, cx)
                    && cx.to_play_or_secret()
                    && cx.play_block
                    && !cx.using_hero_power()
                    && e.tag(GameTag::Class) == i64::from(CardClass::Paladin.to_u32())
                {
                    self.count_entity(id, cx);
                }
            }
            // PlayedDragonsCounter.swift:48-80
            C::PlayedDragons => {
                if cx.moved(Zone::Hand, Zone::Play)
                    && cx.play_block
                    && cx.player_or_else(side)
                    && e.is_minion()
                    && cx.latest_has_race(Race::Dragon)
                {
                    *self.at(id) += 1;
                }
            }
            // PlayedSpellSchoolsCounter.swift:72-95
            C::PlayedSpellSchools => {
                if !cx.own(side) {
                    return;
                }
                let school = u32::try_from(e.tag(GameTag::SpellSchool))
                    .ok()
                    .filter(|&v| {
                        v > 0 && !matches!(SpellSchool::from_u32(v), SpellSchool::Other(_))
                    });
                if self.discount_if_cant_play(id, cx) {
                    if let Some(v) = school {
                        self.spell_schools &= !(1 << v);
                    }
                    return;
                }
                if cx.to_play_or_secret()
                    && cx.play_block
                    && e.is_spell()
                    && let Some(v) = school
                {
                    self.spell_schools |= 1 << v;
                    self.last[id as usize] = e.id;
                    *self.at(id) = i64::from(self.spell_schools.count_ones());
                }
            }
            // PlayedSpellsCounter.swift:68-81
            C::PlayedSpells => {
                if cx.to_play_or_secret()
                    && cx.play_block
                    && e.is_spell()
                    && !e.latest_card().is_any(&ids::REACH_EQUILIBRIUM_TOKENS)
                    && cx.own(side)
                {
                    *self.at(id) += 1;
                }
            }
            // ProtossMinionCostReductionCounter.swift:62-77
            C::ProtossMinionCostReduction => {
                if cx.to_play() && cx.card_is(ids::PSIONIC_POWER) && cx.own(side) {
                    let artanis = hs_carddb::db().card(ids::ARTANIS).dbf_id().0;
                    let by_artanis = e.tag(GameTag::CreatorDbid) == i64::from(artanis);
                    *self.at(id) += if by_artanis { 2 } else { 1 };
                }
            }
            C::SelfDamage => self.self_damage(side, cx),
            // SilverHandRecruitBuffCounter.swift:47-67
            C::SilverHandRecruitBuff => {
                if !cx.to_play() || !cx.player_or_else(side) {
                    return;
                }
                let (attack, health) = match e.card.known() {
                    Some(ids::EMBOLDENED) => (1, 1),
                    Some(ids::RECRUITS_MIGHT) => (1, 0),
                    Some(ids::RECRUITS_RESILIENCE) => (0, 1),
                    _ => return,
                };
                *self.at(id) += attack;
                self.health[3] += health;
            }
            // SpellsPlayedInCharactersCounter.swift:44-70
            C::SpellsPlayedInCharacters => {
                if cx.own(side)
                    && !self.discount_if_cant_play(id, cx)
                    && cx.to_play_or_secret()
                    && cx.play_block
                    && e.is_spell()
                    && e.has(GameTag::CardTarget)
                    && ev.entities.get_i64(e.tag(GameTag::CardTarget)).is_some()
                {
                    self.count_entity(id, cx);
                }
            }
            // SummonedDragonsCounter.swift:49-63
            C::SummonedDragons => {
                if cx.to_play() && cx.own(side) && e.is_minion() && cx.latest_has_race(Race::Dragon)
                {
                    *self.at(id) += 1;
                }
            }
            // TheCeaselessExpanseCounter.swift:45-91。双方都算。打出的那次记住实体，被反制就撤销；抽到、被摧毁的
            // 不记。旧版先挡掉了非 ZONE 标签，撤销那句永远走不到。
            C::TheCeaselessExpanse => {
                if self.undo_countered(id, cx) || !cx.zone() || !ev.mulligan_done {
                    return;
                }
                if cx.played_from_hand() || cx.moved(Zone::Hand, Zone::Secret) {
                    self.count_entity(id, cx);
                } else if expanse_drawn_or_destroyed(cx) {
                    *self.at(id) += 1;
                }
            }
            C::TimethiefRafaam => self.timethief_rafaam(side, cx),
            // TyrandeSpellsPlayedCounter.swift:38-61
            C::TyrandeSpellsPlayed => {
                if !cx.card_is(ids::PULL_OF_THE_MOON) || !cx.own(side) {
                    return;
                }
                if cx.to_play() {
                    self.tyrande_in_play += 1;
                    *self.at(id) = 0;
                } else if cx.zone() && ev.value == z(Zone::Graveyard) {
                    self.tyrande_in_play -= 1;
                } else if tag == GameTag::TagScriptDataNum1 {
                    *self.at(id) = ev.value;
                }
            }
            // VoidSoulCounter.swift:46-59
            C::VoidSoul => {
                if cx.latest_is(id.spec().display_card)
                    && cx.player_or_else(side)
                    && !self.discount_if_cant_play(id, cx)
                    && cx.to_play()
                    && cx.play_block
                {
                    self.count_entity(id, cx);
                }
            }
            // WheelOfDeathTurnsCounter.swift:38-57
            C::WheelOfDeathTurns => {
                if cx.to_play() && cx.card_is(id.spec().display_card) && cx.own(side) {
                    self.wheel_in_play = true;
                }
                if cx.latest_is(ids::WHEEL_OF_DEATH_COUNTER)
                    && tag == GameTag::TagScriptDataNum1
                    && cx.own(side)
                {
                    *self.at(id) = ev.value;
                }
            }
            // YsondreCounter.swift:42-63
            C::Ysondre => {
                if !ev.mulligan_done || !cx.latest_is(id.spec().display_card) || !cx.zone() {
                    return;
                }
                if cx.to_play() {
                    if side == Side::Opponent && cx.own(side) {
                        self.opponent_had_ysondre = true;
                    }
                } else if cx.moved(Zone::Play, Zone::Graveyard) && cx.own(side) {
                    *self.at(id) += 1;
                }
            }
        }
    }

    /// `tag` 的非 0 值直接写进计数，控制者按写法一。
    fn set_nonzero(&mut self, id: CounterId, side: Side, cx: &Cx<'_>, tag: GameTag) {
        if cx.tag() == tag && cx.ev.value != 0 && cx.own(side) {
            self.n[id as usize] = cx.ev.value;
        }
    }

    /// 同 [`Self::set_nonzero`]，控制者按写法三。
    fn set_nonzero_or_else(&mut self, id: CounterId, side: Side, cx: &Cx<'_>, tag: GameTag) {
        if cx.tag() == tag && cx.ev.value != 0 && cx.player_tag_or_else(side) {
            self.n[id as usize] = cx.ev.value;
        }
    }

    /// AnachronosTurnCounter.swift:77-131
    fn anachronos(&mut self, side: Side, cx: &Cx<'_>) {
        let ev = cx.ev;
        let block = ev.block.map(|b| i64::from(b.id));
        let enchantment = cx.card_is(ids::ANACHRONOS_ENCHANTMENT);
        if cx.zone() && enchantment && cx.own(side) {
            if ev.value == z(Zone::Play) {
                self.anachronos_in_play += 1;
                *self.at(CounterId::AnachronosTurn) = 0;
                if self.anachronos_block == -1 {
                    self.anachronos_block = block.unwrap_or(-1);
                }
            } else if ev.value == z(Zone::Graveyard) {
                self.anachronos_in_play -= 1;
                self.anachronos_block = -1;
                self.anachronos_player_minions.clear();
                self.anachronos_opponent_minions.clear();
            }
        }
        if self.anachronos_in_play >= 2 {
            return;
        }
        // `handleMinions`：同一区块里从战场移到除外区的随从，双方的都记。
        // 块外 `currentBlock?.id` 是 nil，不等于 -1。
        if block == Some(self.anachronos_block)
            && cx.moved(Zone::Play, Zone::Setaside)
            && ev.entity.is_minion()
            && !ev.entity.latest_card().is_none()
        {
            let card = ev.entity.latest_card().clone();
            if cx.controller == ev.player_id {
                self.anachronos_player_minions.push(card);
            } else if cx.controller == ev.opponent_id {
                self.anachronos_opponent_minions.push(card);
            }
        }
        if enchantment && cx.tag() == GameTag::TagScriptDataNum2 && cx.own(side) {
            *self.at(CounterId::AnachronosTurn) = ev.value;
        }
    }

    /// AnimalCompanionCounter.swift:59-144
    fn animal_companion(&mut self, side: Side, cx: &Cx<'_>) {
        const ID: CounterId = CounterId::AnimalCompanion;
        if !cx.player_tag_or_else(side) {
            return;
        }
        let ev = cx.ev;
        let opponent = side == Side::Opponent;
        let delta = match ev.entity.latest_card().known() {
            Some(ids::TAME_PET | ids::MIGRATING_ELEKK) => Some(1),
            Some(ids::ROAM_FREE) => Some(2),
            _ => None,
        };
        if let Some(delta) = delta {
            if opponent && cx.to_play() {
                self.known_companions.clear();
                *self.at(ID) = (self.n[ID as usize] + delta).min(10);
            }
            let slot = match cx.tag() {
                GameTag::HiddenScriptData4 => 0,
                GameTag::HiddenScriptData5 => 1,
                GameTag::HiddenScriptData6 => 2,
                _ => return,
            };
            let Some(card) = by_dbf(ev.value) else {
                return;
            };
            if opponent {
                self.known_companions.clear();
            }
            self.companions[slot] = card;
            *self.at(ID) = i64::from(hs_carddb::db().card(card).cost());
        }
        if !opponent || !cx.to_play() {
            return;
        }
        // `handleOpponentSummon`：伙伴类法术里召出的、费用对得上的野兽
        let summoned = ev.block.is_some_and(|b| b.card.is_any(ID.spec().related))
            && cx.latest_has_race(Race::Beast)
            && i64::from(cx.latest_cost()) == self.n[ID as usize];
        if summoned
            && let Some(card) = ev.entity.card.known()
            && !self.known_companions.contains(&card)
        {
            self.known_companions.push(card);
        }
    }

    /// ElementalTurnSequenceCounter.swift:58-89
    fn elemental_sequence(&mut self, side: Side, cx: &Cx<'_>) {
        const I: usize = CounterId::ElementalTurnSequence as usize;
        let ev = cx.ev;
        if cx.zone() {
            if cx.play_block
                && cx.controlled(side)
                && !self.elemental_this_turn
                && cx.latest_has_race(Race::Elemental)
                && (ev.turn == self.elemental_last_turn + 1 || self.n[I] == 0)
            {
                self.elemental_last_turn = ev.turn;
                self.elemental_this_turn = true;
                self.n[I] += 1;
                self.elemental_reached_three |= self.n[I] > 2;
            }
            return;
        }
        if cx.tag() != GameTag::CurrentPlayer {
            return;
        }
        if ev.is_current[side_index(side)] {
            self.elemental_this_turn = false;
        } else if ev.is_current[side_index(side.other())] && !self.elemental_this_turn {
            self.n[I] = 0;
        }
    }

    /// MinionTypesPlayedThisGameCounter.swift:106-130
    fn minion_types(&mut self, side: Side, cx: &Cx<'_>) {
        const ID: CounterId = CounterId::MinionTypesPlayedThisGame;
        let ev = cx.ev;
        let entity = ev.entity.id;
        if !cx.controlled(side) || !ev.entity.is_minion() {
            return;
        }
        if cx.tag() == GameTag::CantPlay && ev.value > 0 && self.last[ID as usize] == entity {
            if let Some(i) = self.minions_played.iter().rposition(|m| m.0 == entity) {
                self.minions_played.remove(i);
                *self.at(ID) = minion_types::count(&self.minions_played);
            }
            return;
        }
        if !cx.moved(Zone::Hand, Zone::Play) || !cx.play_block {
            return;
        }
        let Some(card) = cx.latest_card() else {
            return;
        };
        if TypeList::of(&card).is_empty() {
            return;
        }
        self.minions_played.push((entity, card.idx()));
        self.last[ID as usize] = entity;
        *self.at(ID) = minion_types::count(&self.minions_played);
    }

    /// TimethiefRafaamCounter.swift:52-70：打出过的不同拉法姆，被反制的撤销。旧版不看去了哪个区，
    /// 打出块里烧掉、弃掉的也算。
    fn timethief_rafaam(&mut self, side: Side, cx: &Cx<'_>) {
        const ID: CounterId = CounterId::TimethiefRafaam;
        let Some(card) = cx.ev.entity.latest_card().known() else {
            return;
        };
        if !ids::RAFAAMS.contains(&card) || !cx.controlled(side) {
            return;
        }
        if self.undo_countered(ID, cx) {
            self.rafaams.retain(|r| r.1 != card);
            return;
        }
        if !cx.played_from_hand() {
            return;
        }
        if self.rafaams.iter().any(|r| r.1 == card) {
            // 打过的再打一次不计，它被反制也就不该撤销先前那次
            self.last[ID as usize] = 0;
            return;
        }
        let cost = cx.latest_cost();
        match self.rafaams.binary_search_by_key(&cost, |r| r.0) {
            Ok(i) => self.rafaams[i].1 = card,
            Err(i) => self.rafaams.insert(i, (cost, card)),
        }
        self.count_entity(ID, cx);
    }

    /// SelfDamageCounter.swift:54-79：自己回合里己方英雄受到的伤害。
    fn self_damage(&mut self, side: Side, cx: &Cx<'_>) {
        let ev = cx.ev;
        if !ev.entity.is_hero()
            || ev.is_current[side_index(side.other())]
            || !ev.is_current[side_index(side)]
            || cx.own(side.other())
        {
            return;
        }
        match cx.tag() {
            GameTag::Predamage if ev.value != 0 && ev.prev == 0 => self.pre_damage = ev.value,
            GameTag::Damage if self.pre_damage + ev.prev == ev.value => {
                self.n[CounterId::SelfDamage as usize] += self.pre_damage;
                self.pre_damage = 0;
            }
            _ => {}
        }
    }

    fn heap_bytes(&self) -> usize {
        (self.anachronos_player_minions.capacity() + self.anachronos_opponent_minions.capacity())
            * size_of::<EntityCardRef>()
            + self
                .anachronos_player_minions
                .iter()
                .chain(&self.anachronos_opponent_minions)
                .map(EntityCardRef::heap_bytes)
                .sum::<usize>()
            + (self.known_companions.capacity() + self.adapts.capacity()) * size_of::<CardIdx>()
            + self.minions_played.capacity() * size_of::<PlayedMinion>()
            + self.rafaams.capacity() * size_of::<(i32, CardIdx)>()
    }
}

/// TheCeaselessExpanseCounter.swift:64-90 里打出以外的：抽到、被摧毁（含烧牌与圣骑士光环到期）。
fn expanse_drawn_or_destroyed(cx: &Cx<'_>) -> bool {
    let e = cx.ev.entity;
    if cx.moved(Zone::Play, Zone::Graveyard) {
        return e.is_minion() || e.is_weapon() || e.is_location();
    }
    if cx.moved(Zone::Deck, Zone::Graveyard) {
        return e.info.guessed_card_state != GuessedCardState::None;
    }
    if cx.moved(Zone::Secret, Zone::Graveyard) {
        return cx.ev.block.is_some_and(|b| b.block_type == Some("TRIGGER")) && !e.is_secret();
    }
    cx.moved(Zone::Deck, Zone::Hand)
}

/// `Cards.by(dbfId:collectible: false)`。
fn by_dbf(value: i64) -> Option<CardIdx> {
    hs_carddb::db().by_dbf_id(DbfId(u32::try_from(value).ok()?))
}

impl Counters {
    /// 一条标签变化：只送给订阅了它的计数器。调用方已经确认是构筑对局。
    pub fn on_tag(&mut self, ev: &TagEvent<'_>) {
        let mut mask = subscribers(ev.tag, ev.entity);
        if mask == 0 {
            return;
        }
        let cx = Cx::new(ev);
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            self.handle(CounterId::ALL[i], &cx);
        }
    }

    /// 不看订阅表，把一条变化直接送给某个计数器（测试核对订阅表没漏时用）。
    pub fn on_tag_unfiltered(&mut self, id: CounterId, ev: &TagEvent<'_>) {
        self.handle(id, &Cx::new(ev));
    }

    fn handle(&mut self, id: CounterId, cx: &Cx<'_>) {
        let [player, opponent] = &mut self.sides;
        player.handle(id, Side::Player, cx);
        opponent.handle(id, Side::Opponent, cx);
    }

    /// `handleChoicePicked`：`General` 抉择选定了，`source` 是抉择的来源实体。
    /// 只有发现计数器关心（DiscoversThisGameCounter.swift:46-56）。
    pub fn on_choice(&mut self, player_id: i64, opponent_id: i64, source: &Entity) {
        if !source.has(GameTag::Discover) {
            return;
        }
        let controller = source.tag(GameTag::Controller);
        for (side, id) in self.sides.iter_mut().zip([player_id, opponent_id]) {
            if controller == id {
                side.n[CounterId::DiscoversThisGame as usize] += 1;
            }
        }
    }

    pub(super) fn side(&self, side: Side) -> &SideCounters {
        &self.sides[side_index(side)]
    }

    // ---- 给后续任务的只读接口（T3-05 / T3-06）----

    /// 某个计数器的当前数值（旧版 `NumericCounter.counter`；属性类计数器是攻击力那一半）。
    pub fn value(&self, id: CounterId, side: Side) -> i64 {
        self.side(side).n[id as usize]
    }

    /// 动物伙伴当前会召出的三张（旧版 `AnimalCompanionCounter.companions`）。
    pub fn companions(&self, side: Side) -> [CardIdx; 3] {
        self.side(side).companions
    }

    /// 打出过的法术派系，按枚举值升序（旧版 `getPlayedSpellSchools()`）。
    pub fn played_spell_schools(&self, side: Side) -> Vec<SpellSchool> {
        let mask = self.side(side).spell_schools;
        (1..16)
            .filter(|v| mask & (1 << v) != 0)
            .map(SpellSchool::from_u32)
            .collect()
    }

    /// 还没锁死的随从类型，按旧版 `minionTypes` 次序（旧版 `getUnplayedTypes()`）。
    pub fn unplayed_minion_types(&self, side: Side) -> Vec<Race> {
        minion_types::unplayed(&self.side(side).minions_played)
    }

    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        self.sides.iter().map(SideCounters::heap_bytes).sum()
    }
}
