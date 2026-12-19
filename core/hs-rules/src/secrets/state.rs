//! 奥秘状态与事件处理（旧版 `SecretsManager.swift`、`Secret.swift`）。方法名后注旧版函数名与行号。
//!
//! 多数处理函数在没有活跃奥秘时直接返回（旧版 `guard handleAction`）；失去护甲、我方随从死亡、
//! 回合开始 / 结束、受伤、揭示为随从、奥秘触发这几个没有这道闸门，没有奥秘也照样记状态。

use hs_carddb::{CardIdx, cards};
use hs_model::{Entity, EntityArena, GameTag, TagClass, Zone};

use super::table::{FAST_COMBAT, MINION_PLAYED, SecretId, SecretSet};

/// 场上随从位、手牌的上限。
const BOARD_LIMIT: i64 = 7;
const HAND_LIMIT: usize = 10;

/// `CardIds.DeathrattleSummonCardIds`（`CardIds.swift:121-149`）：亡语会召唤几个随从。
pub static DEATHRATTLE_SUMMONS: &[(CardIdx, i64)] = &[
    (cards::LOE_050, 1),      // MountedRaptor
    (cards::OG_216, 2),       // InfestedWolf
    (cards::KAR_005, 1),      // KindlyGrandmother
    (cards::CFM_316, 2),      // RatPack
    (cards::EX1_534, 2),      // SavannahHighmane
    (cards::AT_036, 1),       // Anubarak
    (cards::CFM_691, 1),      // JadeSwarmer
    (cards::AT_019, 1),       // Dreadsteed
    (cards::FP1_022, 1),      // Voidcaller
    (cards::CORE_FP1_022, 1), // VoidcallerInvalid
    (cards::CFM_902, 1),      // AyaBlackpaw
    (cards::EX1_110, 1),      // CairneBloodhoof
    (cards::CORE_EX1_110, 1), // CairneBloodhoofInvalid
    (cards::VAN_EX1_110, 1),  // CairneBloodhoofVanilla
    (cards::UNG_083, 1),      // DevilsaurEgg
    (cards::UNG_076, 2),      // Eggnapper
    (cards::EX1_556, 1),      // HarvestGolem
    (cards::FP1_002, 2),      // HauntedCreeper
    (cards::OG_249, 1),       // InfestedTauren
    (cards::FP1_007, 1),      // NerubianEgg
    (cards::GVG_096, 1),      // PilotedShredder
    (cards::GVG_105, 1),      // PilotedSkyGolem
    (cards::UNG_010, 3),      // SatedThreshadon
    (cards::FP1_012, 1),      // SludgeBelcher
    (cards::GVG_114, 1),      // SneedsOldShredder
    (cards::OG_272, 1),       // TwilightSummoner
    (cards::LOE_089, 3),      // WobblingRunts
];

/// 处理事件时要看的场面。
#[derive(Debug, Clone, Copy)]
pub struct SecretCtx<'a> {
    /// 实体表。
    pub entities: &'a EntityArena,
    /// 我方 `PlayerID`。
    pub player_id: i64,
    /// 对手 `PlayerID`。
    pub opponent_id: i64,
    /// `turnNumber()`。
    pub turn: i64,
    /// 宣告中的攻击 `(攻击者, 防御者)`，旧版 `proposedAttacker` / `proposedDefender`。
    pub proposed_attack: Option<(u32, u32)>,
}

impl<'a> SecretCtx<'a> {
    /// `playerEntity`
    fn player_entity(&self) -> Option<&'a Entity> {
        let id = self.player_id;
        self.entities
            .iter()
            .find(|e| e.tag(GameTag::PlayerId) == id)
    }

    /// `opponentEntity`
    fn opponent_entity(&self) -> Option<&'a Entity> {
        let id = self.player_id;
        self.entities
            .iter()
            .find(|e| e.has(GameTag::PlayerId) && e.tag(GameTag::PlayerId) != id)
    }

    /// 一方在某个区里的实体。旧版这几个计数不排除还有排队标签的实体。
    fn in_zone(&self, zone: Zone, controller: i64) -> impl Iterator<Item = &'a Entity> + use<'a> {
        self.entities
            .iter()
            .filter(move |e| e.is_in_zone(zone) && e.is_controlled_by(controller))
    }

    /// `opponentMinionCount`：不算不可触碰的（我方那个计数没有这一条，照抄）。
    fn opponent_minions(&self) -> i64 {
        self.in_zone(Zone::Play, self.opponent_id)
            .filter(|e| e.is_minion() && !e.has(GameTag::Untouchable))
            .count() as i64
    }

    /// `playerMinionCount`
    fn player_minions(&self) -> usize {
        self.in_zone(Zone::Play, self.player_id)
            .filter(|e| e.is_minion())
            .count()
    }

    /// `opponentBoardCount`（`takesBoardSlot`：随从、地标、战棋法术）。
    fn opponent_board(&self) -> i64 {
        self.in_zone(Zone::Play, self.opponent_id)
            .filter(|e| {
                e.is_minion()
                    || e.is_location()
                    || e.tag(GameTag::Cardtype)
                        == i64::from(hs_model::CardType::BattlegroundSpell.to_u32())
            })
            .count() as i64
    }

    /// `freeSpaceOnBoard`
    fn free_board(&self) -> bool {
        self.opponent_board() < BOARD_LIMIT
    }

    /// `freeSpaceInHand`
    fn free_hand(&self) -> bool {
        self.in_zone(Zone::Hand, self.opponent_id).count() < HAND_LIMIT
    }

    fn is_opponent_hero(&self, e: &Entity) -> bool {
        e.is_hero() && e.is_controlled_by(self.opponent_id)
    }
}

/// `entity.health`
fn health(e: &Entity) -> i64 {
    e.tag(GameTag::Health) - e.tag(GameTag::Damage)
}

/// 等最外层区块结束才做的检查（旧版 `OfflineReplay.enqueueDeferredCheck` 的三处闭包）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretCheck {
    /// 复仇：对手随从死亡后，场上还剩随从才排除。
    Avenge {
        /// 死亡那一刻场上还有没有随从。
        had_minions: bool,
    },
    /// 清算：造成伤害的随从还活着才排除。只在累计伤害达到 3 点时排队，不到 3 点的旧版排了也不做事。
    Reckoning {
        /// 造成伤害的随从。
        dealer: u32,
    },
    /// 变形过的奥秘实体离场，晚一步移除。
    RemoveTransformed(u32),
}

/// 一个活跃的奥秘。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveSecret {
    /// 奥秘实体。
    pub entity: u32,
    /// 按挂上时的职业给的全部候选；四职业以外为空。
    all: SecretSet,
    /// 已排除的。
    excluded: SecretSet,
}

impl ActiveSecret {
    /// 还没排除的候选。
    pub fn candidates(&self) -> SecretSet {
        self.all.without(self.excluded)
    }

    /// `Secret.exclude`：锁住的奥秘不排除。
    fn exclude(&mut self, set: SecretSet, entities: &EntityArena) {
        let locked = entities
            .get(self.entity)
            .is_some_and(|e| e.has(GameTag::SecretLocked));
        if !locked {
            self.excluded = self.excluded.union(self.all.intersect(set));
        }
    }

    /// `Secret.include`：锁不锁都恢复。
    fn include(&mut self, s: SecretId) {
        self.excluded = self.excluded.without(SecretSet::of(&[s]));
    }
}

/// 我方一个随从对某个目标在本区块里累计造成的伤害。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DamageDealt {
    dealer: u32,
    target: u32,
    total: i64,
}

/// 奥秘推导的全部状态（旧版 `SecretsManager`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Secrets {
    /// 活跃的奥秘，按挂上的次序。
    active: Vec<ActiveSecret>,
    /// `savedSecrets`：打出随从时刚排除的那些；随从若是死于奥秘，说明别的奥秘没机会触发，要恢复。
    saved: Vec<SecretId>,
    /// `_triggeredSecrets`：刚触发过的奥秘实体。
    triggered: Vec<u32>,
    /// `entititesInHandOnMinionsPlayed`，升序。
    hand_on_minions_played: Vec<u32>,
    /// `opponentTookDamageDuringTurns`，去重。
    damage_turns: Vec<i64>,
    /// `entityDamageDealtHistory`
    damage_dealt: Vec<DamageDealt>,
    /// `_avengeDeathRattleCount`
    avenge_deathrattles: i64,
    /// `_awaitingAvenge`
    awaiting_avenge: bool,
    /// `_lastPlayedMinionId`
    last_played_minion: u32,
    /// `_lastStartOfTurnCheck`
    turn_checked: i64,
    /// `_lastStartOfTurnMinionCheck`
    turn_minion_checked: i64,
    /// `_lastStartOfTurnDamageCheck`
    turn_damage_checked: i64,
}

impl Secrets {
    /// 活跃的奥秘，按挂上的次序。
    pub fn active(&self) -> &[ActiveSecret] {
        &self.active
    }

    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        self.active.capacity() * size_of::<ActiveSecret>()
            + self.saved.capacity() * size_of::<SecretId>()
            + (self.triggered.capacity() + self.hand_on_minions_played.capacity()) * 4
            + self.damage_turns.capacity() * 8
            + self.damage_dealt.capacity() * size_of::<DamageDealt>()
    }

    /// `reset()`（:74）。照抄旧版清得不全的地方：存下的排除、上一个打出的随从、本区块的伤害累计都留着。
    pub fn reset(&mut self) {
        *self = Self {
            saved: std::mem::take(&mut self.saved),
            last_played_minion: self.last_played_minion,
            damage_dealt: std::mem::take(&mut self.damage_dealt),
            ..Self::default()
        };
    }

    /// `exclude(cardIds:)`（:58-72）
    fn exclude(&mut self, ctx: &SecretCtx<'_>, set: SecretSet) {
        for s in &mut self.active {
            s.exclude(set, ctx.entities);
        }
    }

    fn exclude_one(&mut self, ctx: &SecretCtx<'_>, s: SecretId) {
        self.exclude(ctx, SecretSet::of(&[s]));
    }

    fn is_excluded(&self, s: SecretId) -> bool {
        self.active.iter().any(|a| a.excluded.contains(s))
    }

    /// `saveSecret`（:50）：已经被排除过的不存。要在这次排除之前调。
    fn save(&mut self, s: SecretId) {
        if !self.is_excluded(s) {
            self.saved.push(s);
        }
    }

    /// 手动切换一种奥秘的排除（:129 `toggle`）。界面归阶段 4，这里只有逻辑。
    ///
    /// 照抄旧版：它拿单个 id 去比整组 id，所以只对只有一个版本的奥秘有效。
    pub fn toggle(&mut self, ctx: &SecretCtx<'_>, card: CardIdx) {
        let Some(s) = SecretId::from_card(card).filter(|s| s.ids().len() == 1) else {
            return;
        };
        if self.is_excluded(s) {
            for a in &mut self.active {
                a.include(s);
            }
        } else {
            self.exclude_one(ctx, s);
        }
    }

    // ---- 奥秘的来去 ----

    /// 对手挂上奥秘（:87 `newSecret`）。
    pub fn new_secret(&mut self, ctx: &SecretCtx<'_>, e: &Entity) {
        let class = e.tag(GameTag::Class);
        if !e.is_secret() || class <= 0 {
            return;
        }
        // 同名奥秘不能同时挂两个：先从已有的里排除，再加新的。
        if let Some(s) = e.card.known().and_then(SecretId::from_card) {
            self.exclude_one(ctx, s);
        }
        let class = match u32::try_from(class).map(TagClass::from_u32) {
            Ok(TagClass::Other(_)) | Err(_) => return,
            Ok(c) => c,
        };
        self.active.push(ActiveSecret {
            entity: e.id,
            all: SecretSet::of_class(class),
            excluded: SecretSet::EMPTY,
        });
        // `onNewSecret`（:899）
        if class == TagClass::Hunter {
            self.hand_on_minions_played.clear();
        }
    }

    /// 奥秘离场或触发（:111 `removeSecret`）。找不到就什么都不做。
    pub fn remove_secret(&mut self, ctx: &SecretCtx<'_>, e: &Entity) {
        if !self.active.iter().any(|a| a.entity == e.id) {
            return;
        }
        self.fast_combat(ctx, e);
        if let Some(i) = self.active.iter().position(|a| a.entity == e.id) {
            self.active.remove(i);
        }
        if let Some(s) = e.card.known().and_then(SecretId::from_card) {
            self.exclude_one(ctx, s);
            if let Some(i) = self.saved.iter().position(|&x| x == s) {
                self.saved.remove(i);
            }
        }
    }

    /// `secretTriggered`（:806）
    pub fn secret_triggered(&mut self, id: u32) {
        self.triggered.push(id);
    }

    /// `_triggeredSecrets` 里有没有这些奥秘之一。
    fn triggered_any(&self, ctx: &SecretCtx<'_>, set: &[SecretId]) -> bool {
        self.triggered.iter().any(|&id| {
            ctx.entities
                .get(id)
                .and_then(|e| e.card.known())
                .is_some_and(|c| set.iter().any(|s| s.is(c)))
        })
    }

    // ---- 攻击 ----

    /// 攻击开始（:458 `handleAttack`）。
    pub fn attack(&mut self, ctx: &SecretCtx<'_>, attacker: &Entity, defender: &Entity) {
        self.attacked(ctx, attacker, defender, false);
    }

    /// `fast_only`：攻击途中有奥秘触发，只补不要求攻击者还能打的那几种。
    fn attacked(
        &mut self,
        ctx: &SecretCtx<'_>,
        attacker: &Entity,
        defender: &Entity,
        fast_only: bool,
    ) {
        use SecretId as S;
        if self.active.is_empty()
            || attacker.tag(GameTag::Controller) == defender.tag(GameTag::Controller)
        {
            return;
        }
        let free_board = ctx.free_board();
        let mut out = SecretSet::EMPTY;
        if free_board {
            out.add(S::NobleSacrifice);
        }
        if !attacker.is_hero() {
            out.add_all(&[S::JudgementofJustice, S::MysticMisdirection]);
        }
        if defender.is_hero() {
            if !fast_only && health(attacker) >= 1 {
                if free_board {
                    out.add(S::BearTrap);
                }
                let another_target = ctx.entities.iter().any(|e| {
                    e.is_in_zone(Zone::Play)
                        && (e.is_hero() || e.is_minion())
                        && !e.has(GameTag::Immune)
                        && e.id != attacker.id
                        && e.id != defender.id
                });
                if another_target {
                    out.add(S::Misdirection);
                }
                if attacker.is_minion() {
                    if ctx.player_minions() > 1 {
                        out.add(S::SuddenBetrayal);
                    }
                    out.add_all(&[S::FlameWard, S::FreezingTrap, S::Vaporize]);
                    if free_board {
                        out.add(S::ShadowClone);
                    }
                }
            }
            if free_board {
                out.add(S::WanderingMonster);
                if attacker.is_minion() {
                    out.add(S::VengefulVisage);
                }
            }
            out.add_all(&[S::IceBarrier, S::ExplosiveTrap]);
        } else {
            out.add_all(&[S::Bamboozle, S::BaitAndSwitch]);
            if !defender.has(GameTag::DivineShield) {
                out.add(S::AutodefenseMatrix);
            }
            if free_board {
                out.add_all(&[
                    S::SplittingImage,
                    S::PackTactics,
                    S::SnakeTrap,
                    S::VenomstrikeTrap,
                ]);
                // 狂乱等效果会让随从在对手回合互殴。
                if ctx
                    .player_entity()
                    .is_some_and(|p| p.has(GameTag::CurrentPlayer))
                {
                    out.add(S::OasisAlly);
                }
            }
            if attacker.is_minion() {
                out.add(S::FreezingTrap);
            }
        }
        self.exclude(ctx, out);
    }

    /// 攻击途中触发的奥秘打断了后续（:536 `handleFastCombat`）。
    fn fast_combat(&mut self, ctx: &SecretCtx<'_>, secret: &Entity) {
        let Some((attacker, defender)) = ctx.proposed_attack else {
            return;
        };
        if !secret
            .card
            .known()
            .and_then(SecretId::from_card)
            .is_some_and(|s| FAST_COMBAT.contains(&s))
        {
            return;
        }
        if let (Some(a), Some(d)) = (ctx.entities.get(attacker), ctx.entities.get(defender)) {
            self.attacked(ctx, a, d, true);
        }
    }

    // ---- 打牌 ----

    /// 我方打出随从（:554 `handleMinionPlayed`）。
    pub fn minion_played(&mut self, ctx: &SecretCtx<'_>, e: &Entity) {
        use SecretId as S;
        if self.active.is_empty() {
            return;
        }
        self.last_played_minion = e.id;
        self.triggered.clear();

        let mut out = SecretSet::EMPTY;
        let mut save = |me: &mut Self, set: &[SecretId]| {
            for &s in set {
                me.save(s);
            }
            out.add_all(set);
        };
        if !e.has(GameTag::Dormant) {
            save(
                self,
                &[
                    S::BargainBin,
                    S::Snipe,
                    S::ExplosiveRunes,
                    S::Objection,
                    S::PotionOfPolymorph,
                    S::Repentance,
                ],
            );
        }
        if ctx.free_board() {
            save(self, &[S::MirrorEntity, S::Ambush, S::Zombeeees]);
        }
        // 下面三种不存：随从死于别的奥秘时也不恢复（照抄）。
        if ctx.free_hand() {
            out.add(S::FrozenClone);
        }
        out.add(S::Kidnap);
        // 军备宝箱只在对手手里有随从时触发；手牌未必认得，先记下，以后认出来再排除。
        for c in ctx.in_zone(Zone::Hand, ctx.opponent_id) {
            if let Err(i) = self.hand_on_minions_played.binary_search(&c.id) {
                self.hand_on_minions_played.insert(i, c.id);
            }
        }
        if self
            .hand_on_minions_played
            .iter()
            .any(|&id| ctx.entities.get(id).is_some_and(Entity::is_minion))
        {
            out.add(S::HiddenCache);
        }
        self.exclude(ctx, out);
    }

    /// 我方打出一张牌（:810 `handleCardPlayed`）。`parent` 是当前区块的牌。
    ///
    /// 旧版实机在这里先等 0.75 秒，期间若法术反制 / 冰霜陷阱触发就只排除它并返回；离线不等，触发记录又
    /// 刚刚清空，那两支走不到，所以没有照写（实机的差别留给阶段 4）。
    pub fn card_played(&mut self, ctx: &SecretCtx<'_>, e: &Entity, parent: Option<CardIdx>) {
        use SecretId as S;
        if self.active.is_empty() {
            return;
        }
        self.saved.clear();

        let mut out = SecretSet::EMPTY;
        let (free_board, free_hand) = (ctx.free_board(), ctx.free_hand());
        if ctx
            .player_entity()
            .is_some_and(|p| p.tag(GameTag::NumCardsPlayedThisTurn) >= 3)
        {
            out.add(S::MotionDenied);
            if free_board {
                out.add_all(&[S::RatTrap, S::GallopingSavior]);
            }
            if free_hand {
                out.add(S::HiddenWisdom);
            }
        }
        if e.tag(GameTag::NumTurnsInHand) == 1 && free_hand {
            out.add(S::AzeriteVein);
        }
        if e.is_spell() {
            if parent == Some(cards::YOP_016) {
                // 欢乐作弊（`SparkjoyCheat`）：照抄旧版，前面攒下的排除一起丢掉。
                return;
            }
            self.triggered.clear();
            out.add_all(&[S::Counterspell, S::IceTrap, S::BargainBin, S::OhMyYogg]);
            if ctx.opponent_minions() > 0 {
                out.add(S::NeverSurrender);
            }
            if free_hand {
                out.add_all(&[S::DirtyTricks, S::ManaBind]);
            }
            if free_board {
                if e.has(GameTag::CardTarget)
                    && ctx
                        .entities
                        .get_i64(e.tag(GameTag::CardTarget))
                        .is_some_and(Entity::is_minion)
                {
                    out.add(S::Spellbender);
                }
                out.add_all(&[S::CatTrick, S::NetherwindPortal, S::StickySituation]);
            }
            if ctx.player_minions() > 0 {
                out.add(S::PressurePlate);
            }
        } else if e.is_minion() && ctx.player_minions() > 3 {
            out.add(S::SacredTrial);
        }
        if e.is_weapon() {
            out.add(S::BargainBin);
        }
        self.exclude(ctx, out);
    }

    /// 我方抽牌（:905 `handleCardDrawn`）。
    pub fn card_drawn(&mut self, ctx: &SecretCtx<'_>) {
        if !self.active.is_empty()
            && ctx
                .player_entity()
                .is_some_and(|p| p.tag(GameTag::NumCardsDrawnThisTurn) >= 1)
        {
            self.exclude_one(ctx, SecretId::Shenanigans);
        }
    }

    /// 我方用英雄技能（:916 `handleHeroPower`）。
    pub fn hero_power(&mut self, ctx: &SecretCtx<'_>) {
        self.exclude_one(ctx, SecretId::DartTrap);
    }

    // ---- 死亡 ----

    /// 我方回合里对手随从死亡（:607 `handleOpponentMinionDeath`）。返回要延迟做的复仇检查。
    #[must_use]
    pub fn opponent_minion_death(
        &mut self,
        ctx: &SecretCtx<'_>,
        e: &Entity,
    ) -> Option<SecretCheck> {
        use SecretId as S;
        if self.active.is_empty() {
            return None;
        }
        let mut out = SecretSet::EMPTY;
        if ctx.free_hand() {
            out.add_all(&[S::Duplicate, S::GetawayKodo, S::CheatDeath]);
        }
        let opponent = ctx.opponent_entity();
        if opponent.is_some_and(|o| o.tag(GameTag::NumFriendlyMinionsThatDiedThisTurn) >= 1) {
            out.add(S::HandOfSalvation);
        }
        let mut summoned = deathrattle_summons(ctx, e);
        if let Some(extra) = opponent
            .map(|o| o.tag(GameTag::ExtraDeathrattles))
            .filter(|&n| n > 0)
        {
            summoned *= extra + 1;
        }
        let check = self.avenge(ctx, summoned);
        // 亡语把场面填满了，救赎就不会触发。
        if ctx.opponent_board() < BOARD_LIMIT - summoned {
            out.add(S::Redemption);
        }
        // 旧版还会排除 `UntimelyDeath`（只在上回合打出的随从死亡时），但它不在候选表里，没有效果。
        out.add_all(&[S::Effigy, S::EmergencyManeuvers]);
        self.exclude(ctx, out);
        check
    }

    /// `handleAvengeAsync`（:682）：排上以后、做完以前的死亡不再累加（照抄）。
    fn avenge(&mut self, ctx: &SecretCtx<'_>, deathrattles: i64) -> Option<SecretCheck> {
        if self.awaiting_avenge {
            return None;
        }
        self.awaiting_avenge = true;
        self.avenge_deathrattles += deathrattles;
        Some(SecretCheck::Avenge {
            had_minions: ctx.opponent_minions() != 0,
        })
    }

    /// 我方回合里我方随从死亡（:666 `handlePlayerMinionDeath`）：刚打出的随从死于「打出随从」类奥秘，
    /// 说明其余同类没机会触发，恢复。
    pub fn player_minion_death(&mut self, ctx: &SecretCtx<'_>, e: &Entity) {
        if e.id != self.last_played_minion
            || self.saved.is_empty()
            || !self.triggered_any(ctx, MINION_PLAYED)
        {
            return;
        }
        for a in &mut self.active {
            for &s in &self.saved {
                a.include(s);
            }
        }
    }

    // ---- 伤害 ----

    fn record_damage_turn(&mut self, turn: i64) {
        if !self.damage_turns.contains(&turn) {
            self.damage_turns.push(turn);
        }
    }

    /// 我方回合里失去护甲（:738 `handleEntityLostArmor`）。
    pub fn lost_armor(&mut self, ctx: &SecretCtx<'_>, e: &Entity, amount: i64) {
        if amount > 0 && ctx.is_opponent_hero(e) && !e.has(GameTag::Immune) {
            self.record_damage_turn(ctx.turn);
        }
    }

    /// 我方回合里有角色受伤（:941 `entityDamage`）。返回要延迟做的清算检查。
    #[must_use]
    pub fn damaged(
        &mut self,
        ctx: &SecretCtx<'_>,
        dealer: &Entity,
        target: &Entity,
        damage: i64,
    ) -> Option<SecretCheck> {
        if ctx.is_opponent_hero(target) && !target.has(GameTag::Immune) {
            self.exclude(
                ctx,
                SecretSet::of(&[SecretId::EyeForAnEye, SecretId::Evasion]),
            );
            self.record_damage_turn(ctx.turn);
        }
        if !dealer.is_minion() || !dealer.is_controlled_by(ctx.player_id) {
            return None;
        }
        let slot = self
            .damage_dealt
            .iter()
            .position(|d| d.dealer == dealer.id && d.target == target.id);
        let total = if let Some(i) = slot {
            self.damage_dealt[i].total += damage;
            self.damage_dealt[i].total
        } else {
            self.damage_dealt.push(DamageDealt {
                dealer: dealer.id,
                target: target.id,
                total: damage,
            });
            damage
        };
        (total >= 3).then_some(SecretCheck::Reckoning { dealer: dealer.id })
    }

    /// 新区块开始（:927 `onNewBlock`）：伤害累计只在一个区块里算。
    pub fn new_block(&mut self) {
        self.damage_dealt.clear();
    }

    // ---- 回合 ----

    /// 非英雄实体的 `NUM_TURNS_IN_PLAY` 变了（:750 `handleTurnsInPlayChange`），用来认出对手回合开始。
    pub fn turns_in_play_change(&mut self, ctx: &SecretCtx<'_>, e: &Entity) {
        use SecretId as S;
        if self.active.is_empty()
            || !ctx
                .opponent_entity()
                .is_some_and(|o| o.has(GameTag::CurrentPlayer))
        {
            return;
        }
        let turn = ctx.turn;
        let mut out = SecretSet::EMPTY;
        if turn > self.turn_checked {
            self.turn_checked = turn;
            out.add(S::Perjury);
            if ctx.opponent_minions() >= 1 && ctx.free_board() {
                out.add(S::SummoningWard);
            }
            if ctx.player_minions() >= 1 {
                out.add(S::FlamesOfInfinity);
            }
        }
        if turn > self.turn_minion_checked && e.is_minion() && e.is_controlled_by(ctx.opponent_id) {
            self.turn_minion_checked = turn;
            out.add(S::CompetitiveSpirit);
            if ctx.opponent_minions() >= 2 && ctx.free_board() {
                out.add(S::OpenTheCages);
            }
        }
        if turn > self.turn_damage_checked {
            self.turn_damage_checked = turn;
            // 回合号双方共用：我方先手时，对手这一回合之前的我方回合是同一个号。
            let first = ctx
                .player_entity()
                .is_some_and(|p| p.has(GameTag::FirstPlayer));
            let player_turn = if first { turn } else { turn - 1 };
            if !self.damage_turns.contains(&player_turn) {
                out.add(S::RiggedFaireGame);
            }
        }
        self.exclude(ctx, out);
    }

    /// 我方回合开始（:784 `handlePlayerTurnStart`）。
    pub fn player_turn_start(&mut self) {
        self.saved.clear();
    }

    /// 对手回合开始（:788 `handleOpponentTurnStart`）。
    pub fn opponent_turn_start(&mut self, ctx: &SecretCtx<'_>, cards_played: usize) {
        if cards_played > 0 {
            self.exclude_one(ctx, SecretId::Plagiarize);
        }
    }

    /// 我方回合结束（:794 `handlePlayerTurnEnded`）。
    pub fn player_turn_ended(&mut self, ctx: &SecretCtx<'_>, mana: i64) {
        if mana == 0 {
            self.exclude_one(ctx, SecretId::HiddenMeaning);
        }
    }

    /// 我方用掉法力（:800 `handlePlayerManaRemaining`）。
    pub fn player_mana_remaining(&mut self, ctx: &SecretCtx<'_>, mana: i64) {
        if mana == 0 && !self.active.is_empty() && ctx.free_hand() {
            self.exclude_one(ctx, SecretId::DoubleCross);
        }
    }

    /// 实体被揭示为随从（:921 `onEntityRevealedAsMinion`）：上次打出随从时它就在对手手里。
    pub fn revealed_as_minion(&mut self, ctx: &SecretCtx<'_>, e: &Entity) {
        if self.hand_on_minions_played.binary_search(&e.id).is_ok() && e.is_minion() {
            self.exclude_one(ctx, SecretId::HiddenCache);
        }
    }

    // ---- 延迟检查 ----

    /// 最外层区块结束后补做一项检查。
    pub fn run_check(&mut self, ctx: &SecretCtx<'_>, check: SecretCheck) {
        match check {
            SecretCheck::Avenge { had_minions } => {
                if had_minions && ctx.opponent_minions() - self.avenge_deathrattles > 0 {
                    self.exclude_one(ctx, SecretId::Avenge);
                }
                self.avenge_deathrattles = 0;
                self.awaiting_avenge = false;
            }
            SecretCheck::Reckoning { dealer } => {
                // 死掉的随从体力会变回原卡的值，所以还要看区域。
                let alive = ctx.entities.get(dealer).is_some_and(|d| {
                    health(d) > 0 && d.tag(GameTag::Zone) != i64::from(Zone::Graveyard.to_u32())
                });
                if alive {
                    self.exclude_one(ctx, SecretId::Reckoning);
                }
            }
            SecretCheck::RemoveTransformed(id) => {
                if let Some(e) = ctx.entities.get(id) {
                    self.remove_secret(ctx, e);
                }
            }
        }
    }
}

/// 这个随从死后亡语会补几个随从上场（:619-639，不含额外亡语的倍数）。
fn deathrattle_summons(ctx: &SecretCtx<'_>, e: &Entity) -> i64 {
    /// 斯塔拉格 / 费尔根
    const THADDIUS: [CardIdx; 2] = [cards::FP1_014, cards::FP1_015];
    if e.tag(GameTag::Deathrattle) != 1 {
        return 0;
    }
    let card = e.card.known();
    let mut n = DEATHRATTLE_SUMMONS
        .iter()
        .find(|(c, _)| Some(*c) == card)
        .map_or(0, |(_, n)| *n);
    if let Some(i) = THADDIUS.iter().position(|&c| Some(c) == card) {
        // `game.opponent.graveyard` 不含还有排队标签的实体。
        let other = ctx
            .in_zone(Zone::Graveyard, ctx.opponent_id)
            .any(|g| !g.info.has_outstanding_tag_changes && g.card.is(THADDIUS[1 - i]));
        n = i64::from(other);
    }
    // 丛林之魂、先祖之魂
    for enchantment in [cards::EX1_158e, cards::CS2_038e] {
        let attached = ctx
            .entities
            .iter()
            .any(|x| x.card.is(enchantment) && x.tag(GameTag::Attached) == i64::from(e.id));
        n += i64::from(attached);
    }
    n
}
