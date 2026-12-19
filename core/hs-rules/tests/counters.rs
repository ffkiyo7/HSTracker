//! T3-03 计数器的逻辑测试（C5、C6）。
//!
//! 对账照不到的地方在这里补：24 种在 78 局与盲测里都没累计过的、4 种语料很薄的（C5），25 种累计过但从没
//! 显示过的（C6）。期望值全部由旧版 Swift 推出，括号里是 `CounterSystem/Counters/<类名>.swift` 的行号；
//! 文末「不照抄」一节例外，按卡面推。
//! 这些局面没有真实对局佐证。
//!
//! 每一步都同时喂两份状态：一份按订阅分发，一份对 66 种全部广播（旧版做法），两份必须始终相等（C7）。

use std::collections::BTreeSet;
use std::sync::LazyLock;

use hs_carddb::{CardClass, CardIdx, CardType, SpellSchool, cards};
use hs_model::{Entity, EntityArena, EntityCardRef, GameTag, GuessedCardState, Side, Zone};
use hs_rules::counters::{
    BlockRef, CounterId as C, CounterView, Counters, TagEvent, ViewInput, text, wants,
};

const ME: i64 = 1;
const OPP: i64 = 2;
/// 没有种族、没有法术派系的白板随从（冰风雪人）。
const YETI: CardIdx = cards::CS2_182;

/// 合法卡表：全部关联卡（外加潜行者的发掘奖励）都合法，显示与否只看职业。
static ALL_LEGAL: LazyLock<BTreeSet<CardIdx>> = LazyLock::new(|| {
    C::ALL
        .iter()
        .flat_map(|c| c.spec().related.iter().copied())
        .chain([cards::WW_001t23])
        .collect()
});

struct Game {
    entities: EntityArena,
    counters: Counters,
    broadcast: Counters,
    /// 当前区块：`(id, 类型, 卡)`。
    block: Option<(u32, &'static str, EntityCardRef)>,
    blocks: u32,
    next_id: u32,
    mulligan_done: bool,
    turn: i64,
    /// 轮到谁。
    current: i64,
    known: Vec<CardIdx>,
    opponent_class: Option<CardClass>,
    opponent_deck_copied: bool,
}

impl Game {
    fn new() -> Self {
        Self {
            entities: EntityArena::default(),
            counters: Counters::default(),
            broadcast: Counters::default(),
            block: None,
            blocks: 0,
            next_id: 10,
            mulligan_done: true,
            turn: 3,
            current: ME,
            known: Vec::new(),
            opponent_class: None,
            opponent_deck_copied: false,
        }
    }

    /// 我方套牌里（或已知在手上）有这些牌。
    fn knowing(mut self, cards: &[CardIdx]) -> Self {
        self.known.extend(cards);
        self
    }

    fn against(mut self, class: CardClass) -> Self {
        self.opponent_class = Some(class);
        self
    }

    /// 摆一个实体，不产生事件。
    fn put(&mut self, card: CardIdx, owner: i64, zone: Zone) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let mut e = Entity::new(id);
        e.card = EntityCardRef::Known(card);
        let c = hs_carddb::db().card(card);
        e.set_tag(GameTag::Controller, owner);
        e.set_tag(GameTag::Zone, i64::from(zone.to_u32()));
        e.set_tag(GameTag::Cardtype, i64::from(c.card_type().to_u32()));
        self.entities.insert(e);
        id
    }

    fn set(&mut self, id: u32, tag: GameTag, value: i64) {
        self.entities.get_mut(id).unwrap().set_tag(tag, value);
    }

    /// 一条标签变化：先落到实体上，再送给计数器，同引擎的次序。
    fn tag(&mut self, id: u32, tag: GameTag, value: i64) {
        let prev = self.entities.get(id).unwrap().tag(tag);
        self.set(id, tag, value);
        let entity = self.entities.get(id).unwrap();
        let ev = TagEvent {
            entities: &self.entities,
            player_id: ME,
            opponent_id: OPP,
            entity,
            tag,
            value,
            prev,
            block: self.block.as_ref().map(|(id, kind, card)| BlockRef {
                id: *id,
                block_type: Some(kind),
                card,
            }),
            mulligan_done: self.mulligan_done,
            turn: self.turn,
            is_current: [self.current == ME, self.current == OPP],
        };
        if wants(tag, entity) {
            self.counters.on_tag(&ev);
        }
        for c in C::ALL {
            self.broadcast.on_tag_unfiltered(c, &ev);
        }
        assert_eq!(self.counters, self.broadcast, "按订阅分发漏了 {tag:?}");
    }

    fn zone(&mut self, id: u32, zone: Zone) {
        self.tag(id, GameTag::Zone, i64::from(zone.to_u32()));
    }

    fn start(&mut self, kind: &'static str, card: CardIdx) {
        self.blocks += 1;
        self.block = Some((self.blocks, kind, EntityCardRef::Known(card)));
    }

    fn end(&mut self) {
        self.block = None;
    }

    /// 从手牌打出（PLAY 块里进战场）。
    fn play(&mut self, card: CardIdx, owner: i64) -> u32 {
        let id = self.put(card, owner, Zone::Hand);
        self.start("PLAY", card);
        self.zone(id, Zone::Play);
        self.end();
        id
    }

    /// 块外直接进战场（附魔、召唤）。
    fn summon(&mut self, card: CardIdx, owner: i64) -> u32 {
        let id = self.put(card, owner, Zone::Setaside);
        self.zone(id, Zone::Play);
        id
    }

    /// 抽象的玩家实体，带玩家级标签。
    fn player_entity(&mut self, owner: i64) -> u32 {
        let id = self.put(YETI, owner, Zone::Play);
        self.entities.get_mut(id).unwrap().card = EntityCardRef::None;
        self.set(id, GameTag::Cardtype, i64::from(CardType::Player.to_u32()));
        id
    }

    /// 直接给某一方的玩家实体写一个标签。
    fn player_tag(&mut self, owner: i64, tag: GameTag, value: i64) {
        let id = self.player_entity(owner);
        self.tag(id, tag, value);
    }

    fn view(&self, c: C, side: Side) -> CounterView {
        self.view_with(c, side, Some(&ALL_LEGAL))
    }

    fn view_with(&self, c: C, side: Side, legal: Option<&BTreeSet<CardIdx>>) -> CounterView {
        let generated = self
            .entities
            .iter()
            .filter(|e| e.info.created && e.is_controlled_by(OPP))
            .filter_map(|e| {
                let maker = self.entities.get_i64(e.creator_id())?;
                Some((&e.card, maker.card.known()?))
            })
            .collect();
        let hero = |owner| {
            self.entities
                .iter()
                .find(|e| e.is_hero() && e.is_controlled_by(owner) && e.is_in_zone(Zone::Play))
                .map_or(EntityCardRef::None, |e| e.card.clone())
        };
        let input = ViewInput {
            is_traditional: true,
            known: self.known.iter().copied().collect(),
            legal,
            classes: [None, self.opponent_class],
            heroes: [hero(ME), hero(OPP)],
            opponent_deck_copied: self.opponent_deck_copied,
            opponent_generated: generated,
        };
        self.counters.view(c, side, &input)
    }

    #[track_caller]
    fn expect(&self, c: C, side: Side, visible: bool, value: &str, sort: i64, list: &[CardIdx]) {
        let v = self.view(c, side);
        let got: Vec<CardIdx> = v.cards.iter().filter_map(EntityCardRef::known).collect();
        assert_eq!(
            (
                v.visible,
                text::render(&v.value).as_str(),
                v.sort_value,
                &got[..]
            ),
            (visible, value, sort, list),
            "{c:?} {side:?}"
        );
    }

    /// 我方。
    #[track_caller]
    fn mine(&self, c: C, visible: bool, value: &str, sort: i64, list: &[CardIdx]) {
        self.expect(c, Side::Player, visible, value, sort, list);
    }

    /// 对手。
    #[track_caller]
    fn theirs(&self, c: C, visible: bool, value: &str, sort: i64, list: &[CardIdx]) {
        self.expect(c, Side::Opponent, visible, value, sort, list);
    }
}

// ---- C5：两份语料里都没累计过的 24 种 ----

#[test]
fn abyssal_curse() {
    let mut g = Game::new()
        .knowing(&[cards::TSC_956])
        .against(CardClass::Warlock);
    // 诅咒在对手手里 = 我方施加的（:64-66 反向控制者）；我方列已知的关联卡（:42-43）
    let curse = g.put(cards::TSC_955t, OPP, Zone::Hand);
    g.tag(curse, GameTag::TagScriptDataNum1, 3);
    g.mine(C::AbyssalCurse, true, "3", 3, &[cards::TSC_956]);
    // 不该计入：对手那份不动（控制者不对）
    g.theirs(C::AbyssalCurse, false, "0", 0, &[]);
    // 别的标签不看（:60）
    g.tag(curse, GameTag::TagScriptDataNum2, 9);
    g.mine(C::AbyssalCurse, true, "3", 3, &[cards::TSC_956]);
    // 我方手里的算对手的，固定列诅咒本身（:45）
    let curse = g.put(cards::TSC_955t, ME, Zone::Hand);
    g.tag(curse, GameTag::TagScriptDataNum1, 2);
    g.theirs(C::AbyssalCurse, true, "2", 2, &[cards::TSC_955t]);
}

#[test]
fn anachronos_turn() {
    let mut g = Game::new();
    let my_hero = g.put(cards::HERO_04, ME, Zone::Play);
    let their_hero = g.put(cards::HERO_08, OPP, Zone::Play);
    assert!(my_hero < their_hero);
    let mine = g.put(cards::CS2_189, ME, Zone::Play);
    let theirs = g.put(YETI, OPP, Zone::Play);
    let bystander = g.put(cards::CS2_231, OPP, Zone::Play);
    // 战吼块里附魔进场（:80-91），随后双方随从进除外区（:113-129）
    g.start("POWER", cards::RLK_919);
    let ench = g.summon(cards::RLK_919e, ME);
    g.zone(mine, Zone::Setaside);
    g.zone(theirs, Zone::Setaside);
    g.end();
    // 别的块里进除外区的不算（:114）
    g.start("POWER", YETI);
    g.zone(bystander, Zone::Setaside);
    g.end();
    // 对手英雄 + 对手随从，再我方英雄 + 我方随从（:60-70）；没有计数时也显示（:57）
    let list = [cards::HERO_08, YETI, cards::HERO_04, cards::CS2_189];
    g.mine(C::AnachronosTurn, true, "0 / 2", 0, &list);
    g.tag(ench, GameTag::TagScriptDataNum2, 1);
    g.mine(C::AnachronosTurn, true, "1 / 2", 1, &list);
    // 不该计入：附魔是我方的，对手那份不显示、不计数（:82、:108）
    let v = g.view(C::AnachronosTurn, Side::Opponent);
    assert!(!v.visible && !v.has_value && v.sort_value == 0);
    // 附魔离场：清空（:92-97）
    g.zone(ench, Zone::Graveyard);
    g.mine(C::AnachronosTurn, false, "1 / 2", 1, &[]);
}

#[test]
fn anachronos_second_enchantment_freezes_the_count() {
    let mut g = Game::new();
    let first = g.summon(cards::RLK_919e, ME);
    g.tag(first, GameTag::TagScriptDataNum2, 1);
    // 第二个进场：计数归零（:86），有两个时不再往下走（:101）
    let second = g.summon(cards::RLK_919e, ME);
    g.tag(second, GameTag::TagScriptDataNum2, 1);
    g.mine(C::AnachronosTurn, true, "0 / 2", 0, &[]);
}

#[test]
fn ashalon_ridge_guardian() {
    let mut g = Game::new();
    let dbf = |c| i64::from(hs_carddb::db().card(c).dbf_id().0);
    let token = g.put(cards::TLC_229t14e, ME, Zone::Play);
    g.tag(token, GameTag::TagScriptDataNum1, dbf(YETI));
    g.tag(token, GameTag::TagScriptDataNum2, dbf(cards::CS2_231));
    // 计数恒 0：has_value 为假，但照样显示、按先后列（:22-32、:34-46）
    g.mine(
        C::AshalonRidgeGuardian,
        true,
        "",
        0,
        &[YETI, cards::CS2_231],
    );
    assert!(!g.view(C::AshalonRidgeGuardian, Side::Player).has_value);
    // 不该计入：控制者不对；查不到的 dbfId（:43）；别的标签（:42）
    g.theirs(C::AshalonRidgeGuardian, false, "", 0, &[]);
    g.tag(token, GameTag::TagScriptDataNum1, 0);
    g.tag(token, GameTag::Damage, dbf(YETI));
    g.mine(
        C::AshalonRidgeGuardian,
        true,
        "",
        0,
        &[YETI, cards::CS2_231],
    );
}

#[test]
fn asteroid_extra_damage() {
    let mut g = Game::new();
    // :44-50 玩家实体的 3559 直接写入，:40-42 显示 2 + n
    g.player_tag(ME, GameTag::Gametag3559, 3);
    g.mine(
        C::AsteroidExtraDamage,
        true,
        "5 点伤害",
        3,
        &[cards::GDB_430],
    );
    // 不该计入：控制者不对
    g.theirs(C::AsteroidExtraDamage, false, "2 点伤害", 0, &[]);
    // 归 0 也照写，于是不再显示
    g.player_tag(ME, GameTag::Gametag3559, 0);
    g.mine(C::AsteroidExtraDamage, false, "2 点伤害", 0, &[]);
}

#[test]
fn astral_automaton() {
    let mut g = Game::new().against(CardClass::Priest);
    // :44-58 附魔进场一次加一；:29-30 我方有数就显示；:41 身材 n+1 / n+2
    g.summon(cards::TTN_401e, ME);
    g.summon(cards::TTN_401e, ME);
    g.mine(C::AstralAutomaton, true, "3/4", 2, &[cards::TTN_401]);
    g.theirs(C::AstralAutomaton, false, "1/2", 0, &[]);
    g.summon(cards::TTN_401e, OPP);
    g.theirs(C::AstralAutomaton, true, "2/3", 1, &[cards::TTN_401]);
    // 不该计入：附魔离场（:49）、随从本体进场（:51）
    let e = g.put(cards::TTN_401e, ME, Zone::Play);
    g.zone(e, Zone::Graveyard);
    g.summon(cards::TTN_401, ME);
    g.mine(C::AstralAutomaton, true, "3/4", 2, &[cards::TTN_401]);
    // 对手不可能带（职业不对）就不显示（:32）
    let g = g.against(CardClass::Mage);
    g.theirs(C::AstralAutomaton, false, "2/3", 1, &[cards::TTN_401]);
}

#[test]
fn captured_archmage() {
    let icon = cards::JAIL_974;
    let mut g = Game::new().knowing(&[icon]).against(CardClass::Mage);
    let a = g.put(icon, ME, Zone::Play);
    g.zone(a, Zone::Graveyard);
    g.mine(C::CapturedArchmage, true, "1", 1, &[icon]);
    g.theirs(C::CapturedArchmage, false, "0", 0, &[]);
    let b = g.put(icon, OPP, Zone::Play);
    g.zone(b, Zone::Graveyard);
    g.theirs(C::CapturedArchmage, true, "1", 1, &[icon]);
    // 不该计入：从手牌弃掉（:44）、换牌没结束（:39）、别的牌（:40）
    let c = g.put(icon, ME, Zone::Hand);
    g.zone(c, Zone::Graveyard);
    let d = g.put(YETI, ME, Zone::Play);
    g.zone(d, Zone::Graveyard);
    g.mulligan_done = false;
    let e = g.put(icon, ME, Zone::Play);
    g.zone(e, Zone::Graveyard);
    g.mine(C::CapturedArchmage, true, "1", 1, &[icon]);
}

#[test]
fn chaotic_tendril() {
    let icon = cards::YOG_514;
    let mut g = Game::new().against(CardClass::Mage);
    g.play(icon, ME);
    g.mine(C::ChaoticTendril, true, "2", 1, &[icon]); // :42 下一张施放几费的法术
    g.theirs(C::ChaoticTendril, false, "1", 0, &[]);
    // 不该计入：不在 PLAY 块里（:47）
    g.summon(icon, ME);
    g.mine(C::ChaoticTendril, true, "2", 1, &[icon]);
    for _ in 0..12 {
        g.play(icon, OPP);
    }
    g.theirs(C::ChaoticTendril, true, "10", 12, &[icon]); // :42 封顶 10
}

#[test]
fn cthun() {
    let icon = cards::OG_280;
    let mut g = Game::new().against(CardClass::Warlock);
    g.player_tag(OPP, GameTag::CthunAttackBuff, 4);
    g.player_tag(OPP, GameTag::CthunHealthBuff, 3);
    g.theirs(C::Cthun, true, "10/9", 7, &[icon]); // :42、:33
    // 不该计入：控制者不对
    g.mine(C::Cthun, false, "6/6", 0, &[]);
    // 0 不写（:47）
    g.player_tag(OPP, GameTag::CthunAttackBuff, 0);
    g.theirs(C::Cthun, true, "10/9", 7, &[icon]);
    // 攻血都不超过 2 时对手不显示（:33）；我方看带没带（:31）
    let mut g = Game::new().knowing(&[icon]).against(CardClass::Warlock);
    g.player_tag(OPP, GameTag::CthunHealthBuff, 2);
    g.theirs(C::Cthun, false, "6/8", 2, &[icon]);
    g.player_tag(ME, GameTag::CthunHealthBuff, 2);
    g.mine(C::Cthun, true, "6/8", 2, &[icon]);
}

#[test]
fn deathwing_discount() {
    let mut g = Game::new()
        .knowing(&[cards::CATA_497])
        .against(CardClass::Druid);
    // :65 减去附魔上的（负）数值
    let ench = g.put(cards::CATA_497e, ME, Zone::Play);
    g.tag(ench, GameTag::TagScriptDataNum1, -2);
    g.tag(ench, GameTag::TagScriptDataNum1, -3);
    g.mine(C::DeathwingDiscount, true, "5", 5, &[cards::CATA_497]);
    g.theirs(C::DeathwingDiscount, false, "0", 0, &[]);
    // 不该计入：0（:58）、别的标签（:54）
    g.tag(ench, GameTag::TagScriptDataNum1, 0);
    g.tag(ench, GameTag::TagScriptDataNum2, -9);
    g.mine(C::DeathwingDiscount, true, "5", 5, &[cards::CATA_497]);
    // 正数会减成负的：照样显示（:32 不等于 0），但 has_value 为假（NumericCounter.swift:40-42）
    let ench = g.put(cards::CATA_497e, OPP, Zone::Play);
    g.tag(ench, GameTag::TagScriptDataNum1, 1);
    let v = g.view(C::DeathwingDiscount, Side::Opponent);
    assert_eq!((v.visible, v.has_value, v.sort_value), (true, false, -1));
    assert_eq!(v.cards.len(), 2, "两张中立牌都合法");
}

#[test]
fn dive_the_golakka_depths_buff() {
    let icon = cards::TLC_426;
    let mut g = Game::new();
    let spell = g.put(icon, ME, Zone::Hand);
    g.tag(spell, GameTag::TagScriptDataNum1, 2);
    g.mine(C::DiveTheGolakkaDepthsBuff, true, "+2 / +2", 4, &[icon]); // :33、:44-45
    g.theirs(C::DiveTheGolakkaDepthsBuff, false, "+0 / +0", 0, &[]);
    // 不该计入：标签不对（:40）、牌不对（:38）
    g.tag(spell, GameTag::TagScriptDataNum2, 7);
    let other = g.put(YETI, ME, Zone::Hand);
    g.tag(other, GameTag::TagScriptDataNum1, 7);
    g.mine(C::DiveTheGolakkaDepthsBuff, true, "+2 / +2", 4, &[icon]);
}

#[test]
fn extra_animal_companion() {
    let icon = cards::MEND_304;
    let mut g = Game::new();
    g.player_tag(ME, GameTag::Gametag4629, 2);
    g.mine(C::ExtraAnimalCompanion, true, "2", 2, &[icon]); // :25、:44-50
    g.theirs(C::ExtraAnimalCompanion, false, "0", 0, &[]);
    g.player_tag(ME, GameTag::Gametag4629, 0); // 不该计入：0（:46）
    g.mine(C::ExtraAnimalCompanion, true, "2", 2, &[icon]);
}

#[test]
fn galakrond() {
    let mut g = Game::new()
        .knowing(&[cards::DRG_600])
        .against(CardClass::Rogue);
    g.player_tag(ME, GameTag::InvokeCounter, 2);
    g.mine(C::Galakrond, true, "2", 2, &[cards::DRG_600]);
    g.theirs(C::Galakrond, false, "0", 0, &[]);
    g.player_tag(ME, GameTag::InvokeCounter, 0); // 不该计入：0（:51）
    g.mine(C::Galakrond, true, "2", 2, &[cards::DRG_600]);
    g.player_tag(OPP, GameTag::InvokeCounter, 1);
    g.theirs(C::Galakrond, true, "1", 1, &[cards::DRG_610]); // :37、:41 按职业过滤
}

#[test]
fn herald() {
    let mut g = Game::new()
        .knowing(&[cards::CATA_722])
        .against(CardClass::Rogue);
    g.player_tag(ME, GameTag::HeraldColossalAmount, 3);
    g.mine(C::Herald, true, "3", 3, &[cards::CATA_722]);
    g.theirs(C::Herald, false, "0", 0, &[]);
    g.player_tag(ME, GameTag::HeraldColossalAmount, 0); // 不该计入：0（:84）
    g.mine(C::Herald, true, "3", 3, &[cards::CATA_722]);
    g.player_tag(OPP, GameTag::HeraldColossalAmount, 1);
    g.theirs(
        C::Herald,
        true,
        "1",
        1,
        &[
            cards::CATA_785,
            cards::CATA_158,
            cards::CATA_154,
            cards::CATA_722,
            cards::CATA_497,
            cards::CATA_190h,
        ],
    );
}

#[test]
fn jade_display() {
    let icon = cards::TOY_803;
    let mut g = Game::new().against(CardClass::Druid);
    g.summon(cards::TOY_803e, ME);
    g.mine(C::JadeDisplay, true, "2/2", 1, &[icon]); // :39-40
    g.theirs(C::JadeDisplay, false, "1/1", 0, &[]);
    // 不该计入：离场（:50）、本体进场（:46）
    let e = g.put(cards::TOY_803e, ME, Zone::Play);
    g.zone(e, Zone::Graveyard);
    g.summon(icon, ME);
    g.mine(C::JadeDisplay, true, "2/2", 1, &[icon]);
    g.summon(cards::TOY_803e, OPP);
    g.theirs(C::JadeDisplay, true, "2/2", 1, &[icon]);
}

#[test]
fn kiljaeden() {
    let icon = cards::GDB_145;
    let mut g = Game::new();
    let portal = g.put(cards::GDB_145e, ME, Zone::Play);
    g.tag(portal, GameTag::TagScriptDataNum2, 2);
    g.mine(C::Kiljaeden, true, "+2 / +2", 4, &[icon]); // :33、:41-42
    // 不看标签：附魔上任何变化都重读一遍（:36-43）
    g.set(portal, GameTag::TagScriptDataNum2, 4);
    g.tag(portal, GameTag::NumTurnsInPlay, 1);
    g.mine(C::Kiljaeden, true, "+4 / +4", 8, &[icon]);
    // 不该计入：控制者不对（:39）、别的牌（:38）
    g.theirs(C::Kiljaeden, false, "+0 / +0", 0, &[]);
    let other = g.put(YETI, OPP, Zone::Play);
    g.tag(other, GameTag::TagScriptDataNum2, 9);
    g.theirs(C::Kiljaeden, false, "+0 / +0", 0, &[]);
}

#[test]
fn leyline_cost_reduction() {
    let list = [cards::MEND_501, cards::MEND_505];
    let mut g = Game::new();
    g.summon(cards::MEND_501t2e, ME);
    g.mine(C::LeylineCostReduction, true, "1", 1, &list); // :27、:48-49
    g.theirs(C::LeylineCostReduction, false, "0", 0, &[]);
    let e = g.put(cards::MEND_501t2e, ME, Zone::Play);
    g.zone(e, Zone::Graveyard); // 不该计入：离场（:46）
    g.mine(C::LeylineCostReduction, true, "1", 1, &list);
}

#[test]
fn leyline_effect_increase() {
    let list = [cards::MEND_506, cards::MEND_505];
    let mut g = Game::new();
    g.player_tag(ME, GameTag::Gametag4288, 2);
    g.mine(C::LeylineEffectIncrease, true, "2", 2, &list);
    g.theirs(C::LeylineEffectIncrease, false, "0", 0, &[]);
    g.player_tag(ME, GameTag::Gametag4288, 0); // 不该计入：0（:45）
    g.player_tag(ME, GameTag::Gametag4283, 7); // 不该计入：隔壁那个标签（:43）
    g.mine(C::LeylineEffectIncrease, true, "2", 2, &list);
}

#[test]
fn leyline_extra_trigger() {
    let list = [cards::MEND_503, cards::MEND_505];
    let mut g = Game::new();
    g.player_tag(OPP, GameTag::Gametag4283, 1);
    g.theirs(C::LeylineExtraTrigger, true, "1", 1, &list);
    g.mine(C::LeylineExtraTrigger, false, "0", 0, &[]);
    g.player_tag(OPP, GameTag::Gametag4283, 0); // 不该计入：0（:45）
    g.player_tag(OPP, GameTag::Gametag4288, 7);
    g.theirs(C::LeylineExtraTrigger, true, "1", 1, &list);
}

#[test]
fn pogo_hopper() {
    let icon = cards::BOT_283;
    let mut g = Game::new().against(CardClass::Rogue);
    g.play(icon, ME);
    g.play(icon, ME);
    g.mine(C::PogoHopper, true, "5/5", 2, &[icon]); // :42-43
    g.theirs(C::PogoHopper, false, "1/1", 0, &[]);
    g.summon(icon, ME); // 不该计入：不在 PLAY 块里（:48）
    g.mine(C::PogoHopper, true, "5/5", 2, &[icon]);
    g.play(icon, OPP);
    g.theirs(C::PogoHopper, true, "3/3", 1, &[icon]);
}

#[test]
fn protoss_minion_cost_reduction() {
    let mut g = Game::new().against(CardClass::Priest);
    g.summon(cards::SC_755e, ME);
    g.mine(C::ProtossMinionCostReduction, true, "1", 1, &[]); // :46 有数就显示
    // 阿塔尼斯造的算 2（:71）
    let e = g.put(cards::SC_755e, ME, Zone::Setaside);
    let artanis = hs_carddb::db().card(cards::SC_754).dbf_id().0;
    g.set(e, GameTag::CreatorDbid, i64::from(artanis));
    g.zone(e, Zone::Play);
    g.mine(C::ProtossMinionCostReduction, true, "3", 3, &[]);
    // 不该计入：控制者不对；离场（:65）
    g.theirs(C::ProtossMinionCostReduction, false, "0", 0, &[]);
    g.zone(e, Zone::Graveyard);
    g.mine(C::ProtossMinionCostReduction, true, "3", 3, &[]);
    g.summon(cards::SC_755e, OPP);
    let list = [cards::SC_764, cards::SC_753, cards::SC_754];
    g.theirs(C::ProtossMinionCostReduction, true, "1", 1, &list);
    // 没数时：套牌里有任意可收藏的星灵牌就显示（:20、:46），只列关联卡里的
    let g = Game::new().knowing(&[cards::SC_758]);
    g.mine(C::ProtossMinionCostReduction, true, "0", 0, &[]);
}

#[test]
fn silver_hand_recruit_buff() {
    let mut g = Game::new()
        .knowing(&[cards::MEND_803])
        .against(CardClass::Paladin);
    g.summon(cards::MEND_803e, ME); // +1/+1（:59-61）
    g.summon(cards::MEND_800e, ME); // +1 攻（:62-63）
    g.mine(
        C::SilverHandRecruitBuff,
        true,
        "+2 / +1",
        3,
        &[cards::MEND_803],
    );
    g.theirs(C::SilverHandRecruitBuff, false, "+0 / +0", 0, &[]);
    let e = g.put(cards::MEND_803e, ME, Zone::Play);
    g.zone(e, Zone::Graveyard); // 不该计入：离场（:55）
    g.mine(
        C::SilverHandRecruitBuff,
        true,
        "+2 / +1",
        3,
        &[cards::MEND_803],
    );
    // 只加血也显示（:32）
    g.summon(cards::MEND_801e, OPP);
    let list = [cards::MEND_800, cards::MEND_801, cards::MEND_803];
    g.theirs(C::SilverHandRecruitBuff, true, "+0 / +1", 1, &list);
}

#[test]
fn tyrande_spells_played() {
    let icon = cards::EDR_464;
    let mut g = Game::new();
    let ench = g.summon(cards::EDR_464e2, ME);
    g.mine(C::TyrandeSpellsPlayed, true, "0 / 3", 0, &[icon]); // :27 附魔在场就显示
    g.tag(ench, GameTag::TagScriptDataNum1, 2);
    g.mine(C::TyrandeSpellsPlayed, true, "2 / 3", 2, &[icon]);
    // 不该计入：控制者不对（:43、:58）；别的标签（:55）
    g.theirs(C::TyrandeSpellsPlayed, false, "0 / 3", 0, &[]);
    g.tag(ench, GameTag::TagScriptDataNum2, 9);
    g.mine(C::TyrandeSpellsPlayed, true, "2 / 3", 2, &[icon]);
    // 再来一个归零（:46）；都离场才不显示（:49）
    let again = g.summon(cards::EDR_464e2, ME);
    g.mine(C::TyrandeSpellsPlayed, true, "0 / 3", 0, &[icon]);
    g.zone(ench, Zone::Graveyard);
    g.mine(C::TyrandeSpellsPlayed, true, "0 / 3", 0, &[icon]);
    g.zone(again, Zone::Graveyard);
    g.mine(C::TyrandeSpellsPlayed, false, "0 / 3", 0, &[]);
}

#[test]
fn wheel_of_death_turns() {
    let icon = cards::TOY_529;
    let mut g = Game::new();
    let ench = g.put(cards::TOY_529e1, OPP, Zone::Play);
    g.tag(ench, GameTag::TagScriptDataNum1, 5);
    g.theirs(C::WheelOfDeathTurns, false, "5", 5, &[icon]); // :27 轮盘没进过场就不显示
    g.play(icon, OPP);
    g.theirs(C::WheelOfDeathTurns, true, "5", 5, &[icon]);
    g.tag(ench, GameTag::TagScriptDataNum1, 4);
    g.theirs(C::WheelOfDeathTurns, true, "4", 4, &[icon]);
    // 不该计入：控制者不对；别的标签（:50）
    g.tag(ench, GameTag::TagScriptDataNum2, 1);
    g.theirs(C::WheelOfDeathTurns, true, "4", 4, &[icon]);
    g.mine(C::WheelOfDeathTurns, false, "0", 0, &[]);
}

#[test]
fn ysondre() {
    let icon = cards::EDR_465;
    let mut g = Game::new().against(CardClass::Mage);
    // 对手的进过场就一直显示，哪怕职业对不上（:31、:49-52）
    let y = g.summon(icon, OPP);
    g.theirs(C::Ysondre, true, "1", 0, &[icon]);
    g.zone(y, Zone::Graveyard);
    g.theirs(C::Ysondre, true, "2", 1, &[icon]); // :39
    // 不该计入：控制者不对；从手牌弃掉（:56）；换牌没结束（:44）
    g.mine(C::Ysondre, false, "1", 0, &[]);
    let h = g.put(icon, OPP, Zone::Hand);
    g.zone(h, Zone::Graveyard);
    g.mulligan_done = false;
    let p = g.put(icon, OPP, Zone::Play);
    g.zone(p, Zone::Graveyard);
    g.theirs(C::Ysondre, true, "2", 1, &[icon]);
    // 我方看带没带（:29），自己的进场不记「对手有过」
    let mut g = Game::new().knowing(&[icon]);
    let y = g.summon(icon, ME);
    g.zone(y, Zone::Graveyard);
    g.mine(C::Ysondre, true, "2", 1, &[icon]);
    g.theirs(C::Ysondre, false, "1", 0, &[]);
}

// ---- C5：语料很薄的 4 种 ----

#[test]
fn colossus() {
    let icon = cards::SC_758;
    let mut g = Game::new().knowing(&[icon]).against(CardClass::Mage);
    let spell = |g: &mut Game, owner, protoss| {
        let id = g.put(cards::CS2_032, owner, Zone::Hand);
        g.set(id, GameTag::Protoss, protoss);
        g.zone(id, Zone::Play); // :75 不看区块
        id
    };
    let first = spell(&mut g, ME, 1);
    g.mine(C::Colossus, true, "2x 2 点伤害", 1, &[icon]); // :61
    // 不该计入：没有星灵标签（:75）；打出被撤销（:71）
    spell(&mut g, ME, 0);
    g.mine(C::Colossus, true, "2x 2 点伤害", 1, &[icon]);
    g.tag(first, GameTag::CantPlay, 1);
    g.mine(C::Colossus, true, "2x 1 点伤害", 0, &[icon]);
    // 对手要多于 1 才显示（:50）
    spell(&mut g, OPP, 1);
    g.theirs(C::Colossus, false, "2x 2 点伤害", 1, &[icon]);
    spell(&mut g, OPP, 1);
    g.theirs(C::Colossus, true, "2x 3 点伤害", 2, &[icon]);
}

#[test]
fn colossus_could_come_from_the_mothership() {
    // :29-50：对手手里有母舰造的、身份不明的牌
    let mut g = Game::new().against(CardClass::Rogue);
    let ship = g.put(cards::SC_762, OPP, Zone::Graveyard);
    let made = g.put(YETI, OPP, Zone::Hand);
    let e = g.entities.get_mut(made).unwrap();
    e.info.created = true;
    e.set_tag(GameTag::Creator, i64::from(ship));
    assert!(
        !g.view(C::Colossus, Side::Opponent).visible,
        "已知不是巨像（:38）"
    );
    g.entities.get_mut(made).unwrap().card = EntityCardRef::None;
    assert!(g.view(C::Colossus, Side::Opponent).visible);
    g.entities.get_mut(ship).unwrap().card = EntityCardRef::Known(YETI);
    assert!(!g.view(C::Colossus, Side::Opponent).visible, "不是母舰造的");
}

#[test]
fn overload_this_game() {
    let icon = cards::END_030;
    let mut g = Game::new().knowing(&[icon]);
    g.player_tag(ME, GameTag::OverloadThisGame, 4);
    g.mine(C::OverloadThisGame, true, "4", 4, &[icon]); // :29
    g.player_tag(ME, GameTag::OverloadThisGame, 0); // 不该计入：0（:49）
    g.mine(C::OverloadThisGame, true, "4", 4, &[icon]);
    // 对手的也数，但从不显示（:29）；列的是我方已知的（:33）
    g.theirs(C::OverloadThisGame, false, "0", 0, &[]);
    g.player_tag(OPP, GameTag::OverloadThisGame, 2);
    g.theirs(C::OverloadThisGame, false, "2", 2, &[icon]);
}

#[test]
fn excavate_tier() {
    let mut g = Game::new()
        .knowing(&[cards::WW_001])
        .against(CardClass::Rogue);
    // 我方职业未知 → 奖励全过滤掉（:111）
    g.mine(C::ExcavateTier, true, "普通", 0, &[]);
    g.player_tag(ME, GameTag::CurrentExcavateTier, 2);
    g.mine(C::ExcavateTier, true, "史诗", 2, &[]);
    // 不该计入：控制者不对
    g.theirs(C::ExcavateTier, false, "普通", 0, &[]);
    // 0 也照写（:121-125，没有非 0 判断）
    g.player_tag(ME, GameTag::CurrentExcavateTier, 0);
    g.mine(C::ExcavateTier, true, "普通", 0, &[]);
    g.player_tag(OPP, GameTag::CurrentExcavateTier, 3);
    g.theirs(C::ExcavateTier, true, "传说", 3, &[cards::WW_001t23]); // 只剩潜行者那张
    g.player_tag(OPP, GameTag::CurrentExcavateTier, 4);
    g.theirs(C::ExcavateTier, true, "5", 4, &[]); // :49、:105
}

#[test]
fn timethief_rafaam() {
    let icon = cards::TIME_005;
    let mut g = Game::new().knowing(&[icon]).against(CardClass::Warlock);
    let cost = |c| hs_carddb::db().card(c).cost();
    assert!(cost(cards::TIME_005t1) < cost(cards::TIME_005t9));
    g.play(cards::TIME_005t9, ME);
    g.play(cards::TIME_005t1, ME);
    let list = [cards::TIME_005t1, cards::TIME_005t9]; // :45 按费用升序
    g.mine(C::TimethiefRafaam, true, "2", 2, &list);
    // 不该计入：同一张再打（:66）、不在 PLAY 块（:55）、控制者不对（:63）
    g.play(cards::TIME_005t1, ME);
    g.summon(cards::TIME_005t2, ME);
    g.mine(C::TimethiefRafaam, true, "2", 2, &list);
    g.theirs(C::TimethiefRafaam, false, "0", 0, &[]);
    g.play(cards::TIME_005t2, OPP);
    g.theirs(C::TimethiefRafaam, true, "1", 1, &[cards::TIME_005t2]);
}

// ---- C6：78 局里累计过、但双方都没显示过的 25 种 ----

/// 只给我方看的：套牌里有相关牌就显示。
#[test]
fn own_deck_makes_player_counters_visible() {
    type Feed = fn(&mut Game);
    let cases: &[(C, CardIdx, Feed, &str, i64)] = &[
        // AmountHealedThisGame:47-61
        (
            C::AmountHealedThisGame,
            cards::DAL_799,
            |g| g.player_tag(ME, GameTag::AmountHealedThisGame, 6),
            "6",
            6,
        ),
        // BeastsSummonedThisGame:49-72
        (
            C::BeastsSummonedThisGame,
            cards::AT_041,
            |g| {
                g.summon(cards::NEW1_034, ME);
                g.summon(YETI, ME);
            },
            "1",
            1,
        ),
        // CardsThatDidntStartInDeckPlayed:39-67
        (
            C::CardsThatDidntStartInDeckPlayed,
            cards::DINO_409,
            |g| {
                g.play(YETI, ME);
                let id = g.put(YETI, ME, Zone::Hand);
                g.entities.get_mut(id).unwrap().info.created = true;
                g.start("PLAY", YETI);
                g.zone(id, Zone::Play);
                g.end();
            },
            "1",
            1,
        ),
        // ExpensiveSpellsPlayed:42-69，7 费的算、4 费的不算
        (
            C::ExpensiveSpellsPlayed,
            cards::LOOT_535,
            |g| {
                g.play(cards::CS2_032, ME);
                g.play(cards::CS2_092, ME);
            },
            "1",
            1,
        ),
        // FriendlyAttacksThisGame:32-49，显示还剩几费
        (
            C::FriendlyAttacksThisGame,
            cards::CATA_568,
            |g| {
                let id = g.put(YETI, ME, Zone::Play);
                for v in [1, 0, 1, 0] {
                    g.tag(id, GameTag::Attacking, v);
                }
            },
            "费用：7",
            2,
        ),
        // MinionsDiedThisTurn:47-77，双方的都算
        (
            C::MinionsDiedThisTurn,
            cards::END_004,
            |g| {
                for owner in [ME, OPP] {
                    let id = g.put(YETI, owner, Zone::Play);
                    g.zone(id, Zone::Graveyard);
                }
            },
            "2",
            2,
        ),
    ];
    for &(c, card, feed, value, sort) in cases {
        let mut g = Game::new();
        feed(&mut g);
        assert!(!g.view(c, Side::Player).visible, "{c:?}：没带相关牌不显示");
        let g = g.knowing(&[card]);
        g.mine(c, true, value, sort, &[card]);
        assert!(!g.view(c, Side::Opponent).visible, "{c:?}：对手侧从不显示");
    }
}

/// 双方都能显示的：我方看套牌，对手看数值门槛加职业。
#[test]
fn opponent_thresholds_make_counters_visible() {
    /// `(计数器, 关联卡, 对手职业, 给某一方加一次, 门槛值, 到门槛时的文字)`；门槛值本身还不显示，再加一次才显示。
    type Step = fn(&mut Game, i64);
    let cases: &[(C, CardIdx, CardClass, Step, i64, &str)] = &[
        // BloodRunesPlayed:36、:49-73，一张 2 血的、一张 3 血的；>5
        (
            C::BloodRunesPlayed,
            cards::BE_287,
            CardClass::Deathknight,
            |g, o| {
                g.play(cards::RLK_067, o);
            },
            4,
            "6",
        ),
        // CardsPlayedFor2Mana:30、:41-56；>2
        (
            C::CardsPlayedFor2Mana,
            cards::JAIL_474,
            CardClass::Rogue,
            |g, o| {
                let p = g.player_entity(o);
                g.start("PLAY", YETI);
                g.tag(p, GameTag::NumResourcesSpentThisGame, 2);
                g.end();
            },
            2,
            "3",
        ),
        // DeathrattleMinionsSummonedThisGame:36、:49-68；>4
        (
            C::DeathrattleMinionsSummonedThisGame,
            cards::BE_017,
            CardClass::Mage,
            |g, o| {
                g.summon(cards::EX1_012, o);
            },
            4,
            "5",
        ),
        // HeroPowersThisGame:29、:42-51；>1
        (
            C::HeroPowersThisGame,
            cards::EDR_477,
            CardClass::Shaman,
            |g, o| {
                let side = if o == ME {
                    Side::Player
                } else {
                    Side::Opponent
                };
                let n = g.counters.value(C::HeroPowersThisGame, side);
                g.player_tag(o, GameTag::NumTimesHeroPowerUsedThisGame, n + 1);
            },
            1,
            "2",
        ),
        // InfestTheScullery:31、:46-52；>0，显示 2 + n
        (
            C::InfestTheScullery,
            cards::JAIL_200,
            CardClass::Druid,
            |g, o| {
                let hero = g.put(cards::HERO_06, o, Zone::Play);
                g.tag(hero, GameTag::Attacking, 1);
            },
            0,
            "3",
        ),
        // ManaSpentOnMinionsThisGame:34、:45、:48-73；>20
        (
            C::ManaSpentOnMinionsThisGame,
            cards::BE_784,
            CardClass::Mage,
            |g, o| {
                let p = g.player_entity(o);
                g.start("PLAY", YETI);
                g.tag(p, GameTag::NumResourcesSpentThisGame, 10);
                g.end();
            },
            20,
            "30/30",
        ),
        // PlayedDragons:33、:48-79；>=2
        (
            C::PlayedDragons,
            cards::ONY_005,
            CardClass::Mage,
            |g, o| {
                g.play(cards::EX1_572, o);
            },
            1,
            "2",
        ),
        // SummonedDragons:38、:49-62；>=2
        (
            C::SummonedDragons,
            cards::WW_825,
            CardClass::Druid,
            |g, o| {
                g.summon(cards::EX1_572, o);
            },
            1,
            "2",
        ),
        // SpellsPlayedInCharacters:29、:44-69；>0
        (
            C::SpellsPlayedInCharacters,
            cards::VAC_558,
            CardClass::Paladin,
            |g, o| {
                let target = g.put(YETI, o, Zone::Play);
                let id = g.put(cards::CS2_092, o, Zone::Hand);
                g.set(id, GameTag::CardTarget, i64::from(target));
                g.start("PLAY", cards::CS2_092);
                g.zone(id, Zone::Play);
                g.end();
            },
            0,
            "1",
        ),
        // SelfDamage:40、:54-77；>7
        (
            C::SelfDamage,
            cards::VAC_945,
            CardClass::Warlock,
            |g, o| {
                g.current = o;
                let hero = g.put(cards::HERO_07, o, Zone::Play);
                g.tag(hero, GameTag::Predamage, 7);
                g.tag(hero, GameTag::Damage, 7);
            },
            7,
            "14",
        ),
        // LibramCostReduction:47-49、:63-71；>0
        (
            C::LibramCostReduction,
            cards::BT_011,
            CardClass::Paladin,
            |g, o| {
                g.summon(cards::BT_026e, o);
            },
            0,
            "2",
        ),
    ];
    for &(c, card, class, step, threshold, shown) in cases {
        let mut g = Game::new().against(class);
        while g.counters.value(c, Side::Opponent) < threshold {
            step(&mut g, OPP);
        }
        assert_eq!(g.counters.value(c, Side::Opponent), threshold, "{c:?}");
        assert!(
            !g.view(c, Side::Opponent).visible,
            "{c:?}：刚到门槛还不显示"
        );
        assert_eq!(g.counters.value(c, Side::Player), 0, "{c:?}：控制者不对");
        step(&mut g, OPP);
        let v = g.view(c, Side::Opponent);
        assert!(v.visible, "{c:?}：过了门槛");
        assert_eq!(text::render(&v.value), shown, "{c:?}");
        assert!(
            v.cards.contains(&EntityCardRef::Known(card)),
            "{c:?}：{:?}",
            v.cards
        );
        // 没有合法卡表（离线）时一律猜不出对手可能带什么
        assert!(!g.view_with(c, Side::Opponent, None).visible, "{c:?}");

        let mut g = Game::new().knowing(&[card]);
        step(&mut g, ME);
        let v = g.view(c, Side::Player);
        assert!(v.visible && v.has_value, "{c:?}：我方带着相关牌");
        assert!(v.cards.contains(&EntityCardRef::Known(card)), "{c:?}");
    }
}

#[test]
fn animal_companion() {
    let dbf = |c| i64::from(hs_carddb::db().card(c).dbf_id().0);
    let default = [cards::NEW1_034, cards::NEW1_033, cards::NEW1_032];
    let mut g = Game::new();
    g.mine(C::AnimalCompanion, false, "3 费", 3, &default); // :42、:48、:31-35
    // 打出驯服宠物后，日志把三张新伙伴写在 hidden_script_data_4…6 上（:85-108）
    let spell = g.put(cards::MEND_300, ME, Zone::Play);
    let four = [cards::CS2_237, cards::EX1_534, cards::EX1_028];
    g.tag(spell, GameTag::HiddenScriptData4, dbf(four[0]));
    g.tag(spell, GameTag::HiddenScriptData5, dbf(four[1]));
    g.tag(spell, GameTag::HiddenScriptData6, dbf(four[2]));
    let cost = i64::from(hs_carddb::db().card(four[2]).cost());
    assert!(cost > 3);
    g.mine(C::AnimalCompanion, true, &format!("{cost} 费"), cost, &four);
    assert_eq!(g.counters.companions(Side::Player), four);
    assert_eq!(g.counters.companions(Side::Opponent), default);

    // 对手：看不到数据，按打出的牌猜费用（:72-82），再记下召出来的（:120-143）
    let mut g = Game::new();
    g.play(cards::MEND_307, OPP); // 自由漫步 +2
    g.theirs(C::AnimalCompanion, true, "5 费", 5, &[]);
    let rhino = cards::DS1_178; // 5 费野兽
    g.start("POWER", cards::NEW1_031);
    g.summon(rhino, OPP);
    g.summon(cards::CS2_237, OPP); // 3 费，对不上
    g.end();
    g.summon(cards::EX1_534, OPP); // 不是伙伴法术召的
    g.theirs(C::AnimalCompanion, true, "5 费", 5, &[rhino]);
    // 再打一张，已知的作废
    g.play(cards::MEND_300, OPP);
    g.theirs(C::AnimalCompanion, true, "6 费", 6, &[]);
}

#[test]
fn cards_drawn_this_game() {
    let icon = cards::TOY_530;
    let draw = |g: &mut Game, owner, n| {
        for _ in 0..n {
            let id = g.put(YETI, owner, Zone::Deck);
            g.zone(id, Zone::Hand);
        }
    };
    let mut g = Game::new().knowing(&[icon]).against(CardClass::Rogue);
    g.mulligan_done = false; // :54 起手不算
    draw(&mut g, ME, 3);
    g.mulligan_done = true;
    draw(&mut g, ME, 2);
    g.mine(C::CardsDrawnThisGame, true, "2", 2, &[icon]);
    draw(&mut g, OPP, 9);
    g.theirs(C::CardsDrawnThisGame, false, "9", 9, &[icon]);
    draw(&mut g, OPP, 1);
    g.theirs(C::CardsDrawnThisGame, true, "10", 10, &[icon]); // :38
    let g = g.against(CardClass::Mage);
    assert!(
        !g.view(C::CardsDrawnThisGame, Side::Opponent).visible,
        "只认潜行者"
    );
}

#[test]
fn discovers_this_game() {
    let icon = cards::GDB_237;
    let mut g = Game::new().knowing(&[icon]).against(CardClass::Hunter);
    let pick = |g: &mut Game, owner, discover| {
        let id = g.put(YETI, owner, Zone::Play);
        g.set(id, GameTag::Discover, discover);
        g.counters.on_choice(ME, OPP, g.entities.get(id).unwrap());
    };
    pick(&mut g, ME, 1);
    pick(&mut g, ME, 0); // :49 来源没有发现标签
    g.mine(C::DiscoversThisGame, true, "1", 1, &[icon]);
    pick(&mut g, OPP, 1);
    g.theirs(C::DiscoversThisGame, false, "1", 1, &[icon]); // :31
    pick(&mut g, OPP, 1);
    g.theirs(C::DiscoversThisGame, true, "2", 2, &[icon]);
}

#[test]
fn elemental_turn_sequence() {
    let elemental = cards::UNG_809;
    let mut g = Game::new().against(CardClass::Mage);
    // 一整个回合：先换人，再打元素，再换走（:72-88）
    let turn = |g: &mut Game, play: bool| {
        g.turn += 1;
        g.current = OPP;
        g.player_tag(OPP, GameTag::CurrentPlayer, 1);
        if play {
            g.play(elemental, OPP);
            g.play(elemental, OPP); // 同一回合只算一次（:62）
        }
        g.current = ME;
        g.player_tag(ME, GameTag::CurrentPlayer, 1);
    };
    turn(&mut g, true);
    turn(&mut g, true);
    let list = [cards::DRG_324, cards::WW_424];
    let v = g.view(C::ElementalTurnSequence, Side::Opponent);
    assert!(!v.visible && v.sort_value == 2); // :43 要超过 2
    turn(&mut g, true);
    let v = g.view(C::ElementalTurnSequence, Side::Opponent);
    assert!(v.visible && v.sort_value == 3);
    assert!(
        list.iter()
            .all(|&c| v.cards.contains(&EntityCardRef::Known(c)))
    );
    // 断了就归零（:86-87），但显示过的继续显示（:47 shownBefore）
    turn(&mut g, false);
    let v = g.view(C::ElementalTurnSequence, Side::Opponent);
    assert!(v.visible && v.sort_value == 0);
    // 我方只看带没带（:42）
    let mut g = Game::new().knowing(&[cards::WW_025]);
    g.play(elemental, ME);
    g.mine(C::ElementalTurnSequence, true, "1", 1, &[cards::WW_025]);
    // 只有中立的相关牌时对手不显示（:43 ignoreNeutral）
    let mut g = Game::new().against(CardClass::Priest);
    for _ in 0..3 {
        turn(&mut g, true);
    }
    assert!(!g.view(C::ElementalTurnSequence, Side::Opponent).visible);
}

#[test]
fn excavate_tier_is_visible_once_counted() {
    // :61 没带发掘牌，有数也显示；档位为 0 时没带就不显示
    let mut g = Game::new();
    assert!(!g.view(C::ExcavateTier, Side::Player).visible);
    g.player_tag(ME, GameTag::CurrentExcavateTier, 1);
    g.mine(C::ExcavateTier, true, "稀有", 1, &[]);
}

#[test]
fn holy_spells_played_counts_only_its_own_side() {
    let icon = cards::MIS_918;
    let cast = |g: &mut Game, owner, school: SpellSchool| {
        let id = g.put(cards::CS2_089, owner, Zone::Hand);
        g.set(id, GameTag::SpellSchool, i64::from(school.to_u32()));
        g.start("PLAY", cards::CS2_089);
        g.zone(id, Zone::Play);
        g.end();
        id
    };
    let holy = SpellSchool::Holy;
    let mut g = Game::new().knowing(&[icon]).against(CardClass::Paladin);
    // 我方打的只算我方（旧版 :48 双方都加一）
    let mine = cast(&mut g, ME, holy);
    g.mine(C::HolySpellsPlayed, true, "1", 1, &[icon]);
    g.theirs(C::HolySpellsPlayed, false, "0", 0, &[]);
    // 对手打的只算对手（旧版只加到我方）
    cast(&mut g, OPP, holy);
    cast(&mut g, OPP, holy);
    g.mine(C::HolySpellsPlayed, true, "1", 1, &[icon]);
    g.theirs(C::HolySpellsPlayed, true, "2", 2, &[icon]);
    // 别的派系不算
    cast(&mut g, OPP, SpellSchool::Fire);
    g.theirs(C::HolySpellsPlayed, true, "2", 2, &[icon]);
    // 我方那张被反制：只撤我方的，对手后来打的不影响
    g.tag(mine, GameTag::CantPlay, 1);
    g.mine(C::HolySpellsPlayed, true, "0", 0, &[icon]);
    g.theirs(C::HolySpellsPlayed, true, "2", 2, &[icon]);
}

#[test]
fn void_soul() {
    let icon = cards::JAIL_732;
    let mut g = Game::new().knowing(&[cards::JAIL_891]);
    g.mine(C::VoidSoul, true, "1", 1, &[cards::JAIL_891]); // :26 初值 1
    let id = g.play(icon, ME);
    g.mine(C::VoidSoul, true, "2", 2, &[cards::JAIL_891]);
    g.tag(id, GameTag::CantPlay, 1); // :50
    g.mine(C::VoidSoul, true, "1", 1, &[cards::JAIL_891]);
    // 对手：多于 1 就显示，不管职业（:35）；列的是我方已知的（:39）
    g.theirs(C::VoidSoul, false, "1", 1, &[cards::JAIL_891]);
    g.play(icon, OPP);
    g.theirs(C::VoidSoul, true, "2", 2, &[cards::JAIL_891]);
}

// ---- 公共部分与只读接口 ----

#[test]
fn azalina_mirrors_our_deck_onto_the_opponent() {
    // BaseCounter.swift:96-133、:215-219：对手拿走我方套牌的复制品后，我方带的相关牌也算他的
    let icon = cards::DAL_799;
    let mut g = Game::new().knowing(&[icon]);
    g.player_tag(OPP, GameTag::AmountHealedThisGame, 3);
    assert!(!g.view(C::AmountHealedThisGame, Side::Opponent).visible);
    g.opponent_deck_copied = true;
    let v = g.view(C::AmountHealedThisGame, Side::Opponent);
    assert!(v.visible);
    assert_eq!(v.mirrored_cards, [EntityCardRef::Known(icon)]);
    // 没有值的不镜像
    assert!(!g.view(C::FriendlyAttacksThisGame, Side::Opponent).visible);
    // 本回合类的三种不镜像（mirrorsPlayerDeck = false）
    let mut g = Game::new().knowing(&[cards::END_004]);
    g.opponent_deck_copied = true;
    let id = g.put(YETI, OPP, Zone::Play);
    g.zone(id, Zone::Graveyard);
    let v = g.view(C::MinionsDiedThisTurn, Side::Opponent);
    assert!(v.has_value && !v.visible && v.mirrored_cards.is_empty());
}

/// 每个标签都往几种会被计数器盯上的牌上写一遍：按订阅分发与全部广播必须一致（`Game::tag` 里断言）。
#[test]
fn dispatch_matches_broadcast_for_every_tag() {
    let cards = [
        cards::GDB_145e, // 基尔加丹：不看标签的那一个
        cards::TSC_955t,
        cards::RLK_919e,
        cards::TLC_229t14e,
        cards::CATA_497e,
        cards::TLC_426,
        cards::EDR_464e2,
        cards::TOY_529e1,
        cards::EDR_845,
        cards::MEND_300,
        YETI,
    ];
    let tags: Vec<GameTag> = (0..10_000)
        .map(GameTag::from_u32)
        .filter(|t| t.swift_name().is_some())
        .collect();
    assert!(tags.len() > 300, "只有 {} 个", tags.len());
    for card in cards {
        // 双方的处理是同一份代码，只喂我方的就够
        let mut g = Game::new();
        let id = g.put(card, ME, Zone::Play);
        g.start("PLAY", card);
        for &tag in tags.iter().filter(|&&t| t != GameTag::Controller) {
            g.tag(id, tag, 1);
        }
    }
}

#[test]
fn nothing_is_visible_outside_constructed() {
    let mut g = Game::new();
    g.player_tag(ME, GameTag::Gametag3559, 3);
    let v = g
        .counters
        .view(C::AsteroidExtraDamage, Side::Player, &ViewInput::default());
    assert!(!v.visible && v.has_value);
}

#[test]
fn imbue_switches_icon_with_hamuul() {
    let mut g = Game::new();
    g.player_tag(ME, GameTag::Gametag3527, 2);
    g.player_tag(ME, GameTag::ImbueSubCounter, 1); // 没有哈缪尔时不认（ImbueCounter:72）
    g.mine(C::Imbue, true, "2", 2, &[]);
    assert_eq!(
        g.counters.display_card(C::Imbue, Side::Player),
        cards::EDR_888
    );
    let hamuul = g.put(cards::EDR_845, ME, Zone::Play);
    g.tag(hamuul, GameTag::HasActivatePower, 1);
    g.player_tag(ME, GameTag::ImbueSubCounter, 1);
    g.mine(C::Imbue, true, "2 1/3", 2, &[]);
    assert_eq!(
        g.counters.display_card(C::Imbue, Side::Player),
        cards::EDR_847p
    );
    assert_eq!(
        g.counters.display_card(C::Imbue, Side::Opponent),
        cards::EDR_888
    );
}

#[test]
fn spell_schools_and_minion_types_for_later_tasks() {
    use hs_carddb::Race;
    let mut g = Game::new();
    let cast = |g: &mut Game, school: SpellSchool| {
        let id = g.put(cards::CS2_032, ME, Zone::Hand);
        g.set(id, GameTag::SpellSchool, i64::from(school.to_u32()));
        g.start("PLAY", cards::CS2_032);
        g.zone(id, Zone::Play);
        g.end();
        id
    };
    cast(&mut g, SpellSchool::Frost);
    let fire = cast(&mut g, SpellSchool::Fire);
    cast(&mut g, SpellSchool::None);
    assert_eq!(
        g.counters.played_spell_schools(Side::Player),
        [SpellSchool::Fire, SpellSchool::Frost]
    );
    assert!(g.counters.played_spell_schools(Side::Opponent).is_empty());
    // 撤销时那一派一并拿掉（PlayedSpellSchools:72-95）
    g.tag(fire, GameTag::CantPlay, 1);
    assert_eq!(
        g.counters.played_spell_schools(Side::Player),
        [SpellSchool::Frost]
    );
    assert_eq!(g.counters.value(C::PlayedSpellSchools, Side::Player), 1);

    // 野兽 + 全类型：野兽锁死，另一张哪种都行 → 没锁死的是其余 11 种
    assert_eq!(g.counters.unplayed_minion_types(Side::Player).len(), 12);
    g.play(cards::CS2_237, ME);
    let amalgam = g.play(cards::DMF_532, ME);
    assert_eq!(
        g.counters.value(C::MinionTypesPlayedThisGame, Side::Player),
        2
    );
    let open = g.counters.unplayed_minion_types(Side::Player);
    assert_eq!(open.len(), 11);
    assert!(!open.contains(&Race::Beast));
    let v = g.view(C::MinionTypesPlayedThisGame, Side::Player);
    assert_eq!(text::render(&v.value), "2 - 野兽, 全部");
    g.tag(amalgam, GameTag::CantPlay, 1);
    assert_eq!(
        g.counters.value(C::MinionTypesPlayedThisGame, Side::Player),
        1
    );
}

#[test]
fn ceaseless_expanse_burned_cards_need_a_guess() {
    // TheCeaselessExpanse:73-77：烧掉的牌只有猜到身份（guessedCardState != none）才算
    let mut g = Game::new();
    let burned = g.put(YETI, ME, Zone::Deck);
    g.zone(burned, Zone::Graveyard);
    assert_eq!(g.counters.value(C::TheCeaselessExpanse, Side::Player), 0);
    let burned = g.put(YETI, ME, Zone::Deck);
    g.entities.get_mut(burned).unwrap().info.guessed_card_state = GuessedCardState::Guessed;
    g.zone(burned, Zone::Graveyard);
    assert_eq!(g.counters.value(C::TheCeaselessExpanse, Side::Player), 1);
    assert_eq!(g.counters.value(C::TheCeaselessExpanse, Side::Opponent), 1);
}

// ---- 不照抄：旧版有错、按卡面改过的（圣光法术那个在上面） ----

/// 匕首精通，2 费的英雄技能。
const DAGGER_MASTERY: CardIdx = cards::HERO_03bp;

impl Game {
    /// 从手牌打出后被反制：进战场，内层触发块里写 `CANT_PLAY`，回到打出块后移进除外区
    /// （真实日志的次序，如 `Hearthstone_2026_12_06_19_53_52` 的 19366–19449 行）。
    fn play_countered(&mut self, id: u32, card: CardIdx) {
        self.start("PLAY", card);
        self.zone(id, Zone::Play);
        let outer = self.block.take();
        self.start("TRIGGER", cards::MAW_006);
        self.tag(id, GameTag::CantPlay, 1);
        self.block = outer;
        self.zone(id, Zone::Setaside);
        self.end();
    }
}

#[test]
fn cards_played_for_2_mana_leaves_out_hero_powers() {
    let list = [cards::JAIL_474, cards::JAIL_470];
    let mut g = Game::new().knowing(&[cards::JAIL_474]);
    let p = g.player_entity(ME);
    let spend = |g: &mut Game, card, total| {
        g.start("PLAY", card);
        g.tag(p, GameTag::NumResourcesSpentThisGame, total);
        g.end();
    };
    // 2 费的牌算一次
    spend(&mut g, YETI, 2);
    g.mine(C::CardsPlayedFor2Mana, true, "1", 1, &list);
    // 同样花 2 费的英雄技能不算（旧版算）
    spend(&mut g, DAGGER_MASTERY, 4);
    g.mine(C::CardsPlayedFor2Mana, true, "1", 1, &list);
    // 花费不是 2 的牌不算；之后的 2 费牌照算
    spend(&mut g, YETI, 7);
    spend(&mut g, YETI, 9);
    g.mine(C::CardsPlayedFor2Mana, true, "2", 2, &list);
    g.theirs(C::CardsPlayedFor2Mana, false, "0", 0, &[]);
}

#[test]
fn cards_played_for_2_mana_counts_unseen_cards() {
    // 对手从手牌打出时区块上还没有卡 id：不是英雄技能，照算
    let mut g = Game::new();
    let p = g.player_entity(OPP);
    g.block = Some((1, "PLAY", EntityCardRef::None));
    g.tag(p, GameTag::NumResourcesSpentThisGame, 2);
    assert_eq!(g.counters.value(C::CardsPlayedFor2Mana, Side::Opponent), 1);
    assert_eq!(g.counters.value(C::CardsPlayedFor2Mana, Side::Player), 0);
}

#[test]
fn paladin_cards_played_leaves_out_hero_powers() {
    let icon = cards::TID_077;
    let mut g = Game::new().knowing(&[icon]).against(CardClass::Paladin);
    let paladin = i64::from(CardClass::Paladin.to_u32());
    let enter = |g: &mut Game, source, owner| {
        let id = g.put(cards::CS2_101t, owner, Zone::Hand);
        g.set(id, GameTag::Class, paladin);
        g.start("PLAY", source);
        g.zone(id, Zone::Play);
        g.end();
    };
    enter(&mut g, cards::CS2_101t, ME);
    g.mine(C::PaladinCardsPlayed, true, "1", 1, &[icon]);
    // 英雄技能的打出块里进场的圣骑士实体不是打出的牌（旧版算）
    enter(&mut g, cards::HERO_04bp, ME);
    g.mine(C::PaladinCardsPlayed, true, "1", 1, &[icon]);
    // 对手的各算各的
    enter(&mut g, cards::CS2_101t, OPP);
    g.mine(C::PaladinCardsPlayed, true, "1", 1, &[icon]);
    g.theirs(C::PaladinCardsPlayed, true, "1", 1, &[icon]);
}

#[test]
fn ceaseless_expanse_takes_back_a_countered_play() {
    let icon = cards::GDB_142;
    let mut g = Game::new().knowing(&[icon]);
    let id = g.put(YETI, ME, Zone::Deck);
    g.zone(id, Zone::Hand);
    g.mine(C::TheCeaselessExpanse, true, "1", 1, &[icon]);
    // 打出后被反制：抽到的那次留着，打出的那次撤销（旧版停在 2）
    g.play_countered(id, YETI);
    g.mine(C::TheCeaselessExpanse, true, "1", 1, &[icon]);
    // 双方都算，所以两边一起撤
    assert_eq!(g.counters.value(C::TheCeaselessExpanse, Side::Opponent), 1);
    // 重连重发一遍 `CANT_PLAY`，不再减
    g.set(id, GameTag::CantPlay, 0);
    g.tag(id, GameTag::CantPlay, 1);
    g.mine(C::TheCeaselessExpanse, true, "1", 1, &[icon]);
    // 没被反制的照算，奥秘也算打出
    g.play(YETI, OPP);
    let secret = g.put(cards::EX1_287, OPP, Zone::Hand);
    g.zone(secret, Zone::Secret);
    g.mine(C::TheCeaselessExpanse, true, "3", 3, &[icon]);
    g.tag(secret, GameTag::CantPlay, 1);
    g.mine(C::TheCeaselessExpanse, true, "2", 2, &[icon]);
}

#[test]
fn ceaseless_expanse_keeps_draws_and_deaths() {
    let mut g = Game::new();
    let n = |g: &Game| g.counters.value(C::TheCeaselessExpanse, Side::Player);
    // 抽到、死掉、烧掉的都不是打出：同一个实体上写 `CANT_PLAY` 也不撤
    let drawn = g.put(YETI, ME, Zone::Deck);
    g.zone(drawn, Zone::Hand);
    g.tag(drawn, GameTag::CantPlay, 1);
    assert_eq!(n(&g), 1);
    let died = g.put(YETI, OPP, Zone::Play);
    g.zone(died, Zone::Graveyard);
    g.tag(died, GameTag::CantPlay, 1);
    assert_eq!(n(&g), 2);
    // 别的牌被反制、而它自己的打出没数到（对手的法术在触发块里才亮明）：不撤上一张
    g.play(YETI, ME);
    let spell = g.put(cards::CS2_032, OPP, Zone::Hand);
    g.start("TRIGGER", cards::TSC_032);
    g.zone(spell, Zone::Play);
    g.tag(spell, GameTag::CantPlay, 1);
    g.end();
    assert_eq!(n(&g), 3);
}

/// 打出块里不是「打出」的换区：烧掉、弃掉、进除外区、重连重发。
fn other_moves_in_a_play_block(g: &mut Game, card: CardIdx, owner: i64) {
    for (from, to) in [
        (Zone::Deck, Zone::Graveyard),
        (Zone::Hand, Zone::Graveyard),
        (Zone::Deck, Zone::Setaside),
        (Zone::Deck, Zone::Hand),
        (Zone::Play, Zone::Graveyard),
        (Zone::Invalid, Zone::Play),
    ] {
        let id = g.put(card, owner, from);
        g.start("PLAY", YETI);
        g.zone(id, to);
        g.end();
    }
}

#[test]
fn tendril_and_pogo_count_only_plays_from_hand() {
    for (c, class) in [
        (C::ChaoticTendril, CardClass::Mage),
        (C::PogoHopper, CardClass::Rogue),
    ] {
        let icon = c.spec().display_card;
        let mut g = Game::new().against(class);
        let values = |g: &Game| [Side::Player, Side::Opponent].map(|s| g.counters.value(c, s));
        g.play(icon, ME);
        g.play(icon, OPP);
        g.play(icon, OPP);
        assert_eq!(values(&g), [1, 2], "{c:?}");
        // 打出块里别的换区不算（旧版每次都加一）
        other_moves_in_a_play_block(&mut g, icon, ME);
        other_moves_in_a_play_block(&mut g, icon, OPP);
        assert_eq!(values(&g), [1, 2], "{c:?}");
        // 被反制的不算（旧版进战场、移进除外区各加一次）
        let id = g.put(icon, ME, Zone::Hand);
        g.play_countered(id, icon);
        assert_eq!(values(&g), [1, 2], "{c:?}");
    }
}

#[test]
fn timethief_rafaam_counts_only_plays_from_hand() {
    let icon = cards::TIME_005;
    let (tiny, green) = (cards::TIME_005t1, cards::TIME_005t2);
    let mut g = Game::new().knowing(&[icon]);
    // 烧掉、弃掉的没打过（旧版算）
    other_moves_in_a_play_block(&mut g, tiny, ME);
    g.mine(C::TimethiefRafaam, true, "0", 0, &[]);
    let played = g.play(tiny, ME);
    g.mine(C::TimethiefRafaam, true, "1", 1, &[tiny]);
    // 打过的弹回手里再打、这次被反制：先前那次仍算
    g.set(played, GameTag::Zone, i64::from(Zone::Hand.to_u32()));
    g.play_countered(played, tiny);
    g.mine(C::TimethiefRafaam, true, "1", 1, &[tiny]);
    // 被反制的不算，也不列出来；之后真打出来再算
    let id = g.put(green, ME, Zone::Hand);
    g.play_countered(id, green);
    g.mine(C::TimethiefRafaam, true, "1", 1, &[tiny]);
    g.play(green, ME);
    g.mine(C::TimethiefRafaam, true, "2", 2, &[tiny, green]);
}
