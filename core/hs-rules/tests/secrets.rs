//! T3-04 奥秘推导的逻辑测试（S5、S6）。
//!
//! 语料几乎验不到奥秘（78 局里 5 局、盲测 3 局，猎人一局没有），所以 74 种奥秘的正反两面与流程分支都在这里补。
//! 期望值全部由旧版 Swift 推出：数字是 `HSTracker/Hearthstone/Secrets/SecretsManager.swift` 的行号。
//! 这些局面没有真实对局佐证。

use std::collections::{BTreeMap, BTreeSet};

use hs_carddb::{CardIdx, cards};
use hs_model::{CardType, Entity, EntityArena, EntityCardRef, GameTag, StoredCard, TagClass, Zone};
use hs_rules::secrets::{
    ListInput, SecretCheck, SecretCtx, SecretId as S, SecretPools, SecretSet, Secrets, secret_list,
};

const ME: i64 = 1;
const OPP: i64 = 2;
const MY_HERO: u32 = 4;
const OPP_HERO: u32 = 5;
/// 四个职业各挂一个奥秘的实体 id。
const HUNTER: u32 = 101;
const MAGE: u32 = 102;
const PALADIN: u32 = 103;
const ROGUE: u32 = 104;
/// 白板随从（冰风雪人）。
const YETI: CardIdx = cards::CS2_182;

#[derive(Debug, Clone)]
struct Board {
    entities: EntityArena,
    secrets: Secrets,
    turn: i64,
    next_id: u32,
    proposed: Option<(u32, u32)>,
}

impl Board {
    /// 双方英雄、我方回合、没有奥秘。我方先手。
    fn empty() -> Self {
        let mut b = Self {
            entities: EntityArena::default(),
            secrets: Secrets::default(),
            turn: 5,
            next_id: 10,
            proposed: None,
        };
        for (id, player) in [(2, ME), (3, OPP)] {
            let mut e = Entity::new(id);
            e.set_tag(GameTag::PlayerId, player);
            e.set_tag(GameTag::Controller, player);
            b.entities.insert(e);
        }
        b.set(2, GameTag::CurrentPlayer, 1);
        b.set(2, GameTag::FirstPlayer, 1);
        for (id, owner) in [(MY_HERO, ME), (OPP_HERO, OPP)] {
            b.put_as(id, owner, Zone::Play, CardType::Hero);
            b.set(id, GameTag::Health, 30);
        }
        b
    }

    /// 对手四个职业各挂一个没亮明的奥秘：任何一种奥秘的排除都看得到。
    fn new() -> Self {
        let mut b = Self::empty();
        for (id, class) in [
            (HUNTER, TagClass::Hunter),
            (MAGE, TagClass::Mage),
            (PALADIN, TagClass::Paladin),
            (ROGUE, TagClass::Rogue),
        ] {
            b.hang(id, class);
        }
        b
    }

    fn put_as(&mut self, id: u32, owner: i64, zone: Zone, kind: CardType) {
        let mut e = Entity::new(id);
        e.set_tag(GameTag::Controller, owner);
        e.set_tag(GameTag::Zone, i64::from(zone.to_u32()));
        if kind != CardType::Invalid {
            e.set_tag(GameTag::Cardtype, i64::from(kind.to_u32()));
        }
        self.entities.insert(e);
    }

    fn put(&mut self, owner: i64, zone: Zone, kind: CardType) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.put_as(id, owner, zone, kind);
        id
    }

    /// 场上 5 血的随从。
    fn minion(&mut self, owner: i64) -> u32 {
        let id = self.put(owner, Zone::Play, CardType::Minion);
        self.set(id, GameTag::Health, 5);
        self.know(id, YETI);
        id
    }

    fn minions(&mut self, owner: i64, n: usize) {
        for _ in 0..n {
            self.minion(owner);
        }
    }

    fn know(&mut self, id: u32, card: CardIdx) {
        self.entities.get_mut(id).unwrap().card = EntityCardRef::Known(card);
    }

    fn set(&mut self, id: u32, tag: GameTag, v: i64) {
        self.entities.get_mut(id).unwrap().set_tag(tag, v);
    }

    fn to(&mut self, id: u32, zone: Zone) {
        self.set(id, GameTag::Zone, i64::from(zone.to_u32()));
    }

    fn fill_board(&mut self) {
        self.minions(OPP, 7);
    }

    fn fill_hand(&mut self) {
        for _ in 0..10 {
            self.put(OPP, Zone::Hand, CardType::Invalid);
        }
    }

    /// 跑一个事件。
    fn run<R>(&mut self, f: impl FnOnce(&mut Secrets, &SecretCtx<'_>) -> R) -> R {
        let ctx = SecretCtx {
            entities: &self.entities,
            player_id: ME,
            opponent_id: OPP,
            turn: self.turn,
            proposed_attack: self.proposed,
        };
        f(&mut self.secrets, &ctx)
    }

    fn entity(&mut self, id: u32, f: impl FnOnce(&mut Secrets, &SecretCtx<'_>, &Entity)) {
        self.run(|s, ctx| f(s, ctx, ctx.entities.get(id).unwrap()));
    }

    /// 对手挂上一个奥秘。
    fn hang(&mut self, id: u32, class: TagClass) {
        self.put_as(id, OPP, Zone::Secret, CardType::Spell);
        self.set(id, GameTag::Secret, 1);
        self.set(id, GameTag::Class, i64::from(class.to_u32()));
        self.entity(id, Secrets::new_secret);
    }

    fn trigger(&mut self, id: u32, card: CardIdx) {
        self.know(id, card);
        self.run(|s, _| s.secret_triggered(id));
        self.entity(id, Secrets::remove_secret);
    }

    fn attack(&mut self, a: u32, d: u32) {
        self.run(|s, ctx| {
            s.attack(
                ctx,
                ctx.entities.get(a).unwrap(),
                ctx.entities.get(d).unwrap(),
            );
        });
    }

    /// 我方一个随从打脸 / 打随从。
    fn hit_face(&mut self) {
        let m = self.minion(ME);
        self.attack(m, OPP_HERO);
    }

    fn hit_minion(&mut self) {
        let (m, d) = (self.minion(ME), self.minion(OPP));
        self.attack(m, d);
    }

    /// 我方打出随从，落到场上。
    fn play_minion(&mut self) -> u32 {
        let m = self.minion(ME);
        self.entity(m, Secrets::minion_played);
        m
    }

    fn play(&mut self, kind: CardType) {
        let c = self.put(ME, Zone::Play, kind);
        self.entity(c, |s, ctx, e| s.card_played(ctx, e, None));
    }

    fn play_spell_at(&mut self, target: u32) {
        let c = self.put(ME, Zone::Play, CardType::Spell);
        self.set(c, GameTag::CardTarget, i64::from(target));
        self.entity(c, |s, ctx, e| s.card_played(ctx, e, None));
    }

    /// 我方本回合已打出的第 `n` 张牌。
    fn play_nth(&mut self, n: i64) {
        self.set(2, GameTag::NumCardsPlayedThisTurn, n);
        self.play(CardType::Spell);
    }

    /// 在手里待了 `turns` 个回合的随从。
    fn play_held(&mut self, turns: i64) {
        let c = self.put(ME, Zone::Play, CardType::Minion);
        self.set(c, GameTag::NumTurnsInHand, turns);
        self.entity(c, |s, ctx, e| s.card_played(ctx, e, None));
    }

    /// 对手的随从死亡；延迟检查留给调用方。
    #[must_use]
    fn opponent_minion_dies(&mut self, id: u32) -> Option<SecretCheck> {
        self.to(id, Zone::Graveyard);
        self.run(|s, ctx| s.opponent_minion_death(ctx, ctx.entities.get(id).unwrap()))
    }

    fn check(&mut self, c: Option<SecretCheck>) {
        if let Some(c) = c {
            self.run(|s, ctx| s.run_check(ctx, c));
        }
    }

    /// 对手随从死亡，区块随即结束。
    fn kill_opponent_minion(&mut self, id: u32) {
        let c = self.opponent_minion_dies(id);
        self.check(c);
    }

    #[must_use]
    fn damage(&mut self, dealer: u32, target: u32, n: i64) -> Option<SecretCheck> {
        self.run(|s, ctx| {
            s.damaged(
                ctx,
                ctx.entities.get(dealer).unwrap(),
                ctx.entities.get(target).unwrap(),
                n,
            )
        })
    }

    /// 轮到对手，场上一个对手的随从 `NUM_TURNS_IN_PLAY` 变了。
    fn opponent_turn(&mut self, e: u32) {
        self.set(2, GameTag::CurrentPlayer, 0);
        self.set(3, GameTag::CurrentPlayer, 1);
        self.entity(e, Secrets::turns_in_play_change);
    }

    fn excluded(&self, s: S) -> bool {
        self.secret_with(s).is_some_and(|c| !c.contains(s))
    }

    /// 某职业那个奥秘现在的候选。
    fn secret_with(&self, s: S) -> Option<SecretSet> {
        let id = match class_of(s) {
            TagClass::Hunter => HUNTER,
            TagClass::Mage => MAGE,
            TagClass::Paladin => PALADIN,
            _ => ROGUE,
        };
        self.candidates(id)
    }

    fn candidates(&self, entity: u32) -> Option<SecretSet> {
        self.secrets
            .active()
            .iter()
            .find(|a| a.entity == entity)
            .map(|a| a.candidates())
    }

    /// 全部排除掉的种类。
    fn all_excluded(&self) -> BTreeSet<S> {
        S::all()
            .iter()
            .copied()
            .filter(|&s| self.excluded(s))
            .collect()
    }
}

fn class_of(s: S) -> TagClass {
    [
        TagClass::Hunter,
        TagClass::Mage,
        TagClass::Paladin,
        TagClass::Rogue,
    ]
    .into_iter()
    .find(|&c| SecretSet::of_class(c).contains(s))
    .unwrap()
}

// ---- S5：74 种奥秘，正反两面 ----

type Step = fn(&mut Board);

/// `(奥秘, 条件满足 → 排除, 差一点 → 不排除)`。两边的局面只差一个条件。
#[rustfmt::skip]
const CASES: &[(S, &[Step], &[Step])] = &[
    // ---- 猎人 ----
    // :479 随从或英雄打脸，攻击者还活着（:476），对手有空位
    (S::BearTrap, &[Board::hit_face, |b| b.attack(MY_HERO, OPP_HERO)], &[
        |b| { b.fill_board(); b.hit_face(); },
        |b| { let m = b.minion(ME); b.set(m, GameTag::Damage, 5); b.attack(m, OPP_HERO); },
        Board::hit_minion,
    ]),
    // :918 我方用英雄技能
    (S::DartTrap, &[|b| b.run(Secrets::hero_power)], &[|b| b.play(CardType::Spell)]),
    // :510 打脸，不看空位
    (S::ExplosiveTrap, &[Board::hit_face, |b| { b.fill_board(); b.hit_face(); }], &[
        Board::hit_minion,
        // 双方同一控制者的攻击不算（:461）
        |b| { let m = b.minion(OPP); b.attack(m, OPP_HERO); },
    ]),
    // :494 随从打脸；:530 随从打随从
    (S::FreezingTrap, &[Board::hit_face, Board::hit_minion], &[
        |b| b.attack(MY_HERO, OPP_HERO),
        |b| { let d = b.minion(OPP); b.attack(MY_HERO, d); },
        // 攻击者已经没血（:476）
        |b| { let m = b.minion(ME); b.set(m, GameTag::Damage, 5); b.attack(m, OPP_HERO); },
    ]),
    // :601 打出随从时对手手里有随从；:923 当时在手里、后来揭示为随从
    (S::HiddenCache, &[
        |b| { b.put(OPP, Zone::Hand, CardType::Minion); b.play_minion(); },
        |b| {
            let c = b.put(OPP, Zone::Hand, CardType::Invalid);
            b.play_minion();
            b.set(c, GameTag::Cardtype, i64::from(CardType::Minion.to_u32()));
            b.entity(c, Secrets::revealed_as_minion);
        },
    ], &[
        |b| { b.put(OPP, Zone::Hand, CardType::Spell); b.play_minion(); },
        |b| { b.put(ME, Zone::Hand, CardType::Minion); b.play_minion(); },
        // 打出随从之后才进手的
        |b| {
            b.play_minion();
            let c = b.put(OPP, Zone::Hand, CardType::Minion);
            b.entity(c, Secrets::revealed_as_minion);
        },
        // 揭示出来是法术
        |b| {
            let c = b.put(OPP, Zone::Hand, CardType::Invalid);
            b.play_minion();
            b.set(c, GameTag::Cardtype, i64::from(CardType::Spell.to_u32()));
            b.entity(c, Secrets::revealed_as_minion);
        },
    ]),
    // :485 打脸时场上另有不免疫的英雄或随从
    (S::Misdirection, &[Board::hit_face], &[
        |b| { b.set(MY_HERO, GameTag::Immune, 1); b.hit_face(); },
        Board::hit_minion,
        // 英雄自己打脸，场上只有两个英雄
        |b| b.attack(MY_HERO, OPP_HERO),
    ]),
    // :820 本回合第 3 张牌，有空位
    (S::RatTrap, &[|b| b.play_nth(3), |b| b.play_nth(4)], &[
        |b| b.play_nth(2),
        |b| { b.fill_board(); b.play_nth(3); },
    ]),
    // :566 打出非休眠随从
    (S::Snipe, &[|b| { b.play_minion(); }], &[play_dormant, |b| b.play(CardType::Spell)]),
    // :521 打随从，有空位
    (S::SnakeTrap, &[Board::hit_minion], &[hit_minion_on_full_board, Board::hit_face]),
    // :881 打出法术，有空位
    (S::CatTrick, &[|b| b.play(CardType::Spell)], &[
        |b| { b.fill_board(); b.play(CardType::Spell); },
        |b| b.play(CardType::Minion),
    ]),
    // :522 打随从，有空位
    (S::VenomstrikeTrap, &[Board::hit_minion], &[hit_minion_on_full_board, Board::hit_face]),
    // :503 打脸，有空位，不看攻击者死活
    (S::WanderingMonster, &[Board::hit_face, |b| b.attack(MY_HERO, OPP_HERO)], &[
        |b| { b.fill_board(); b.hit_face(); },
        Board::hit_minion,
    ]),
    // :887 打出法术，我方场上有随从
    (S::PressurePlate, &[|b| { b.minion(ME); b.play(CardType::Spell); }], &[
        |b| { b.minion(OPP); b.play(CardType::Spell); },
        |b| { b.minion(ME); b.play(CardType::Weapon); },
    ]),
    // :520 打随从，有空位
    (S::PackTactics, &[Board::hit_minion], &[hit_minion_on_full_board, Board::hit_face]),
    // :771 对手回合开始，对手至少两个随从，有空位
    (S::OpenTheCages, &[|b| { let m = b.minion(OPP); b.minion(OPP); b.opponent_turn(m); }], &[
        |b| { let m = b.minion(OPP); b.opponent_turn(m); },
        |b| { b.minions(OPP, 6); let m = b.minion(OPP); b.opponent_turn(m); },
        // 我方随从的计数变化不触发这一支（:767）
        |b| { b.minions(OPP, 2); let m = b.minion(ME); b.opponent_turn(m); },
    ]),
    // :852 打出法术
    (S::IceTrap, &[|b| b.play(CardType::Spell), |b| { b.fill_board(); b.play(CardType::Spell); }], &[
        |b| b.play(CardType::Minion),
        |b| b.play(CardType::Weapon),
    ]),
    // :657 对手随从在我方回合死亡，不看空位
    (S::EmergencyManeuvers, &[
        |b| { let m = b.minion(OPP); b.kill_opponent_minion(m); },
        |b| { let m = b.minion(OPP); b.fill_board(); b.kill_opponent_minion(m); },
    ], &[|b| { let m = b.play_minion(); b.to(m, Zone::Graveyard); b.entity(m, Secrets::player_minion_death); }]),
    // :818 本回合第 3 张牌，不看空位
    (S::MotionDenied, &[|b| b.play_nth(3), |b| { b.fill_board(); b.play_nth(3); }], &[|b| b.play_nth(2)]),
    // :583 打出随从，有空位；休眠的也算
    (S::Zombeeees, &[|b| { b.play_minion(); }, play_dormant], &[|b| { b.fill_board(); b.play_minion(); }]),
    // :796 我方回合结束时没有剩余法力
    (S::HiddenMeaning, &[|b| b.run(|s, ctx| s.player_turn_ended(ctx, 0))], &[
        |b| b.run(|s, ctx| s.player_turn_ended(ctx, 1)),
        |b| b.run(|s, ctx| s.player_mana_remaining(ctx, 0)),
    ]),
    // :513 打随从
    (S::BaitAndSwitch, &[Board::hit_minion, hit_minion_on_full_board], &[Board::hit_face]),
    // :564 打出非休眠随从；:858 打出法术；:894 打出武器
    (S::BargainBin, &[
        |b| { b.play_minion(); },
        |b| b.play(CardType::Spell),
        |b| b.play(CardType::Weapon),
    ], &[play_dormant, |b| b.play(CardType::Location)]),

    // ---- 法师 ----
    // :845 打出法术
    (S::Counterspell, &[|b| b.play(CardType::Spell)], &[
        |b| b.play(CardType::Minion),
        |b| b.play(CardType::Weapon),
    ]),
    // :612 对手随从死亡，手牌不满
    (S::Duplicate, &[kill_one], &[kill_one_with_full_hand]),
    // :656 对手随从死亡，不看空位
    (S::Effigy, &[kill_one, kill_one_with_full_hand], &[
        |b| { let m = b.play_minion(); b.to(m, Zone::Graveyard); b.entity(m, Secrets::player_minion_death); },
    ]),
    // :568 打出非休眠随从
    (S::ExplosiveRunes, &[|b| { b.play_minion(); }], &[play_dormant]),
    // :587 打出随从，手牌不满；休眠的也算
    (S::FrozenClone, &[|b| { b.play_minion(); }, play_dormant], &[|b| { b.fill_hand(); b.play_minion(); }]),
    // :509 打脸
    (S::IceBarrier, &[Board::hit_face, |b| b.attack(MY_HERO, OPP_HERO)], &[Board::hit_minion]),
    // 旧版没有任何一处排除它：始终保留，见 `ice_block_is_never_excluded`
    (S::IceBlock, &[], &[Board::hit_face, Board::hit_minion, kill_one]),
    // :868 打出法术，手牌不满
    (S::ManaBind, &[|b| b.play(CardType::Spell)], &[|b| { b.fill_hand(); b.play(CardType::Spell); }]),
    // :579 打出随从，有空位
    (S::MirrorEntity, &[|b| { b.play_minion(); }, play_dormant], &[|b| { b.fill_board(); b.play_minion(); }]),
    // :525 打随从，有空位，我方回合
    (S::OasisAlly, &[Board::hit_minion], &[
        hit_minion_on_full_board,
        |b| { b.set(2, GameTag::CurrentPlayer, 0); b.hit_minion(); },
        Board::hit_face,
    ]),
    // :572 打出非休眠随从
    (S::PotionOfPolymorph, &[|b| { b.play_minion(); }], &[play_dormant]),
    // :879 法术以随从为目标，有空位
    (S::Spellbender, &[|b| { let m = b.minion(OPP); b.play_spell_at(m); }], &[
        |b| b.play_spell_at(OPP_HERO),
        |b| b.play(CardType::Spell),
        |b| { b.minions(OPP, 6); let m = b.minion(OPP); b.play_spell_at(m); },
    ]),
    // :519 打随从，有空位
    (S::SplittingImage, &[Board::hit_minion], &[hit_minion_on_full_board, Board::hit_face]),
    // :495 随从打脸，攻击者还活着
    (S::Vaporize, &[Board::hit_face], &[
        |b| b.attack(MY_HERO, OPP_HERO),
        Board::hit_minion,
        |b| { let m = b.minion(ME); b.set(m, GameTag::Damage, 5); b.attack(m, OPP_HERO); },
    ]),
    // :493 随从打脸
    (S::FlameWard, &[Board::hit_face], &[|b| b.attack(MY_HERO, OPP_HERO), Board::hit_minion]),
    // :882 打出法术，有空位
    (S::NetherwindPortal, &[|b| b.play(CardType::Spell)], &[|b| { b.fill_board(); b.play(CardType::Spell); }]),
    // :779 对手回合开始，上一个我方回合对手英雄没受过伤
    (S::RiggedFaireGame, &[
        |b| b.opponent_turn(OPP_HERO),
        // 受的是免疫伤害，不算（:738-747）
        |b| { b.set(OPP_HERO, GameTag::Immune, 1); b.entity(OPP_HERO, |s, ctx, e| s.lost_armor(ctx, e, 2)); b.opponent_turn(OPP_HERO); },
        // 更早的回合受过伤
        |b| { b.entity(OPP_HERO, |s, ctx, e| s.lost_armor(ctx, e, 2)); b.turn += 1; b.opponent_turn(OPP_HERO); },
    ], &[
        |b| { b.entity(OPP_HERO, |s, ctx, e| s.lost_armor(ctx, e, 2)); b.opponent_turn(OPP_HERO); },
        |b| { let m = b.minion(ME); let c = b.damage(m, OPP_HERO, 1); b.check(c); b.opponent_turn(OPP_HERO); },
        // 我方后手：对手这一回合之前的我方回合号小 1（:777）
        |b| {
            b.set(2, GameTag::FirstPlayer, 0);
            b.entity(OPP_HERO, |s, ctx, e| s.lost_armor(ctx, e, 2));
            b.turn += 1;
            b.opponent_turn(OPP_HERO);
        },
    ]),
    // :505 随从打脸，有空位
    (S::VengefulVisage, &[Board::hit_face], &[
        |b| b.attack(MY_HERO, OPP_HERO),
        |b| { b.fill_board(); b.hit_face(); },
        Board::hit_minion,
    ]),
    // :570 打出非休眠随从
    (S::Objection, &[|b| { b.play_minion(); }], &[play_dormant]),
    // :831 打出刚抽到的牌（在手里待了 1 个回合），手牌不满
    (S::AzeriteVein, &[|b| b.play_held(1)], &[
        |b| b.play_held(2),
        |b| b.play_held(0),
        |b| { b.fill_hand(); b.play_held(1); },
    ]),
    // :759 对手回合开始，对手有随从、有空位
    (S::SummoningWard, &[|b| { b.minion(OPP); b.opponent_turn(OPP_HERO); }], &[
        |b| b.opponent_turn(OPP_HERO),
        |b| { b.fill_board(); b.opponent_turn(OPP_HERO); },
        |b| { b.minion(OPP); b.entity(OPP_HERO, Secrets::turns_in_play_change); },
    ]),
    // :762 对手回合开始，我方有随从
    (S::FlamesOfInfinity, &[|b| { b.minion(ME); b.opponent_turn(OPP_HERO); }], &[
        |b| { b.minion(OPP); b.opponent_turn(OPP_HERO); },
        |b| { b.minion(ME); b.entity(OPP_HERO, Secrets::turns_in_play_change); },
    ]),
    // :473 随从攻击
    (S::MysticMisdirection, &[Board::hit_face, Board::hit_minion], &[|b| b.attack(MY_HERO, OPP_HERO)]),

    // ---- 圣骑士 ----
    // :515 打没有圣盾的随从
    (S::AutodefenseMatrix, &[Board::hit_minion], &[
        |b| { let (m, d) = (b.minion(ME), b.minion(OPP)); b.set(d, GameTag::DivineShield, 1); b.attack(m, d); },
        Board::hit_face,
    ]),
    // :699 对手随从死亡，场上还剩随从
    (S::Avenge, &[|b| { let m = b.minion(OPP); b.minion(OPP); b.kill_opponent_minion(m); }], &[
        kill_one,
        // 剩下的是不可触碰的（`opponentMinionCount`）
        |b| { let (m, u) = (b.minion(OPP), b.minion(OPP)); b.set(u, GameTag::Untouchable, 1); b.kill_opponent_minion(m); },
        // 检查还没排空
        |b| { let m = b.minion(OPP); b.minion(OPP); let _ = b.opponent_minion_dies(m); },
    ]),
    // :769 对手回合开始，对手的随从
    (S::CompetitiveSpirit, &[|b| { let m = b.minion(OPP); b.opponent_turn(m); }], &[
        |b| { let m = b.minion(ME); b.opponent_turn(m); },
        |b| { let m = b.minion(OPP); b.entity(m, Secrets::turns_in_play_change); },
        |b| { b.minion(OPP); b.opponent_turn(OPP_HERO); },
    ]),
    // :950 对手英雄受伤，不免疫
    (S::EyeForAnEye, &[hit_opponent_hero], &[
        |b| { b.set(OPP_HERO, GameTag::Immune, 1); hit_opponent_hero(b); },
        |b| { let (m, d) = (b.minion(ME), b.minion(OPP)); let c = b.damage(m, d, 1); b.check(c); },
        |b| { let m = b.minion(OPP); let c = b.damage(m, MY_HERO, 1); b.check(c); },
        // 掉护甲不算受伤（:738）
        |b| b.entity(OPP_HERO, |s, ctx, e| s.lost_armor(ctx, e, 2)),
    ]),
    // :613 对手随从死亡，手牌不满
    (S::GetawayKodo, &[kill_one], &[kill_one_with_full_hand]),
    // :821 本回合第 3 张牌，有空位
    (S::GallopingSavior, &[|b| b.play_nth(3)], &[|b| b.play_nth(2), |b| { b.fill_board(); b.play_nth(3); }]),
    // :618 对手本回合已有随从死亡
    (S::HandOfSalvation, &[|b| { b.set(3, GameTag::NumFriendlyMinionsThatDiedThisTurn, 1); kill_one(b); }], &[
        kill_one,
        |b| { b.set(2, GameTag::NumFriendlyMinionsThatDiedThisTurn, 1); kill_one(b); },
    ]),
    // :825 本回合第 3 张牌，手牌不满
    (S::HiddenWisdom, &[|b| b.play_nth(3), |b| { b.fill_board(); b.play_nth(3); }], &[
        |b| b.play_nth(2),
        |b| { b.fill_hand(); b.play_nth(3); },
    ]),
    // :863 打出法术，对手场上有随从
    (S::NeverSurrender, &[|b| { b.minion(OPP); b.play(CardType::Spell); }], &[
        |b| { b.minion(ME); b.play(CardType::Spell); },
        |b| { let m = b.minion(OPP); b.set(m, GameTag::Untouchable, 1); b.play(CardType::Spell); },
        |b| { b.minion(OPP); b.play(CardType::Minion); },
    ]),
    // :468 任何攻击，有空位
    (S::NobleSacrifice, &[Board::hit_face, Board::hit_minion, |b| b.attack(MY_HERO, OPP_HERO)], &[
        |b| { b.fill_board(); b.hit_face(); },
    ]),
    // :860 打出法术
    (S::OhMyYogg, &[|b| b.play(CardType::Spell)], &[|b| b.play(CardType::Minion)]),
    // :970 我方一个随从一次造成 3 点以上伤害、自己还活着
    (S::Reckoning, &[|b| { let (m, d) = (b.minion(ME), b.minion(OPP)); let c = b.damage(m, d, 3); b.check(c); }], &[
        |b| { let (m, d) = (b.minion(ME), b.minion(OPP)); let c = b.damage(m, d, 2); b.check(c); },
        |b| { let d = b.minion(OPP); let c = b.damage(MY_HERO, d, 5); b.check(c); },
        |b| { let (m, d) = (b.minion(OPP), b.minion(ME)); let c = b.damage(m, d, 5); b.check(c); },
        // 检查时已经没血、或已经进了坟场（体力变回原值）
        |b| { let (m, d) = (b.minion(ME), b.minion(OPP)); let c = b.damage(m, d, 3); b.set(m, GameTag::Damage, 5); b.check(c); },
        |b| { let (m, d) = (b.minion(ME), b.minion(OPP)); let c = b.damage(m, d, 3); b.to(m, Zone::Graveyard); b.check(c); },
    ]),
    // :652 对手随从死亡，亡语补完场还有空位
    (S::Redemption, &[kill_one, |b| { b.minions(OPP, 6); kill_one(b); }], &[
        |b| { b.minions(OPP, 7); kill_one(b); },
    ]),
    // :574 打出非休眠随从
    (S::Repentance, &[|b| { b.play_minion(); }], &[play_dormant]),
    // :890 打出随从后我方有 4 个以上随从
    (S::SacredTrial, &[|b| { b.minions(ME, 3); b.play(CardType::Minion); }], &[
        |b| { b.minions(ME, 2); b.play(CardType::Minion); },
        |b| { b.minions(ME, 4); b.play(CardType::Spell); },
    ]),
    // :472 随从攻击
    (S::JudgementofJustice, &[Board::hit_face, Board::hit_minion], &[|b| b.attack(MY_HERO, OPP_HERO)]),

    // ---- 潜行者 ----
    // :581 打出随从，有空位
    (S::Ambush, &[|b| { b.play_minion(); }, play_dormant], &[|b| { b.fill_board(); b.play_minion(); }]),
    // :512 打随从
    (S::Bamboozle, &[Board::hit_minion, hit_minion_on_full_board], &[Board::hit_face]),
    // :614 对手随从死亡，手牌不满
    (S::CheatDeath, &[kill_one], &[kill_one_with_full_hand]),
    // :867 打出法术，手牌不满
    (S::DirtyTricks, &[|b| b.play(CardType::Spell)], &[|b| { b.fill_hand(); b.play(CardType::Spell); }]),
    // :951 对手英雄受伤，不免疫
    (S::Evasion, &[hit_opponent_hero], &[
        |b| { b.set(OPP_HERO, GameTag::Immune, 1); hit_opponent_hero(b); },
        |b| { let (m, d) = (b.minion(ME), b.minion(OPP)); let c = b.damage(m, d, 1); b.check(c); },
    ]),
    // :790 对手回合开始，我方上回合打过牌
    (S::Plagiarize, &[|b| b.run(|s, ctx| s.opponent_turn_start(ctx, 1))], &[
        |b| b.run(|s, ctx| s.opponent_turn_start(ctx, 0)),
    ]),
    // :497 随从打脸，有空位
    (S::ShadowClone, &[Board::hit_face], &[
        |b| { b.fill_board(); b.hit_face(); },
        |b| b.attack(MY_HERO, OPP_HERO),
        Board::hit_minion,
    ]),
    // :910 我方本回合已抽过牌，再抽
    (S::Shenanigans, &[|b| { b.set(2, GameTag::NumCardsDrawnThisTurn, 1); b.run(Secrets::card_drawn); }], &[
        |b| b.run(Secrets::card_drawn),
        |b| { b.set(3, GameTag::NumCardsDrawnThisTurn, 1); b.run(Secrets::card_drawn); },
    ]),
    // :490 随从打脸，我方另有随从
    (S::SuddenBetrayal, &[|b| { b.minion(ME); b.hit_face(); }], &[
        Board::hit_face,
        |b| { b.minions(ME, 2); b.attack(MY_HERO, OPP_HERO); },
        |b| { b.minion(ME); b.hit_minion(); },
    ]),
    // :802 我方用光法力，手牌不满
    (S::DoubleCross, &[|b| b.run(|s, ctx| s.player_mana_remaining(ctx, 0))], &[
        |b| b.run(|s, ctx| s.player_mana_remaining(ctx, 1)),
        |b| { b.fill_hand(); b.run(|s, ctx| s.player_mana_remaining(ctx, 0)); },
    ]),
    // :589 打出随从，没有别的条件
    (S::Kidnap, &[|b| { b.play_minion(); }, |b| { b.fill_board(); b.fill_hand(); play_dormant(b); }], &[
        |b| b.play(CardType::Minion),
    ]),
    // :883 打出法术，有空位
    (S::StickySituation, &[|b| b.play(CardType::Spell)], &[|b| { b.fill_board(); b.play(CardType::Spell); }]),
    // :757 对手回合开始
    (S::Perjury, &[|b| b.opponent_turn(OPP_HERO)], &[|b| b.entity(OPP_HERO, Secrets::turns_in_play_change)]),
];

fn play_dormant(b: &mut Board) {
    let m = b.minion(ME);
    b.set(m, GameTag::Dormant, 1);
    b.entity(m, Secrets::minion_played);
}

fn hit_minion_on_full_board(b: &mut Board) {
    b.minions(OPP, 6);
    b.hit_minion();
}

fn kill_one(b: &mut Board) {
    let m = b.minion(OPP);
    b.kill_opponent_minion(m);
}

fn kill_one_with_full_hand(b: &mut Board) {
    b.fill_hand();
    kill_one(b);
}

fn hit_opponent_hero(b: &mut Board) {
    let m = b.minion(ME);
    let c = b.damage(m, OPP_HERO, 1);
    b.check(c);
}

#[test]
fn every_secret_is_excluded_when_met_and_kept_on_a_near_miss() {
    let order: Vec<S> = CASES.iter().map(|c| c.0).collect();
    assert_eq!(order, S::all(), "74 种一种不漏、次序同表");
    let (mut met, mut near) = (0, 0);
    let mut errs = Vec::new();
    for &(secret, excluded, kept) in CASES {
        assert!(!kept.is_empty(), "{secret:?}");
        assert!(!excluded.is_empty() || secret == S::IceBlock, "{secret:?}");
        for (i, step) in excluded.iter().enumerate() {
            let mut b = Board::new();
            assert!(!b.excluded(secret));
            step(&mut b);
            if !b.excluded(secret) {
                errs.push(format!("{secret:?} 满足 #{i}：没排除"));
            }
            met += 1;
        }
        for (i, step) in kept.iter().enumerate() {
            let mut b = Board::new();
            step(&mut b);
            if b.excluded(secret) {
                errs.push(format!("{secret:?} 差一点 #{i}：排除了"));
            }
            near += 1;
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
    eprintln!("奥秘逻辑：74 种，满足 {met} 例，差一点 {near} 例");
}

/// 旧代码没有一处排除寒冰屏障：把所有「满足」的局面依次在同一个场面上跑完，只剩它。
#[test]
fn ice_block_is_never_excluded() {
    let mut b = Board::new();
    let mut turn = 100;
    for &(_, excluded, _) in CASES {
        for step in excluded {
            let mut fresh = Board::new();
            fresh.secrets = b.secrets.clone();
            turn += 10; // 回合开始的水位总能过
            fresh.turn = turn;
            step(&mut fresh);
            assert!(!fresh.excluded(S::IceBlock));
            b.secrets = fresh.secrets;
        }
    }
    let left: Vec<S> = S::all()
        .iter()
        .copied()
        .filter(|&s| !b.excluded(s))
        .collect();
    assert_eq!(left, [S::IceBlock]);
}

/// 每种事件在一个普通局面上恰好排除这些，一种不多：防止条件写对了、归属写错。
#[test]
#[rustfmt::skip]
fn plain_events_exclude_exactly_these() {
    let run = |step: Step| { let mut b = Board::new(); step(&mut b); b.all_excluded() };
    let set = |s: &[S]| s.iter().copied().collect::<BTreeSet<S>>();
    // :466-532 随从打脸
    assert_eq!(run(Board::hit_face), set(&[
        S::NobleSacrifice, S::JudgementofJustice, S::MysticMisdirection, S::BearTrap, S::Misdirection,
        S::FlameWard, S::FreezingTrap, S::Vaporize, S::ShadowClone, S::WanderingMonster, S::VengefulVisage,
        S::IceBarrier, S::ExplosiveTrap,
    ]));
    // 英雄打脸，场上没有第三个角色
    assert_eq!(run(|b| b.attack(MY_HERO, OPP_HERO)), set(&[
        S::NobleSacrifice, S::BearTrap, S::WanderingMonster, S::IceBarrier, S::ExplosiveTrap,
    ]));
    // 随从打随从
    assert_eq!(run(Board::hit_minion), set(&[
        S::NobleSacrifice, S::JudgementofJustice, S::MysticMisdirection, S::Bamboozle, S::BaitAndSwitch,
        S::AutodefenseMatrix, S::SplittingImage, S::PackTactics, S::SnakeTrap, S::VenomstrikeTrap,
        S::OasisAlly, S::FreezingTrap,
    ]));
    // :554-604 打出随从，对手手牌为空
    assert_eq!(run(|b| { b.play_minion(); }), set(&[
        S::BargainBin, S::Snipe, S::ExplosiveRunes, S::Objection, S::PotionOfPolymorph, S::Repentance,
        S::MirrorEntity, S::Ambush, S::Zombeeees, S::FrozenClone, S::Kidnap,
    ]));
    // :810-897 打出没有目标的法术，双方都没有随从
    assert_eq!(run(|b| b.play(CardType::Spell)), set(&[
        S::Counterspell, S::IceTrap, S::BargainBin, S::OhMyYogg, S::DirtyTricks, S::ManaBind,
        S::CatTrick, S::NetherwindPortal, S::StickySituation,
    ]));
    // :607-663 对手唯一的随从死亡
    assert_eq!(run(kill_one), set(&[
        S::Duplicate, S::GetawayKodo, S::CheatDeath, S::Redemption, S::Effigy, S::EmergencyManeuvers,
    ]));
    // :750-782 对手回合开始，场上没有随从
    assert_eq!(run(|b| b.opponent_turn(OPP_HERO)), set(&[S::Perjury, S::RiggedFaireGame]));
    // 打出随从牌、任务 / 地标：手里刚抽到、连打三张以外没有别的
    assert_eq!(run(|b| b.play(CardType::Minion)), set(&[]));
    assert_eq!(run(|b| b.play(CardType::Location)), set(&[]));
}

// ---- S6：流程 ----

/// :87-99 职业不认得、没有 `CLASS`、不是奥秘的不加；四职业以外加了但没有候选。
#[test]
fn new_secrets_need_a_known_class() {
    let mut b = Board::empty();
    b.hang(50, TagClass::Priest);
    assert_eq!(b.candidates(50), Some(SecretSet::EMPTY));
    let add = |b: &mut Board, id: u32, secret: i64, class: i64| {
        b.put_as(id, OPP, Zone::Secret, CardType::Spell);
        b.set(id, GameTag::Secret, secret);
        b.set(id, GameTag::Class, class);
        b.entity(id, Secrets::new_secret);
        b.candidates(id).is_some()
    };
    let mage = i64::from(TagClass::Mage.to_u32());
    assert!(add(&mut b, 51, 1, mage));
    assert!(!add(&mut b, 52, 0, mage), "不是奥秘");
    assert!(!add(&mut b, 53, 1, 0), "没有 CLASS");
    assert!(!add(&mut b, 54, 1, 999), "没见过的职业");
    assert_eq!(b.candidates(51), Some(SecretSet::of_class(TagClass::Mage)));
}

/// :92-96 同名奥秘不能挂两个：新挂上的认得出来，先从**已有**的里排除，自己不受影响。
#[test]
fn a_known_new_secret_is_excluded_from_the_older_ones() {
    let mut b = Board::empty();
    b.hang(50, TagClass::Mage);
    b.put_as(51, OPP, Zone::Secret, CardType::Spell);
    b.set(51, GameTag::Secret, 1);
    b.set(51, GameTag::Class, i64::from(TagClass::Mage.to_u32()));
    b.know(51, cards::CORE_EX1_287); // 法术反制的核心版
    b.entity(51, Secrets::new_secret);
    assert!(!b.candidates(50).unwrap().contains(S::Counterspell));
    assert!(b.candidates(51).unwrap().contains(S::Counterspell));
}

/// :111-127 奥秘离场：移除它，同名的从其余里排除；再来一次什么也不做。
#[test]
fn a_revealed_secret_is_removed_and_excluded_elsewhere() {
    let mut b = Board::empty();
    b.hang(50, TagClass::Mage);
    b.hang(51, TagClass::Mage);
    b.know(50, cards::EX1_294);
    b.entity(50, Secrets::remove_secret);
    assert_eq!(b.candidates(50), None);
    assert!(!b.candidates(51).unwrap().contains(S::MirrorEntity));
    let before = b.secrets.clone();
    b.entity(50, Secrets::remove_secret);
    assert_eq!(b.secrets, before);
    // 没亮明就离场的，只是移除
    b.hang(52, TagClass::Mage);
    b.entity(51, Secrets::remove_secret);
    assert_eq!(b.candidates(52), Some(SecretSet::of_class(TagClass::Mage)));
}

/// `Secret.swift:41-57`：`SECRET_LOCKED` 挡排除，不挡恢复。
#[test]
fn a_locked_secret_ignores_exclusions_but_not_restores() {
    let mut b = Board::new();
    b.set(MAGE, GameTag::SecretLocked, 1);
    b.hit_face();
    assert_eq!(
        b.candidates(MAGE),
        Some(SecretSet::of_class(TagClass::Mage))
    );
    assert!(b.excluded(S::ExplosiveTrap), "没锁的照常");

    let mut b = Board::new();
    let m = b.play_minion();
    assert!(b.excluded(S::Objection));
    b.set(MAGE, GameTag::SecretLocked, 1);
    b.trigger(HUNTER, cards::EX1_609);
    b.entity(m, Secrets::player_minion_death);
    assert!(!b.excluded(S::Objection), "锁住以后仍能恢复");
}

/// :129-137 `toggle` 拿单个 id 去比整组，只对单版本的奥秘有效（照抄）。
#[test]
fn toggle_only_works_for_single_version_secrets() {
    let mut b = Board::new();
    let toggle = |b: &mut Board, c| b.run(|s, ctx| s.toggle(ctx, c));
    toggle(&mut b, cards::FP1_018);
    assert_eq!(b.all_excluded(), BTreeSet::from([S::Duplicate]));
    toggle(&mut b, cards::FP1_018);
    assert!(b.all_excluded().is_empty());
    toggle(&mut b, cards::EX1_287); // 法术反制有三版
    toggle(&mut b, YETI);
    assert!(b.all_excluded().is_empty());
}

/// :87、:899 新挂上猎人奥秘：此前对手手里的牌对军备宝箱不再说明问题。
#[test]
fn a_new_hunter_secret_forgets_the_opponents_old_hand() {
    let seen_later = |class: TagClass| {
        let mut b = Board::new();
        let c = b.put(OPP, Zone::Hand, CardType::Invalid);
        b.play_minion();
        b.hang(60, class);
        b.set(c, GameTag::Cardtype, i64::from(CardType::Minion.to_u32()));
        b.entity(c, Secrets::revealed_as_minion);
        b.excluded(S::HiddenCache)
    };
    assert!(!seen_later(TagClass::Hunter));
    assert!(seen_later(TagClass::Mage));
}

/// :536-552 攻击途中触发「快速战斗」类奥秘：按宣告中的攻击再补一轮，不含要求攻击者还能打的那几种。
#[test]
#[rustfmt::skip]
fn fast_combat_replays_the_proposed_attack() {
    let run = |card: CardIdx, proposed: bool, gone: bool| {
        let mut b = Board::new();
        let m = b.minion(ME);
        b.proposed = proposed.then_some((if gone { 999 } else { m }, OPP_HERO));
        b.know(PALADIN, card);
        b.entity(PALADIN, Secrets::remove_secret);
        b.all_excluded()
    };
    // 五种快速战斗奥秘都算；崇高牺牲是圣骑士的，自己已经移除
    let want = BTreeSet::from([
        S::MysticMisdirection, S::WanderingMonster, S::VengefulVisage, S::IceBarrier, S::ExplosiveTrap,
    ]);
    assert_eq!(run(cards::EX1_130, true, false), want);
    // 冰冻陷阱触发：另加「同名排除」
    let mut with_freezing = want;
    with_freezing.insert(S::FreezingTrap);
    assert_eq!(run(cards::EX1_611, true, false), with_freezing);
    // 没有宣告中的攻击、攻击者找不到、不是快速战斗类的：只有移除
    assert!(run(cards::EX1_130, false, false).is_empty());
    assert!(run(cards::EX1_130, true, true).is_empty());
    assert!(run(cards::FP1_020, true, false).is_empty());
}

/// 快速战斗在移除**之前**做（:119-120）。将要移除的那个随即消失，先后对其余奥秘没有可见差别。
#[test]
fn fast_combat_needs_an_active_secret() {
    let mut b = Board::empty();
    let m = b.minion(ME);
    b.proposed = Some((m, OPP_HERO));
    b.hang(50, TagClass::Hunter);
    b.know(50, cards::EX1_611);
    b.entity(50, Secrets::remove_secret);
    assert!(b.secrets.active().is_empty());
    // 已经移除过的不再补
    b.hang(51, TagClass::Mage);
    b.entity(50, Secrets::remove_secret);
    assert_eq!(b.candidates(51), Some(SecretSet::of_class(TagClass::Mage)));
}

/// 打出随从后它死于另一个「打出随从」类奥秘，其余同类没机会触发：恢复（:554-585、:666-680）。
#[test]
#[rustfmt::skip]
fn exclusions_are_restored_when_the_minion_died_to_a_secret() {
    let mut b = Board::new();
    let m = b.play_minion();
    b.trigger(HUNTER, cards::WON_018); // 狙击的另一版
    b.to(m, Zone::Graveyard);
    b.entity(m, Secrets::player_minion_death);
    // 存下来的九种里，法师 / 圣骑士 / 潜行者的都恢复；寒冰克隆、绑架没存（照抄），不恢复
    assert_eq!(b.all_excluded(), BTreeSet::from([S::FrozenClone, S::Kidnap]));
}

#[test]
fn restores_need_the_same_minion_a_minion_played_trigger_and_saved_exclusions() {
    let mut reference = Board::new();
    reference.play_minion();
    let kept = reference.all_excluded().len();
    let left = |f: fn(&mut Board, u32)| {
        let mut b = Board::new();
        let m = b.play_minion();
        f(&mut b, m);
        b.all_excluded().len()
    };
    let die = |b: &mut Board, m| b.entity(m, Secrets::player_minion_death);
    assert_eq!(kept, 11);

    // 没有奥秘触发，死于别的
    assert_eq!(left(|b, m| b.entity(m, Secrets::player_minion_death)), kept);
    // 触发的不是「打出随从」类（复仇）：只多出移除
    let mut b = Board::new();
    let m = b.play_minion();
    b.trigger(PALADIN, cards::FP1_020);
    die(&mut b, m);
    assert!(b.excluded(S::Objection));
    // 死的是另一个随从
    let mut b = Board::new();
    b.play_minion();
    let other = b.minion(ME);
    b.trigger(HUNTER, cards::EX1_609);
    die(&mut b, other);
    assert!(b.excluded(S::Objection));
    // 又打了一张牌（:813）、又到我方回合（:784）：存的清空
    for clear in [(|b| b.play(CardType::Location)) as Step, |b| {
        b.run(|s, _| s.player_turn_start())
    }] {
        let mut b = Board::new();
        let m = b.play_minion();
        clear(&mut b);
        b.trigger(HUNTER, cards::EX1_609);
        die(&mut b, m);
        assert!(b.excluded(S::Objection));
    }
    // 打出下一个随从时，之前触发过的不算（:558）
    let mut b = Board::new();
    b.play_minion();
    b.run(|s, _| s.secret_triggered(HUNTER));
    b.know(HUNTER, cards::EX1_609);
    let m = b.play_minion();
    die(&mut b, m);
    assert!(b.excluded(S::Objection));
}

/// :50-56 打出随从之前就排除过的不存，死于奥秘也不恢复；触发的那一种也不恢复（:124）。
#[test]
fn exclusions_made_earlier_are_not_restored() {
    let mut b = Board::new();
    b.run(|s, ctx| s.toggle(ctx, cards::MAW_006)); // 异议
    let m = b.play_minion();
    b.hang(60, TagClass::Rogue);
    b.trigger(ROGUE, cards::BT_707); // 伏击
    b.entity(m, Secrets::player_minion_death);
    assert!(b.excluded(S::Objection), "早就排除了");
    assert!(!b.excluded(S::Snipe), "这次排除的恢复");
    assert!(
        !b.candidates(60).unwrap().contains(S::Ambush),
        "刚触发的同名"
    );
}

/// :682-720 排队以后、检查以前的死亡不再累加，也不再排队；死亡那一刻场上已空的检查时也不排除。
#[test]
fn avenge_checks_merge_until_drained() {
    let mut b = Board::new();
    let (a, c) = (b.minion(OPP), b.minion(OPP));
    let first = b.opponent_minion_dies(a);
    assert_eq!(first, Some(SecretCheck::Avenge { had_minions: true }));
    assert_eq!(b.opponent_minion_dies(c), None, "合并");
    b.check(first);
    assert!(!b.excluded(S::Avenge), "检查时场上已空");

    // 排空以后重新计
    let (a, _) = (b.minion(OPP), b.minion(OPP));
    b.kill_opponent_minion(a);
    assert!(b.excluded(S::Avenge));

    // 死亡时没有别的随从，检查前才召出来的不算
    let mut b = Board::new();
    let a = b.minion(OPP);
    let first = b.opponent_minion_dies(a);
    assert_eq!(first, Some(SecretCheck::Avenge { had_minions: false }));
    b.minion(OPP);
    b.check(first);
    assert!(!b.excluded(S::Avenge));
}

/// 一个带亡语的随从死亡，场上另有 `left` 个：`(复仇排除了吗, 救赎排除了吗)`。
fn deathrattle(left: usize, prepare: impl FnOnce(&mut Board, u32)) -> (bool, bool) {
    let mut b = Board::new();
    let m = b.minion(OPP);
    b.set(m, GameTag::Deathrattle, 1);
    b.minions(OPP, left);
    prepare(&mut b, m);
    b.kill_opponent_minion(m);
    (b.excluded(S::Avenge), b.excluded(S::Redemption))
}

/// :621-652 亡语会补上场的随从：复仇检查要减去它们，补满了场救赎也不触发。
#[test]
fn deathrattle_summons_are_counted() {
    let know = |c| move |b: &mut Board, m| b.know(m, c);
    let rat_pack = cards::CFM_316; // 2 个
    // 剩 3 个 > 召 2 个：是真剩；剩 2 个：可能都是召的
    assert_eq!(deathrattle(3, know(rat_pack)), (true, true));
    assert_eq!(deathrattle(2, know(rat_pack)), (false, true));
    // 救赎：场上 < 7 - 召的
    assert_eq!(deathrattle(4, know(rat_pack)), (true, true));
    assert_eq!(deathrattle(5, know(rat_pack)), (true, false));
    // 亡语被沉默（标签为 0）、表里没有的：按 0 个
    let silenced = |b: &mut Board, m| {
        b.know(m, rat_pack);
        b.set(m, GameTag::Deathrattle, 0);
    };
    assert_eq!(deathrattle(1, silenced), (true, true));
    assert_eq!(deathrattle(1, know(YETI)), (true, true));
    // 亡语标签大于 1 的不算激活（Entity.swift:61）
    let twice = |b: &mut Board, m| {
        b.know(m, rat_pack);
        b.set(m, GameTag::Deathrattle, 2);
    };
    assert_eq!(deathrattle(1, twice), (true, true));
}

#[test]
fn extra_deathrattles_multiply_the_summons() {
    let rats = |extra: i64, whose: u32| {
        move |b: &mut Board, m| {
            b.know(m, cards::CFM_316);
            b.set(whose, GameTag::ExtraDeathrattles, extra);
        }
    };
    // 2 × 2 = 4
    assert_eq!(deathrattle(4, rats(1, 3)), (false, false));
    assert!(deathrattle(5, rats(1, 3)).0);
    assert_eq!(deathrattle(2, rats(1, 3)), (false, true));
    // 2 × 3 = 6
    assert!(!deathrattle(6, rats(2, 3)).0);
    // 我方的额外亡语不管对手的随从
    assert!(deathrattle(4, rats(1, 2)).0);
}

/// :625-630 斯塔拉格与费尔根：另一半已经在对手坟场才召唤塔迪乌斯。
#[test]
fn stalagg_and_feugen_need_each_other() {
    let (stalagg, feugen) = (cards::FP1_014, cards::FP1_015);
    let run = |dying, other: Option<(CardIdx, i64)>| {
        deathrattle(1, |b: &mut Board, m| {
            b.know(m, dying);
            if let Some((c, owner)) = other {
                let g = b.put(owner, Zone::Graveyard, CardType::Minion);
                b.know(g, c);
            }
        })
        .0
    };
    assert!(run(stalagg, None));
    assert!(!run(stalagg, Some((feugen, OPP))));
    assert!(!run(feugen, Some((stalagg, OPP))));
    assert!(run(stalagg, Some((stalagg, OPP))), "同一半不算");
    assert!(run(stalagg, Some((feugen, ME))), "我方坟场的不算");
}

/// :632-639 丛林之魂、先祖之魂附在它身上各加一个，可以与自带的叠加。
#[test]
fn soul_enchantments_add_one_each() {
    let attach = |b: &mut Board, card: CardIdx, to: u32| {
        let e = b.put(OPP, Zone::Play, CardType::Enchantment);
        b.know(e, card);
        b.set(e, GameTag::Attached, i64::from(to));
    };
    let (soul, spirit) = (cards::EX1_158e, cards::CS2_038e);
    assert!(!deathrattle(1, |b, m| attach(b, soul, m)).0);
    assert!(!deathrattle(1, |b, m| attach(b, spirit, m)).0);
    assert!(
        deathrattle(1, |b, _| attach(b, soul, OPP_HERO)).0,
        "附在别人身上"
    );
    let both = |b: &mut Board, m| {
        attach(b, soul, m);
        attach(b, spirit, m);
    };
    assert!(!deathrattle(2, both).0);
    assert!(deathrattle(3, both).0);
    let with_rats = |b: &mut Board, m| {
        b.know(m, cards::CFM_316);
        attach(b, soul, m);
    };
    assert!(!deathrattle(3, with_rats).0);
    assert!(deathrattle(4, with_rats).0);
}

/// :941-975 清算：同一随从对同一目标在一个区块里的伤害累计；换目标、换区块（:927）重新算。
#[test]
fn reckoning_adds_up_damage_within_a_block() {
    let mut b = Board::new();
    let (m, n, d, e) = (b.minion(ME), b.minion(ME), b.minion(OPP), b.minion(OPP));
    assert_eq!(b.damage(m, d, 2), None);
    assert_eq!(b.damage(m, e, 2), None, "另一个目标");
    assert_eq!(b.damage(n, d, 2), None, "另一个随从");
    b.secrets.new_block();
    assert_eq!(b.damage(m, d, 2), None, "新区块从头算");
    let c = b.damage(m, d, 1);
    assert_eq!(c, Some(SecretCheck::Reckoning { dealer: m }));
    assert!(!b.excluded(S::Reckoning), "推迟到区块结束");
    b.secrets.new_block(); // 检查用的是当时的累计值，不受清零影响
    b.check(c);
    assert!(b.excluded(S::Reckoning));
}

/// 变形过的奥秘离场晚一步移除（Game.swift:4211-4236）；移除时同样做同名排除。
#[test]
fn transformed_secrets_are_removed_by_the_check() {
    let mut b = Board::new();
    b.hang(60, TagClass::Paladin);
    b.know(60, cards::EX1_136);
    b.check(Some(SecretCheck::RemoveTransformed(60)));
    assert_eq!(b.candidates(60), None);
    assert!(b.excluded(S::Redemption));
    let before = b.secrets.clone();
    b.check(Some(SecretCheck::RemoveTransformed(60)));
    b.check(Some(SecretCheck::RemoveTransformed(9999)));
    assert_eq!(b.secrets, before);
}

/// :750-782 三个「回合开始」水位各自只放行一次，互不影响；对手随从那一支要等到随从的标签才算用掉。
#[test]
fn start_of_turn_checks_run_once_per_turn() {
    let mut b = Board::new();
    b.opponent_turn(OPP_HERO);
    assert!(b.excluded(S::Perjury) && !b.excluded(S::CompetitiveSpirit));
    let m = b.minion(OPP);
    b.minion(OPP);
    b.minion(ME);
    b.opponent_turn(m);
    // 同一回合：第一支已经用掉，随从那一支还没用
    assert!(!b.excluded(S::SummoningWard) && !b.excluded(S::FlamesOfInfinity));
    assert!(b.excluded(S::CompetitiveSpirit) && b.excluded(S::OpenTheCages));
    b.turn += 1;
    b.opponent_turn(m);
    assert!(b.excluded(S::SummoningWard) && b.excluded(S::FlamesOfInfinity));

    // 同一回合里对手后来凑够两个随从，也不再查
    let mut b = Board::new();
    let m = b.minion(OPP);
    b.opponent_turn(m);
    b.minion(OPP);
    b.opponent_turn(m);
    assert!(!b.excluded(S::OpenTheCages));
    b.turn += 1;
    b.opponent_turn(m);
    assert!(b.excluded(S::OpenTheCages));
}

/// :810-840 欢乐作弊施放的法术：提前返回，前面攒下的排除也一起丢掉（照抄），存下的排除却已经清了。
#[test]
fn sparkjoy_cheat_drops_everything() {
    let run = |parent: Option<CardIdx>| {
        let mut b = Board::new();
        let c = b.put(ME, Zone::Play, CardType::Spell);
        b.set(c, GameTag::NumTurnsInHand, 1);
        b.set(2, GameTag::NumCardsPlayedThisTurn, 3);
        b.entity(c, |s, ctx, e| s.card_played(ctx, e, parent));
        b.all_excluded()
    };
    assert!(run(Some(cards::YOP_016)).is_empty());
    let normal = run(Some(YETI));
    assert!(normal.contains(&S::MotionDenied) && normal.contains(&S::AzeriteVein));
    assert!(normal.contains(&S::Counterspell));
}

/// 没有活跃奥秘时：多数处理函数直接返回、不留状态；失去护甲、受伤、伤害累计照记（没有那道闸门）。
#[test]
fn only_some_handlers_remember_things_without_active_secrets() {
    let mut b = Board::empty();
    let (m, d) = (b.minion(ME), b.minion(OPP));
    let c = b.put(OPP, Zone::Hand, CardType::Minion);
    b.set(2, GameTag::NumCardsPlayedThisTurn, 5);
    b.attack(m, d);
    b.entity(m, Secrets::minion_played);
    b.play(CardType::Spell);
    b.run(Secrets::card_drawn);
    b.run(Secrets::hero_power);
    assert_eq!(b.opponent_minion_dies(d), None);
    b.entity(d, Secrets::turns_in_play_change);
    b.entity(c, Secrets::revealed_as_minion);
    b.run(|s, ctx| s.player_mana_remaining(ctx, 0));
    b.run(|s, ctx| s.player_turn_ended(ctx, 0));
    assert_eq!(b.secrets, Secrets::default());

    // 受伤 / 掉护甲发生在挂奥秘之前，仍然说明这一回合受过伤
    for hurt in [hit_opponent_hero as Step, |b| {
        b.entity(OPP_HERO, |s, ctx, e| s.lost_armor(ctx, e, 3))
    }] {
        let mut b = Board::empty();
        hurt(&mut b);
        assert_ne!(b.secrets, Secrets::default());
        b.hang(MAGE, TagClass::Mage);
        b.opponent_turn(OPP_HERO);
        assert!(!b.excluded(S::RiggedFaireGame));
    }
    // 加护甲、别人掉护甲不算
    for (who, n) in [(OPP_HERO, 0), (OPP_HERO, -3), (MY_HERO, 3)] {
        let mut b = Board::empty();
        b.entity(who, |s, ctx, e| s.lost_armor(ctx, e, n));
        assert_eq!(b.secrets, Secrets::default());
    }
}

/// :74-84 `reset()` 清得不全，三项留着（照抄）；其余全清。
#[test]
fn reset_leaves_three_things_behind() {
    let mut b = Board::new();
    b.put(OPP, Zone::Hand, CardType::Minion);
    let m = b.play_minion(); // 存下排除、记住随从
    let d = b.minion(OPP);
    b.minion(OPP);
    assert_eq!(b.damage(m, d, 2), None); // 伤害累计
    let c = b.damage(m, OPP_HERO, 1);
    b.check(c);
    let pending = b.opponent_minion_dies(d);
    b.opponent_turn(OPP_HERO);
    b.run(|s, _| s.reset());
    assert!(b.secrets.active().is_empty());

    // 一、二：新挂的奥秘触发后，那个随从死亡仍会「恢复」上一轮存下的
    let mut x = b.clone();
    x.hang(MAGE, TagClass::Mage);
    x.hang(HUNTER, TagClass::Hunter);
    x.run(|s, ctx| s.toggle(ctx, cards::MAW_006));
    assert!(x.excluded(S::Objection));
    x.trigger(HUNTER, cards::EX1_609);
    x.entity(m, Secrets::player_minion_death);
    assert!(!x.excluded(S::Objection));
    // 三：伤害累计接着算，2 + 1 = 3
    assert_eq!(
        b.clone().damage(m, d, 1),
        Some(SecretCheck::Reckoning { dealer: m })
    );

    // 清掉的：水位（同一回合再来一次照样排除）、复仇等待（能重新排队）、受伤回合、对手手牌记录
    let mut y = b.clone();
    for (id, class) in [
        (HUNTER, TagClass::Hunter),
        (MAGE, TagClass::Mage),
        (ROGUE, TagClass::Rogue),
    ] {
        y.hang(id, class);
    }
    y.opponent_turn(OPP_HERO);
    assert!(y.excluded(S::Perjury));
    assert!(y.excluded(S::RiggedFaireGame), "受伤回合清了");
    let d = y.minion(OPP);
    assert!(pending.is_some() && y.opponent_minion_dies(d).is_some());
}

// ---- S6：`getSecretList()` ----

/// 一局的奥秘列表。`FT_WILD` 天梯，除非另设。
struct List {
    b: Board,
    game_type: &'static str,
    format: &'static str,
    pools: Option<SecretPools>,
    legal: Option<BTreeSet<CardIdx>>,
}

impl List {
    fn new() -> Self {
        Self {
            b: Board::empty(),
            game_type: "GT_RANKED",
            format: "FT_WILD",
            pools: None,
            legal: None,
        }
    }

    /// 对手挂的奥秘；`created` 是被造出来的，由 `creator` 造、由 `drawer` 抽。
    fn secret(&mut self, id: u32, class: TagClass, created: bool) -> &mut Entity {
        self.b.hang(id, class);
        let e = self.b.entities.get_mut(id).unwrap();
        e.info.created = created;
        e
    }

    /// 一张亮明过的牌。
    fn card(&mut self, id: u32, owner: i64, card: CardIdx) -> &mut Entity {
        self.b.put_as(id, owner, Zone::Graveyard, CardType::Spell);
        self.b.know(id, card);
        self.b.entities.get_mut(id).unwrap()
    }

    fn made_by(&mut self, id: u32, class: TagClass, creator: Option<u32>, drawer: Option<u32>) {
        let e = self.secret(id, class, true);
        if let Some(c) = creator {
            e.set_tag(GameTag::Creator, i64::from(c));
        }
        e.info.drawer_id = drawer;
    }

    fn rows(&self) -> BTreeMap<CardIdx, u32> {
        let revealed = |owner| -> Vec<&Entity> {
            self.b
                .entities
                .iter()
                .filter(|e| e.is_controlled_by(owner) && (e.has_card_id()))
                .collect()
        };
        let input = ListInput {
            entities: &self.b.entities,
            player_id: ME,
            game_type: self.game_type,
            format: self.format,
            player_revealed: revealed(ME),
            opponent_revealed: revealed(OPP),
            pools: self.pools.as_ref(),
            legal: self.legal.as_ref(),
        };
        let rows = secret_list(&self.b.secrets, &input);
        assert!(rows.is_sorted_by(|a, b| a.0 < b.0), "按 id 升序、不重复");
        rows.into_iter().collect()
    }

    /// 列出的种类（不看张数）。
    fn kinds(&self) -> BTreeSet<S> {
        self.rows()
            .keys()
            .map(|&c| S::from_card(c).unwrap())
            .collect()
    }

    fn all_legal(&mut self) {
        self.legal = Some(
            S::all()
                .iter()
                .flat_map(|s| s.ids().iter().copied())
                .collect(),
        );
    }
}

fn kinds(set: &[S]) -> BTreeSet<S> {
    set.iter().copied().collect()
}

fn class_kinds(c: TagClass) -> BTreeSet<S> {
    SecretSet::of_class(c).iter().collect()
}

/// 标准与狂野：可用范围（:139-155）与列哪一版 id（`MultiIdCard.swift:57-70`）都跟赛制走。
#[test]
fn formats_pick_the_pool_and_the_version() {
    let mut l = List::new();
    l.secret(MAGE, TagClass::Mage, false);
    // 狂野：全部 23 种，取首个非原版的 id
    let wild = l.rows();
    assert_eq!(l.kinds(), class_kinds(TagClass::Mage));
    assert!(wild.contains_key(&cards::EX1_287) && wild.values().all(|&n| n == 1));
    // 标准：只剩有标准版的，列标准版的 id。照抄旧版：`wildSets` 漏了经典系列（`expert1`）与核心占位系列，
    // 所以寒冰屏障、蒸发这些早就退环境的也在内（期望取自 `CardDefs.xml` 与 `CardSet.swift:93`）。
    l.format = "FT_STANDARD";
    #[rustfmt::skip]
    let want = [
        cards::EX1_287, cards::CORE_LOOT_101, cards::CORE_ICC_082, cards::EX1_289, cards::EX1_295, cards::EX1_294,
        cards::CORE_BAR_812, cards::tt_010, cards::EX1_594, cards::END_024, cards::JAIL_315,
    ];
    let standard: BTreeSet<CardIdx> = l.rows().into_keys().collect();
    assert_eq!(standard, BTreeSet::from(want));
    // 经典：范围同狂野，列原版 id；没有原版的列首个
    l.format = "FT_CLASSIC";
    let classic = l.rows();
    assert!(classic.contains_key(&cards::VAN_EX1_287) && classic.contains_key(&cards::FP1_018));
    assert_eq!(classic.len(), 23);
    // 没有奥秘就什么都不列
    assert!(List::new().rows().is_empty());
}

/// 排除过的不列；两个奥秘都可能是的计 2（:213-220）。
#[test]
fn candidates_are_counted_across_secrets() {
    let mut l = List::new();
    l.secret(MAGE, TagClass::Mage, false);
    l.b.play(CardType::Spell); // 排除法术反制等四种
    l.secret(60, TagClass::Mage, false);
    let rows = l.rows();
    assert_eq!(rows[&cards::EX1_287], 1, "只有后挂的可能是");
    assert_eq!(rows[&cards::EX1_295], 2);
    // 四职业以外的不列
    l.secret(61, TagClass::Priest, false);
    assert_eq!(l.rows(), rows);
}

/// 套牌里带的与造出来的两路按 id 合并（:176 `concatCardList`）。
#[test]
fn deck_and_created_rows_merge() {
    let mut l = List::new();
    l.secret(MAGE, TagClass::Mage, false);
    l.secret(60, TagClass::Mage, true);
    let rows = l.rows();
    assert_eq!(rows.len(), 23);
    assert!(rows.values().all(|&n| n == 2));
}

/// :178-211 同名至多两张：开局套牌（id < 68）里的两张都见过、又不可能是造出来的，张数归 0，行还在。
#[test]
fn two_copies_seen_make_the_count_zero() {
    let seen = |l: &mut List, id: u32, card: CardIdx| {
        l.card(id, OPP, card).set_tag(GameTag::Secret, 1);
    };
    let base = || {
        let mut l = List::new();
        l.secret(MAGE, TagClass::Mage, false);
        seen(&mut l, 20, cards::EX1_287);
        l
    };
    let count = |l: &List| l.rows()[&cards::EX1_287];
    let mut l = base();
    assert_eq!(count(&l), 1);
    seen(&mut l, 21, cards::CORE_EX1_287); // 另一版也算同名
    assert_eq!(count(&l), 0);
    assert_eq!(l.rows()[&cards::EX1_295], 1, "别的不受影响");

    // 有上限的四种对局之外不管
    for (game_type, want) in [
        ("GT_CASUAL", 0),
        ("GT_VS_FRIEND", 0),
        ("GT_VS_AI", 0),
        ("GT_ARENA", 1),
        ("GT_TAVERNBRAWL", 1),
    ] {
        l.game_type = game_type;
        assert_eq!(count(&l), want, "{game_type}");
    }
    l.game_type = "GT_RANKED";
    // 场上还有造出来的奥秘可能是它：不敢断言
    let mut with_created = base();
    seen(&mut with_created, 21, cards::EX1_287);
    with_created.secret(60, TagClass::Mage, true);
    assert_eq!(count(&with_created), 2);

    // 不算数的第二张：id ≥ 68、造出来的、我方的、没有奥秘标签的
    let mut l = base();
    seen(&mut l, 68, cards::EX1_287);
    assert_eq!(count(&l), 1);
    seen(&mut l, 67, cards::EX1_287);
    assert_eq!(count(&l), 0);
    let mut l = base();
    seen(&mut l, 21, cards::EX1_287);
    l.b.entities.get_mut(21).unwrap().info.created = true;
    assert_eq!(count(&l), 1);
    let mut l = base();
    l.card(21, OPP, cards::EX1_287);
    assert_eq!(count(&l), 1);
    let mut l = base();
    l.card(21, ME, cards::EX1_287).set_tag(GameTag::Secret, 1);
    assert_eq!(count(&l), 1);
}

/// 套牌里的奥秘由导师抽出：只留那些派系的（:312-358）。
#[test]
fn a_tutor_narrows_by_spell_school() {
    let mut l = List::new();
    l.card(30, OPP, cards::TOY_376); // 水彩美术家：冰霜
    l.secret(MAGE, TagClass::Mage, false).info.drawer_id = Some(30);
    let frost = kinds(&[S::FrozenClone, S::IceBarrier, S::IceBlock, S::OasisAlly]);
    assert_eq!(l.kinds(), frost);
    // 抽它的牌没亮明、或不是导师：不收窄
    l.b.entities.get_mut(30).unwrap().card = EntityCardRef::None;
    assert_eq!(l.kinds(), class_kinds(TagClass::Mage));
    l.b.know(30, YETI);
    assert_eq!(l.kinds(), class_kinds(TagClass::Mage));
    // 抽它的牌是我方的：不认
    l.b.know(30, cards::TOY_376);
    l.b.set(30, GameTag::Controller, ME);
    assert_eq!(l.kinds(), class_kinds(TagClass::Mage));
}

/// 生成器 × 导师的四种组合（:262-277）。生成器要看合法性，所以给了合法卡表。
#[test]
fn created_secrets_narrow_by_generator_and_tutor() {
    let run = |generator: Option<CardIdx>, tutor: Option<CardIdx>| {
        let mut l = List::new();
        l.all_legal();
        for (id, c) in [(30, generator), (31, tutor)] {
            if let Some(c) = c {
                l.card(id, OPP, c);
            }
        }
        l.made_by(
            MAGE,
            TagClass::Mage,
            generator.map(|_| 30),
            tutor.map(|_| 31),
        );
        l.kinds()
    };
    let fire = kinds(&[
        S::Effigy,
        S::ExplosiveRunes,
        S::Vaporize,
        S::FlameWard,
        S::FlamesOfInfinity,
    ]);
    let arcane_past = kinds(&[
        S::Duplicate,
        S::ManaBind,
        S::PotionOfPolymorph,
        S::SplittingImage,
        S::NetherwindPortal,
    ]);
    assert_eq!(run(None, None), class_kinds(TagClass::Mage));
    assert_eq!(run(Some(cards::GDB_301), None), fire); // 超新星：火焰
    assert_eq!(run(None, Some(cards::GDB_302)), fire); // 炽热吸积：火焰
    assert_eq!(run(Some(cards::TIME_857), None), arcane_past); // 操控时间
    assert!(run(Some(cards::TIME_857), Some(cards::GDB_302)).is_empty());
    let both = run(Some(cards::DMF_105), Some(cards::GDB_302)); // 套圈圈：法师奥秘
    assert_eq!(both, fire);
    // 不是生成器的创造者不收窄
    assert_eq!(run(Some(YETI), None), class_kinds(TagClass::Mage));
}

/// 没有合法卡表时同旧版离线：要看合法性的生成器一张都造不出；不看的照常。
#[test]
fn without_a_legality_table_generators_offer_nothing() {
    let run = |generator, legal: Option<BTreeSet<CardIdx>>| {
        let mut l = List::new();
        l.legal = legal;
        l.card(30, OPP, generator);
        l.made_by(MAGE, TagClass::Mage, Some(30), None);
        l.kinds()
    };
    assert!(run(cards::DMF_105, None).is_empty());
    assert!(run(cards::DMF_105, Some(BTreeSet::new())).is_empty());
    let only = Some(BTreeSet::from([cards::CORE_EX1_287]));
    assert_eq!(run(cards::DMF_105, only), kinds(&[S::Counterspell]));
    assert_eq!(run(cards::TIME_857, None).len(), 5);
}

/// 无面谜题的三支（:234-246）。
#[test]
fn faceless_enigma_has_three_branches() {
    let (ice_block, vaporize) = (cards::EX1_295, cards::EX1_594);
    let run = |owner: i64, stored: &[CardIdx], secrets: &[u32]| {
        let mut l = List::new();
        let e = l.card(30, owner, cards::TIME_860);
        e.info.stored_cards = stored
            .iter()
            .map(|&c| StoredCard::Card(EntityCardRef::Known(c)))
            .collect();
        for &id in secrets {
            l.made_by(id, TagClass::Mage, Some(30), None);
        }
        l.rows()
    };
    // 没存：不收窄
    assert_eq!(run(OPP, &[], &[60]).len(), 23);
    assert_eq!(run(ME, &[], &[60]).len(), 23);
    // 我方打的：对手得到的就是存下的之一
    let mine = run(ME, &[ice_block, vaporize], &[60]);
    assert_eq!(mine, BTreeMap::from([(ice_block, 1), (vaporize, 1)]));
    // 对手打的：除去最后存的那张（已经给了我方）
    let theirs = run(OPP, &[ice_block, vaporize], &[60]);
    assert_eq!(theirs.len(), 22);
    assert!(theirs.contains_key(&ice_block) && !theirs.contains_key(&vaporize));
    // 照抄：摘掉的只对代表 id 有效，别的版本摘不掉
    assert_eq!(run(OPP, &[cards::VAN_EX1_594], &[60]).len(), 23);
}

/// 照抄：无面谜题摘掉的那张一直生效，同一次计算里后面的奥秘也少了它（:224、:244 的 `availableSecrets`）。
#[test]
fn faceless_enigma_removal_leaks_into_later_secrets() {
    let run = |first_is_enigma: bool| {
        let mut l = List::new();
        l.card(30, OPP, cards::TIME_860).info.stored_cards =
            vec![StoredCard::Card(EntityCardRef::Known(cards::EX1_594))];
        let (a, b) = if first_is_enigma {
            (Some(30), None)
        } else {
            (None, Some(30))
        };
        l.made_by(60, TagClass::Mage, a, None);
        l.made_by(61, TagClass::Mage, b, None);
        l.rows().get(&cards::EX1_594).copied()
    };
    assert_eq!(run(true), None, "后挂的也少了");
    assert_eq!(run(false), Some(1), "先挂的不受影响");
}

/// 源生之石（:247-259、:374-421）：先看奥秘之前最近的发现选项，没有就从施放前亮出的复制品反查。
#[test]
fn origin_stone_traces_the_discover_two_ways() {
    let fire = 5; // 法师的火焰奥秘
    let base = || {
        let mut l = List::new();
        l.all_legal();
        l.card(30, OPP, cards::TLC_460t);
        l.card(31, OPP, cards::GDB_301); // 超新星：火焰
        l.card(32, OPP, cards::TIME_857); // 操控时间：过去的奥术
        l.made_by(90, TagClass::Mage, Some(30), None);
        l
    };
    let option = |l: &mut List, id: u32, creator: i64| {
        let e = l.card(id, OPP, YETI);
        e.set_tag(GameTag::WasDiscoverOption, 1);
        e.set_tag(GameTag::Creator, creator);
    };
    // 找不到来源：不收窄
    assert_eq!(base().kinds().len(), 23);
    // 一：选项的创造者；取奥秘之前 id 最大的那个
    let mut l = base();
    option(&mut l, 80, 31);
    assert_eq!(l.kinds().len(), fire);
    let newest = l.kinds();
    option(&mut l, 79, 32);
    assert_eq!(l.kinds(), newest, "更早的一次发现不算");
    option(&mut l, 91, 32);
    assert_eq!(l.kinds(), newest, "奥秘之后的不算");
    let mut l = base();
    option(&mut l, 80, 0);
    assert_eq!(l.kinds().len(), 23, "没有创造者的不算");
    // 二：施放前亮出的复制品 → 它的原件 → 原件的创造者
    let copied = |zone| {
        let mut l = base();
        l.card(70, OPP, YETI).set_tag(GameTag::Creator, 31);
        l.card(81, OPP, YETI)
            .set_tag(GameTag::CopiedFromEntityId, 70);
        l.b.to(81, zone);
        l
    };
    assert_eq!(copied(Zone::Setaside).kinds().len(), fire);
    assert_eq!(copied(Zone::Play).kinds().len(), 23, "不在搁置区的不算");
    // 有选项时不看复制品
    let mut l = copied(Zone::Setaside);
    option(&mut l, 60, 32);
    assert_eq!(
        l.kinds(),
        kinds(&[
            S::Duplicate,
            S::ManaBind,
            S::PotionOfPolymorph,
            S::SplittingImage,
            S::NetherwindPortal,
        ])
    );
    // 来源不是生成器：不收窄
    let mut l = base();
    l.card(33, OPP, YETI);
    option(&mut l, 80, 33);
    assert_eq!(l.kinds().len(), 23);
}

/// 竞技场（:280-331）：有创建者表按表收窄，没有表、创建者不在表里、没亮明的退回可用范围。
#[test]
fn arena_uses_the_created_by_table() {
    let (block, barrier, vaporize) = (cards::EX1_295, cards::EX1_289, cards::EX1_594);
    let available = BTreeSet::from([block, barrier, vaporize]);
    let run = |with_table: bool, creator: Option<CardIdx>, tutor: bool, created: bool| {
        let mut l = List::new();
        l.game_type = "GT_ARENA";
        let table = BTreeMap::from([(YETI, BTreeSet::from([block, cards::EX1_287]))]);
        l.pools = Some(SecretPools {
            by_type: Some(BTreeMap::from([
                ("GT_ARENA".to_owned(), available.clone()),
                ("FT_WILD".to_owned(), BTreeSet::new()),
            ])),
            // 照抄旧版：这张表的键是小写的
            created_by_creator: with_table
                .then(|| BTreeMap::from([("gt_arena".to_owned(), table)])),
        });
        if let Some(c) = creator {
            l.card(30, OPP, c);
        }
        l.card(31, OPP, cards::GDB_302); // 火焰导师
        l.made_by(60, TagClass::Mage, Some(30), tutor.then_some(31));
        l.b.entities.get_mut(60).unwrap().info.created = created;
        l.kinds()
    };
    let all = kinds(&[S::IceBlock, S::IceBarrier, S::Vaporize]);
    // 套牌里带的、没有表、创建者不在表里、没亮明：可用范围
    assert_eq!(run(true, Some(YETI), false, false), all);
    assert_eq!(run(false, Some(YETI), false, true), all);
    assert_eq!(run(true, Some(cards::DMF_105), false, true), all);
    assert_eq!(run(true, None, false, true), all);
    // 按表
    assert_eq!(
        run(true, Some(YETI), false, true),
        kinds(&[S::IceBlock, S::Counterspell])
    );
    // 再按导师
    assert_eq!(run(false, None, true, true), kinds(&[S::Vaporize]));
    assert!(run(true, Some(YETI), true, true).is_empty());
}

/// 联网池按对局类型、赛制的次序查（:139-147）；`createdBy` 只给竞技场用（:157-160）。
#[test]
fn remote_pools_are_looked_up_by_game_type_then_format() {
    let pool = |keys: &[(&str, CardIdx)]| {
        Some(SecretPools {
            by_type: Some(
                keys.iter()
                    .map(|&(k, c)| (k.to_owned(), BTreeSet::from([c])))
                    .collect(),
            ),
            created_by_creator: Some(BTreeMap::from([(
                "gt_ranked".to_owned(),
                BTreeMap::from([(YETI, BTreeSet::new())]),
            )])),
        })
    };
    let mut l = List::new();
    l.card(30, OPP, YETI);
    l.made_by(60, TagClass::Mage, Some(30), None);
    l.pools = pool(&[("GT_RANKED", cards::EX1_295), ("FT_WILD", cards::EX1_289)]);
    assert_eq!(l.kinds(), kinds(&[S::IceBlock]));
    l.pools = pool(&[("FT_WILD", cards::EX1_289)]);
    assert_eq!(l.kinds(), kinds(&[S::IceBarrier]));
    l.pools = pool(&[("FT_STANDARD", cards::EX1_289)]);
    assert_eq!(l.kinds().len(), 23, "都没有就按卡库推");
}

/// 竞技场两种类型都算；没有远程数据时竞技场的可用范围按赛制推，且不看生成器。
#[test]
fn arena_without_remote_data_falls_back_to_the_format() {
    for game_type in ["GT_ARENA", "GT_UNDERGROUND_ARENA"] {
        let mut l = List::new();
        l.game_type = game_type;
        l.all_legal();
        l.card(30, OPP, cards::GDB_301);
        l.made_by(60, TagClass::Mage, Some(30), None);
        assert_eq!(l.kinds().len(), 23, "{game_type}");
    }
}
