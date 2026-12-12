//! `GameState` 与实体值语义（T2-05 §3.1）。
//!
//! 全部类型都是纯值：`Clone` 即完整深拷贝，`PartialEq` 逐字段比较；没有 `Rc` / `RefCell` /
//! 侧挂可变缓存，检查点回滚直接 `clone()` 整个 [`GameState`]。

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use hs_carddb::DbfId;
use hs_model::{
    CardMark, CardMarkInputs, CardType, EntityCardRef, ExtraInfo, GameTag, LogTime, Zone,
};

use crate::block::BlockStack;
use crate::cards;
use crate::tag_actions::QueuedTagAction;

/// 旧版 `UNKNOWN HUMAN PLAYER`（匿名对手的名字）。
pub const UNKNOWN_HUMAN_PLAYER: &str = "UNKNOWN HUMAN PLAYER";

/// 我方 / 对手。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// 我方
    Player,
    /// 对手
    Opponent,
}

impl Side {
    /// 另一方。
    pub const fn other(self) -> Self {
        match self {
            Self::Player => Self::Opponent,
            Self::Opponent => Self::Player,
        }
    }
}

/// `GuessedCardState`：卡 id 是不是猜出来的。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuessedCardState {
    /// 日志直接给出。
    #[default]
    None,
    /// 猜的（对手没有公开过）。
    Guessed,
    /// 已公开。
    Revealed,
}

/// 牌库里的位置（`DeckLocation`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeckLocation {
    /// 随机洗入
    #[default]
    Unknown,
    /// 顶部
    Top,
    /// 底部
    Bottom,
}

/// `info.storedCardIds` 的一项。旧版全是字符串：卡 id，或（对手的 Fizzle 快照里）还没公开的手牌实体 id。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredCard {
    /// 卡。
    Card(EntityCardRef),
    /// 还不知道是什么的实体。
    Entity(u32),
}

/// 当前块预计会生成的一张牌（`knownCardIds` 的元组）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownCard {
    /// 卡；[`EntityCardRef::None`] 表示只知道是某实体的复制品。
    pub card: EntityCardRef,
    /// 位置。
    pub location: DeckLocation,
    /// 复制自哪个实体（旧版 `copyOfCardId`，-1 表示当时对手没有手牌）。
    pub copy_of: Option<i64>,
    /// 附加信息取自哪个实体（旧版存 `EntityInfo` 引用，用到时才读）。
    pub info_of: Option<u32>,
}

/// 推测在牌库里的牌（`PredictedCard`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PredictedCard {
    /// 卡。
    pub card: EntityCardRef,
    /// 从哪一回合起。
    pub turn: i64,
    /// 是否衍生。
    pub is_created: bool,
}

/// 被高弗雷烧进虚空的一张牌（`GodfreyOverdrawnCard`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GodfreyCard {
    /// 虚空里新建的隐藏实体。
    pub new_entity_id: Option<u32>,
    /// 它复制自哪个实体。
    pub copied_entity_id: Option<u32>,
    /// 已经回手（对手的牌还没公开）。
    pub returned_to_hand: bool,
}

/// 选择面板的一次选择（`ChoicesHandler.OfferedChoice` / `CompletedChoice`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfferedChoice {
    /// 选择 id。
    pub id: u32,
    /// 选择方 `PlayerID`。
    pub player_id: i64,
    /// `ChoiceType=GENERAL`（发现 / 感知宝珠等；换牌不看）。
    pub is_general: bool,
    /// 来源实体（没有则 1，照抄旧版）。
    pub source_entity_id: u32,
    /// 给出的选项。
    pub offered: Vec<u32>,
    /// 选中的。
    pub chosen: Vec<u32>,
}

/// 正在读的选择段落（`ChoicesHandler._tmpChoice`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingChoice {
    /// 正在读给出的选项。
    Offering(OfferedChoice),
    /// 正在读选中的结果。
    Choosing(OfferedChoice),
}

/// 旧版 `EntityInfo`（`EntityInfo.swift`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityInfo {
    /// 首次离开 / 进入的有效区域（`zoneChange` 锁存）。
    pub original_zone: Option<Zone>,
    /// 首次 `CONTROLLER` 赋值（`controllerChange` 里 `prevValue <= 0`）。
    pub original_controller: i64,
    /// 由效果生成。
    pub created: bool,
    /// 被弃掉 / 烧掉 / 移出牌库。
    pub discarded: bool,
    /// 回到手牌或牌库。
    pub returned: bool,
    /// 对我方隐藏。
    pub hidden: bool,
    /// 换牌换掉。
    pub mulliganed: bool,
    /// 开局前就在坟场（`Souleater's Scythe`）。
    pub in_graveyard_at_start_of_game: bool,
    /// 还有排队中的创建期标签动作。
    pub has_outstanding_tag_changes: bool,
    /// 在历史栏里揭示过（旧版只有写 `false` 的地方，照抄）。
    pub revealed_on_history: bool,
    /// 牌库位置标记：正数在顶（越大越靠顶），负数在底（越小越靠底），0 未知。
    pub deck_index: i64,
    /// `TRANSFORMED_FROM_CARD` 对应的卡（`set(originalCardId:)`）。
    pub original_card: EntityCardRef,
    /// `SHOW_ENTITY` / `CHANGE_ENTITY` 之前的卡。
    pub card_before_reveal: EntityCardRef,
    /// `CHANGE_ENTITY` 前是否已是 created。
    pub original_entity_was_created: Option<bool>,
    latest_card: Option<EntityCardRef>,
    /// 把它抽上来的实体（对手抽牌）。
    pub drawer_id: Option<u32>,
    /// 最近一次换区的回合。
    pub turn: i64,
    /// 打出时 `GameEntity` 的 `TURN` 原始值。
    pub turn_played: Option<i64>,
    /// 已知的减费。
    pub cost_reduction: i64,
    /// 卡 id 是不是猜的。
    pub guessed_card_state: GuessedCardState,
    /// 对手的开局效果，等换牌结束再公开。
    pub pending_start_of_game_reveal: bool,
    /// 存着的牌（Fizzle 快照、星舰部件、灵质处决等）。
    pub stored_cards: Vec<StoredCard>,
    /// 复制自哪个实体（`copyOfCardId`）。
    pub copy_of: Option<i64>,
    /// 进场次序（双方共用计数）。
    pub board_order: Option<u32>,
    /// 伊辛迪奥斯计数（`storedExtraInfo`；拼装牌的两半由标签现算，见 [`Entity::extra_info`]）。
    pub stored_extra_info: ExtraInfo,
    /// 已锻造。
    pub forged: bool,
    /// 碎片已合成。
    pub shatter_combined: bool,
    /// 准备层数。
    pub prepared: i64,
}

/// 一个实体（`Entity.swift`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity {
    /// 实体 id。
    pub id: u32,
    /// 名字（只有 `GameEntity` 与玩家实体会有）。
    pub name: Option<Box<str>>,
    /// 卡（未知为 [`EntityCardRef::None`]）。
    pub card: EntityCardRef,
    /// 动态标签表：按 `GameTag` 数值升序，值统一 `i64`（12-07 拍板）。
    tags: Vec<(GameTag, i64)>,
    /// 附加信息。
    pub info: EntityInfo,
    /// Fork 锁存：效果洗入牌库的复制品（`markShuffledIntoDeck`）。
    pub was_shuffled_into_deck: bool,
    /// Fork 锁存：开局阶段直接创建进 SETASIDE（`markSetAsideAtSetup`）。
    pub was_set_aside_at_setup: bool,
    /// Fork 锁存：进入战场时的卡（`updateZoneLatches`）。
    pub card_on_entering_play: Option<EntityCardRef>,
}

impl Entity {
    /// 新实体（旧版 `Entity(id:)`）。
    pub fn new(id: u32) -> Self {
        Self {
            id,
            name: None,
            card: EntityCardRef::None,
            tags: Vec::new(),
            info: EntityInfo::default(),
            was_shuffled_into_deck: false,
            was_set_aside_at_setup: false,
            card_on_entering_play: None,
        }
    }

    fn tag_pos(&self, tag: GameTag) -> Result<usize, usize> {
        let key = tag.to_u32();
        self.tags.binary_search_by_key(&key, |(t, _)| t.to_u32())
    }

    /// `entity[tag]`（没有则 0）。
    pub fn tag(&self, tag: GameTag) -> i64 {
        match self.tag_pos(tag) {
            Ok(i) => self.tags[i].1,
            Err(_) => 0,
        }
    }

    /// `entity[tag] = value`。
    pub fn set_tag(&mut self, tag: GameTag, value: i64) {
        match self.tag_pos(tag) {
            Ok(i) => self.tags[i].1 = value,
            Err(i) => self.tags.insert(i, (tag, value)),
        }
    }

    /// 全部标签（按数值升序）。
    pub fn tags(&self) -> &[(GameTag, i64)] {
        &self.tags
    }

    /// `has(tag:)`：值 > 0。
    pub fn has(&self, tag: GameTag) -> bool {
        self.tag(tag) > 0
    }

    /// `isInZone(zone:)`。
    pub fn is_in_zone(&self, zone: Zone) -> bool {
        self.tag(GameTag::Zone) == i64::from(zone.to_u32())
    }

    /// `zonePosition`。
    pub fn zone_position(&self) -> i64 {
        match self.tag(GameTag::FakeZonePosition) {
            fake if fake > 0 => fake,
            _ => self.tag(GameTag::ZonePosition),
        }
    }

    /// `isControlled(by:)`。
    pub fn is_controlled_by(&self, controller: i64) -> bool {
        let lettuce = self.tag(GameTag::LettuceController);
        if lettuce > 0 {
            return lettuce == controller;
        }
        if self.has(GameTag::Controller) {
            self.tag(GameTag::Controller) == controller
        } else {
            false
        }
    }

    /// `hasCardId`：卡 id 非空白。
    pub fn has_card_id(&self) -> bool {
        !self.card.is_none()
    }

    /// `info.latestCardId`：没单独记过就是当前卡。
    pub fn latest_card(&self) -> &EntityCardRef {
        self.info.latest_card.as_ref().unwrap_or(&self.card)
    }

    /// 设置 `info.latestCardId`。
    pub fn set_latest_card(&mut self, card: EntityCardRef) {
        self.info.latest_card = Some(card);
    }

    /// `clearCardId()`（Immolate 烧掉的牌）。
    pub fn clear_card(&mut self) {
        self.card = EntityCardRef::None;
        self.info.original_card = EntityCardRef::None;
        self.info.latest_card = None;
    }

    /// `info.stolen`。
    pub fn is_stolen(&self) -> bool {
        self.info.original_controller > 0
            && self.info.original_controller != self.tag(GameTag::Controller)
    }

    /// `isTheCoin`。
    pub fn is_the_coin(&self) -> bool {
        self.card.is(cards::THE_COIN) || (self.is_spell() && self.tag(GameTag::CoinCard) == 1)
    }

    /// `info.cardMark`。
    pub fn card_mark(&self) -> CardMark {
        CardMarkInputs {
            hidden: self.info.hidden,
            drawn_by_entity: self.info.drawer_id.is_some(),
            mulliganed: self.info.mulliganed,
            forged: self.info.forged,
            prepared: self.info.prepared > 0,
            shatter_combined: self.info.shatter_combined,
            shattered: self.has(GameTag::Shattered),
            is_coin: self.is_the_coin(),
            returned: self.info.returned,
            created_or_stolen: self.info.created || self.is_stolen(),
        }
        .mark()
    }

    /// `info.extraInfo`：存着的优先，否则由标签现算拼装牌的两半（`AssembledHalves.fromEntity`）。
    pub fn extra_info(&self) -> ExtraInfo {
        if self.info.stored_extra_info != ExtraInfo::None {
            return self.info.stored_extra_info;
        }
        let first = self.tag(GameTag::CraftableFirstHalfDbid);
        let second = self.tag(GameTag::CraftableSecondHalfDbid);
        // 1 是拼装界面上的待选实体，不是成品。
        if first == 1 || second == 1 || (first <= 1 && second <= 1) {
            return ExtraInfo::None;
        }
        let half = |v: i64| {
            DbfId(if v > 1 {
                u32::try_from(v).unwrap_or(0)
            } else {
                0
            })
        };
        ExtraInfo::Assembled {
            first_half_dbf_id: half(first),
            second_half_dbf_id: half(second),
        }
    }

    /// `hasDredge`。
    pub fn has_dredge(&self) -> bool {
        self.has(GameTag::Dredge)
            || self
                .card
                .is_any(&[cards::FROM_THE_DEPTHS, cards::WAVESHAPING])
    }

    /// `isPlayableHero`。
    pub fn is_playable_hero(&self) -> bool {
        self.is_hero()
            && self
                .card
                .card()
                .is_some_and(|c| c.collectible() && c.set() != Some(hs_carddb::CardSet::HeroSkins))
    }

    fn card_type_is(&self, t: CardType) -> bool {
        self.tag(GameTag::Cardtype) == i64::from(t.to_u32())
    }

    /// `isHero`。
    pub fn is_hero(&self) -> bool {
        self.card_type_is(CardType::Hero)
    }

    /// `isHeroPower`。
    pub fn is_hero_power(&self) -> bool {
        self.card_type_is(CardType::HeroPower)
    }

    /// `isEnchantment`。
    pub fn is_enchantment(&self) -> bool {
        self.card_type_is(CardType::Enchantment)
    }

    /// `isMinion`。
    pub fn is_minion(&self) -> bool {
        self.has(GameTag::Cardtype) && self.card_type_is(CardType::Minion)
    }

    /// `isWeapon`。
    pub fn is_weapon(&self) -> bool {
        self.card_type_is(CardType::Weapon)
    }

    /// `isSpell`。
    pub fn is_spell(&self) -> bool {
        self.card_type_is(CardType::Spell)
    }

    /// `isSecret`。
    pub fn is_secret(&self) -> bool {
        self.has(GameTag::Secret)
    }

    /// `info.getCreatorId()`。旧版最后还兜底 `info.creatorId`，但那个字段只有 `createInSecret` 会写、
    /// 而唯一带来源的调用（手牌 → 奥秘区）走不到它，恒为 nil，不移植。
    pub fn creator_id(&self) -> i64 {
        if self.info.hidden {
            return 0;
        }
        let mut id = self.tag(GameTag::DisplayedCreator);
        if id == 0 {
            id = self.tag(GameTag::Creator);
        }
        id
    }

    /// 估算堆内存（字节），供检查点环内存摸底；确定性，只看容量与长度。
    pub fn heap_bytes(&self) -> usize {
        let c = |b: &Option<EntityCardRef>| b.as_ref().map_or(0, EntityCardRef::heap_bytes);
        self.tags.capacity() * size_of::<(GameTag, i64)>()
            + self.card.heap_bytes()
            + self.name.as_ref().map_or(0, |s| s.len())
            + c(&self.card_on_entering_play)
            + self.info.original_card.heap_bytes()
            + self.info.card_before_reveal.heap_bytes()
            + c(&self.info.latest_card)
            + self.info.stored_cards.capacity() * size_of::<StoredCard>()
    }
}

/// 实体表：按 id 直接寻址的紧凑数组，按 id 升序遍历即 O(N)，`Clone` 为连续内存拷贝。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityArena {
    slots: Vec<Option<Entity>>,
    len: usize,
}

impl EntityArena {
    /// 取实体。
    pub fn get(&self, id: u32) -> Option<&Entity> {
        self.slots.get(id as usize).and_then(Option::as_ref)
    }

    /// 取可变实体。
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Entity> {
        self.slots.get_mut(id as usize).and_then(Option::as_mut)
    }

    /// 按 `i64` id 取（日志里的 tag 值），负数或越界为 `None`。
    pub fn get_i64(&self, id: i64) -> Option<&Entity> {
        u32::try_from(id).ok().and_then(|id| self.get(id))
    }

    /// 是否存在。
    pub fn contains(&self, id: u32) -> bool {
        self.get(id).is_some()
    }

    /// 插入或覆盖。
    pub fn insert(&mut self, entity: Entity) {
        let i = entity.id as usize;
        if i >= self.slots.len() {
            self.slots.resize_with(i + 1, || None);
        }
        if self.slots[i].is_none() {
            self.len += 1;
        }
        self.slots[i] = Some(entity);
    }

    /// 不存在则插入 `Entity::new(id)`，返回可变引用。
    pub fn get_or_insert(&mut self, id: u32) -> &mut Entity {
        if !self.contains(id) {
            self.insert(Entity::new(id));
        }
        self.slots[id as usize].as_mut().expect("刚插入")
    }

    /// 清空。
    pub fn clear(&mut self) {
        self.slots.clear();
        self.len = 0;
    }

    /// 实体数。
    pub fn len(&self) -> usize {
        self.len
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 按 `i64` id 取可变实体。
    pub fn get_i64_mut(&mut self, id: i64) -> Option<&mut Entity> {
        u32::try_from(id).ok().and_then(|id| self.get_mut(id))
    }

    /// 按 id 升序遍历（可变）。
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Entity> + '_ {
        self.slots.iter_mut().filter_map(Option::as_mut)
    }

    /// 按 id 升序遍历。
    pub fn iter(&self) -> impl Iterator<Item = &Entity> + '_ {
        self.slots.iter().filter_map(Option::as_ref)
    }

    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        self.slots.capacity() * size_of::<Option<Entity>>()
            + self.iter().map(Entity::heap_bytes).sum::<usize>()
    }
}

/// 场景（`Mode`，`LoadingScreen` 的 `prevMode` / `currMode`）。只区分对局逻辑用得到的几个。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Mode {
    /// `INVALID` 或未知
    #[default]
    Invalid,
    /// `GAMEPLAY`
    Gameplay,
    /// `HUB`
    Hub,
    /// `TOURNAMENT`
    Tournament,
    /// `ADVENTURE`
    Adventure,
    /// 其余场景（小写原文）
    Other(Box<str>),
}

impl Mode {
    /// 照抄 `Mode(rawValue: name.lowercased()) ?? .invalid`（其余场景保留原文）。
    pub fn from_log_name(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "invalid" | "" => Self::Invalid,
            "gameplay" => Self::Gameplay,
            "hub" => Self::Hub,
            "tournament" => Self::Tournament,
            "adventure" => Self::Adventure,
            _ => Self::Other(lower.into_boxed_str()),
        }
    }
}

/// 局末结果（`GameResult`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameResult {
    /// `unknown`
    #[default]
    Unknown,
    /// `win`
    Win,
    /// `loss`
    Loss,
    /// `draw`
    Draw,
}

impl GameResult {
    /// Oracle 里的写法（`"\(game.gameResult)".uppercased()`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "UNKNOWN",
            Self::Win => "WIN",
            Self::Loss => "LOSS",
            Self::Draw => "DRAW",
        }
    }
}

/// 一方玩家（`Player.swift`）。旧版持有 `Entity` 引用的列表在这里存实体 id，用时再查。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerState {
    /// `PlayerID`（`reset()` 后为 -1）。
    pub id: i64,
    /// 玩家名（`reset()` 后为空串）。
    pub name: Box<str>,
    /// 疲劳值。
    pub fatigue: i64,
    /// `originalClass`（`reset()` 时取绑定卡组职业，`set(playerHero:)` 取英雄职业）。
    pub original_class: Option<Box<str>>,
    /// 开局英雄（`set(playerHero:)`）。
    pub hero_card: EntityCardRef,
    /// Splendiferous Whizbang。
    pub is_playing_whizbang: bool,
    /// 推测在牌库里的牌（`inDeckPredictions`）。
    pub predicted_cards: Vec<PredictedCard>,
    /// 本回合打出的牌。
    pub cards_played_this_turn: Vec<u32>,
    /// 上回合打出的牌。
    pub cards_played_last_turn: Vec<u32>,
    /// 本局打出的牌。
    pub cards_played_this_match: Vec<u32>,
    /// 本局施放的法术。
    pub spells_played: Vec<u32>,
    /// 以己方角色为目标的法术。
    pub spells_played_on_friendly: Vec<u32>,
    /// 以对方角色为目标的法术。
    pub spells_played_on_enemy: Vec<u32>,
    /// 本局死亡的随从（按死亡顺序）。
    pub dead_minions: Vec<u32>,
    /// 触发过的奥秘。
    pub secrets_triggered: Vec<u32>,
    /// 从手牌弃掉的牌。
    pub discarded_from_hand: Vec<u32>,
    /// 起手牌（换牌后）。
    pub starting_hand: Vec<u32>,
    /// 发射过的星舰（星舰后面跟它的部件）。
    pub launched_starships: Vec<EntityCardRef>,
    /// 用过的法术派系（`SPELL_SCHOOL` 原始值）。
    pub played_spell_schools: BTreeSet<u32>,
    /// 触发过的亡语随从数。
    pub deathrattles_played: u32,
    /// 使用英雄技能次数。
    pub hero_power_count: u32,
    /// 打出的波戈跳跳蛙数。
    pub pogo_hopper_played: u32,
    /// 圣契减费。
    pub libram_reduction: i64,
    /// 深渊诅咒层数。
    pub abyssal_curse: i64,
    /// 上一张抽到的牌。
    pub last_drawn_card: Option<EntityCardRef>,
    /// 牌组里有死亡骑士游客。
    pub has_death_knight_tourist: bool,
    /// 用过的英雄技能（只记我方）。
    pub past_hero_powers: Vec<EntityCardRef>,
    /// 指挥官碧阿崔克丝开局建出的实体。
    pub beatrix_entity_ids: BTreeSet<u32>,
    /// 高弗雷虚空里的牌。
    pub godfrey_cards: Vec<GodfreyCard>,
}

impl PlayerState {
    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        let ids = [
            &self.cards_played_this_turn,
            &self.cards_played_last_turn,
            &self.cards_played_this_match,
            &self.spells_played,
            &self.spells_played_on_friendly,
            &self.spells_played_on_enemy,
            &self.dead_minions,
            &self.secrets_triggered,
            &self.discarded_from_hand,
            &self.starting_hand,
        ];
        ids.iter().map(|v| v.capacity() * 4).sum::<usize>()
            + self.predicted_cards.capacity() * size_of::<PredictedCard>()
            + (self.launched_starships.capacity() + self.past_hero_powers.capacity())
                * size_of::<EntityCardRef>()
            + self.godfrey_cards.capacity() * size_of::<GodfreyCard>()
    }
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            id: -1,
            name: Box::from(""),
            fatigue: 0,
            original_class: None,
            hero_card: EntityCardRef::None,
            is_playing_whizbang: false,
            predicted_cards: Vec::new(),
            cards_played_this_turn: Vec::new(),
            cards_played_last_turn: Vec::new(),
            cards_played_this_match: Vec::new(),
            spells_played: Vec::new(),
            spells_played_on_friendly: Vec::new(),
            spells_played_on_enemy: Vec::new(),
            dead_minions: Vec::new(),
            secrets_triggered: Vec::new(),
            discarded_from_hand: Vec::new(),
            starting_hand: Vec::new(),
            launched_starships: Vec::new(),
            played_spell_schools: BTreeSet::new(),
            deathrattles_played: 0,
            hero_power_count: 0,
            pogo_hopper_played: 0,
            libram_reduction: 0,
            abyssal_curse: 0,
            last_drawn_card: None,
            has_death_knight_tourist: false,
            past_hero_powers: Vec::new(),
            beatrix_entity_ids: BTreeSet::new(),
            godfrey_cards: Vec::new(),
        }
    }
}

/// 排队中的回合开始（`PlayerTurn`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerTurn {
    /// 是否我方。
    pub is_player: bool,
    /// 回合号。
    pub turn: i64,
}

/// 延迟检查（对齐 `OfflineReplay` 的 deferred / postponed 两个队列；纯值，不放闭包）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeferredCheck {
    /// `drainTurnQueueOffline`（`turn_queue_deferred_to_top_block_end`）。
    DrainTurnQueue,
    /// `setHeroOffline(id)`（`hero_assignment_deferred_to_top_block_end`）。
    SetHero(u32),
}

/// 绑定的卡组（`BoundDeck` 的纯值投影，`deckMismatch` 只用到卡 id）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeckSpec {
    /// 职业（小写原文，`reset()` 时写进 `player.originalClass`）。
    pub player_class: Box<str>,
    /// 主卡表的卡 id。
    pub cards: Vec<Box<str>>,
    /// 全部备牌的卡 id。
    pub sideboard_cards: Vec<Box<str>>,
}

/// 排队阶段（`FindGameState`，原文保留）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindGameState(pub Box<str>);

/// 对局中的模式信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InGameInfo {
    /// 进入对局前的场景。
    pub mode: Mode,
    /// 日志 `GameType=`（未知为 `GT_UNKNOWN`）。
    pub game_type: Box<str>,
    /// 日志 `FormatType=`（未知为 `FT_UNKNOWN`）。
    pub format_type: Box<str>,
}

/// 互斥会话态（blueprint §6.2，取代旧版 `QueueEvents.isInQueue` 布尔）。
///
/// 对局解析路径只通过 [`SessionState::in_game`] 读 `InGame` 态；排队态的字段在类型上无法被对局逻辑拿到。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SessionState {
    /// 菜单 / 空闲。
    #[default]
    Idle,
    /// 排队中。
    InQueue {
        /// 排队阶段。
        find_game_state: FindGameState,
        /// 排队时选的卡组。
        deck: Option<DeckSpec>,
    },
    /// 对局中。
    InGame(InGameInfo),
}

impl SessionState {
    /// 对局中才有值。
    pub fn in_game(&self) -> Option<&InGameInfo> {
        match self {
            Self::InGame(info) => Some(info),
            _ => None,
        }
    }

    /// 是否排队中。
    pub fn is_in_queue(&self) -> bool {
        matches!(self, Self::InQueue { .. })
    }
}

/// `PowerGameStateParser` 自身的状态（`Game.reset()` 不清，只有 PowerTaskList `CREATE_GAME` 清）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParserState {
    /// 区块栈（`currentBlock`）。
    pub blocks: BlockStack,
    /// `maxBlockId`。
    pub max_block_id: u32,
    /// `currentEntityId`。
    pub current_entity_id: u32,
    /// 按名字暂存、还没对上实体的标签（`tmpEntities`）。
    pub tmp_entities: Vec<Entity>,
    /// 创建期标签延迟动作队列（`creationTagActionQueue`，纯值）。
    pub queue: VecDeque<QueuedTagAction>,
    /// `gameStateIsInsideMetaDataHistoryTarget`。
    pub in_meta_history_target: bool,
    /// `gameStateIsInsideMetaDataBurnedCard`。
    pub in_meta_burned_card: bool,
}

/// 卡牌特例的跨块状态（`Game` 上的零散字段，全部随 `Game.reset()` 清零）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CardHookState {
    /// 每个块预计生成的牌（`knownCardIds`，键为块 id，先进先出）。
    pub known_cards: BTreeMap<u32, Vec<KnownCard>>,
    /// 牌库位置计数（`dredgeCounter`，越大越新）。
    pub dredge_counter: i64,
    /// 进场次序计数。
    pub board_order_counter: u32,
    /// 上一张从手牌打出的实体（`lastCardPlayed`）。
    pub last_card_played: u32,
    /// 对手最近一次发现选中的实体（`lastEntityChosenOnDiscover`）。
    pub last_discover_choice: i64,
    /// 变色龙卡米洛斯变形揭示的手牌（实体, 卡）。
    pub chameleos_reveal: Option<(u32, EntityCardRef)>,
    /// 对手打出了三角测量。
    pub triangulate_played: bool,
    /// 灵质处决消灭的随从（键为 `PlayerID`）。
    pub slimed_minions: BTreeMap<i64, Vec<EntityCardRef>>,
    /// 本局进过场的随从（卡, 控制者），按进场顺序。
    pub minions_in_play: Vec<(EntityCardRef, i64)>,
    /// 抽到的疫病（栈）。
    pub last_plague_drawn: Vec<EntityCardRef>,
    /// 已处理过发射的块。
    pub starship_launch_block_ids: Vec<u32>,
    /// 牌组里混进对方牌的一方（阿扎莉娜，存原始控制者）。
    pub controllers_with_deck_copied_from_enemy: BTreeSet<i64>,
    /// 我方本回合用过英雄技能。
    pub player_used_hero_power: bool,
    /// 对手本回合用过英雄技能。
    pub opponent_used_hero_power: bool,
    /// 日志玩家名 → `PlayerID`。
    pub player_ids_by_name: Vec<(Box<str>, i64)>,
    /// 已读到的选择（`choicesById`）。
    pub choices: BTreeMap<u32, OfferedChoice>,
    /// 正在读的选择。
    pub pending_choice: Option<PendingChoice>,
}

impl CardHookState {
    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        self.known_cards
            .values()
            .map(|v| v.capacity() * size_of::<KnownCard>() + size_of::<(u32, Vec<KnownCard>)>())
            .sum::<usize>()
            + self.minions_in_play.capacity() * size_of::<(EntityCardRef, i64)>()
            + self.choices.len() * size_of::<(u32, OfferedChoice)>()
            + self
                .choices
                .values()
                .map(|c| (c.offered.capacity() + c.chosen.capacity()) * 4)
                .sum::<usize>()
    }
}

/// 引擎的完整状态：`(GameState, InputEvent) -> GameState`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameState {
    /// 实体表（`game.entities`）。
    pub entities: EntityArena,
    /// 我方。
    pub player: PlayerState,
    /// 对手。
    pub opponent: PlayerState,
    /// 解析器状态。
    pub parser: ParserState,
    /// 卡牌特例状态。
    pub hooks: CardHookState,
    /// 局末结果。
    pub game_result: GameResult,
    /// 投降。
    pub was_conceded: bool,
    /// `gameEnded`（初值 true，`gameStart` 置 false）。
    pub game_ended: bool,
    /// `isInMenu`（初值 true）。
    pub is_in_menu: bool,
    /// `handledGameEnd`。
    pub handled_game_end: bool,
    /// `setupDone`。
    pub setup_done: bool,
    /// `gameTriggerCount`。
    pub game_trigger_count: i64,
    /// `joustReveals`。
    pub joust_reveals: i64,
    /// `lastId`。
    pub last_id: u32,
    /// `lastPlayBlockTime`。
    pub last_play_block_time: Option<LogTime>,
    /// `lastGameStartTimestamp`。
    pub last_game_start_time: Option<LogTime>,
    /// `currentMode`。
    pub current_mode: Option<Mode>,
    /// `previousMode`。
    pub previous_mode: Option<Mode>,
    /// `GameState.DebugPrintGame` 的 `GameType=`（GameState `CREATE_GAME` 清空，`reset()` 不清）。
    pub log_game_type: Option<Box<str>>,
    /// `FormatType=`。
    pub log_format_type: Option<Box<str>>,
    /// `BuildNumber=`。
    pub build_number: i64,
    /// `parsedBuildNumber`。
    pub parsed_build_number: bool,
    /// `playersDeterminedFromLog`。
    pub players_determined_from_log: bool,
    /// MatchInfo / 日志确定的双方 id（`(我方, 对手)`）。
    pub resolved_player_ids: Option<(i64, i64)>,
    /// 首张可见手牌推断出的我方 id（Q9 硬断言用）。
    pub hand_inferred_player_id: Option<u8>,
    /// `lastTurnStart`。
    pub last_turn_start: [i64; 2],
    /// `turnQueue`。
    pub turn_queue: Vec<PlayerTurn>,
    /// `OfflineReplay.deferredChecks`。
    pub deferred_checks: Vec<DeferredCheck>,
    /// `OfflineReplay.postponedChecks`。
    pub postponed_checks: Vec<DeferredCheck>,
    /// 绑定的卡组（`reset()` 不清）。
    pub bound_deck: Option<DeckSpec>,
    /// 抽牌来源黑名单，升序（`RemoteConfig.draw_card_blacklist`，`reset()` 不清）：由这些牌抽上来的
    /// 对手手牌不记来源。
    pub draw_source_blacklist: Vec<DbfId>,
    /// 会话态。
    pub session: SessionState,
    /// 本局内见到的 GameState `CREATE_GAME` 次数（分段号 = 次数 - 1）。
    pub create_game_count: u32,
    /// 本行触发了 Rewind（行处理完由引擎取走）。
    pub(crate) rewind_requested: bool,
    /// 本行处理了 `STATE=COMPLETE`（行处理完由引擎取走）。
    pub(crate) game_complete_signal: bool,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            entities: EntityArena::default(),
            player: PlayerState::default(),
            opponent: PlayerState::default(),
            parser: ParserState::default(),
            hooks: CardHookState::default(),
            game_result: GameResult::Unknown,
            was_conceded: false,
            game_ended: true,
            is_in_menu: true,
            handled_game_end: false,
            setup_done: false,
            game_trigger_count: 0,
            joust_reveals: 0,
            last_id: 0,
            last_play_block_time: None,
            last_game_start_time: None,
            current_mode: None,
            previous_mode: None,
            log_game_type: None,
            log_format_type: None,
            build_number: 0,
            parsed_build_number: false,
            players_determined_from_log: false,
            resolved_player_ids: None,
            hand_inferred_player_id: None,
            last_turn_start: [0, 0],
            turn_queue: Vec::new(),
            deferred_checks: Vec::new(),
            postponed_checks: Vec::new(),
            bound_deck: None,
            draw_source_blacklist: Vec::new(),
            session: SessionState::Idle,
            create_game_count: 0,
            rewind_requested: false,
            game_complete_signal: false,
        }
    }
}

impl GameState {
    /// 一方。
    pub fn side(&self, side: Side) -> &PlayerState {
        match side {
            Side::Player => &self.player,
            Side::Opponent => &self.opponent,
        }
    }

    /// 一方（可变）。
    pub fn side_mut(&mut self, side: Side) -> &mut PlayerState {
        match side {
            Side::Player => &mut self.player,
            Side::Opponent => &mut self.opponent,
        }
    }

    /// 旧版常见写法 `entity.isControlled(by: player.id) ? player : opponent`。
    pub fn side_of(&self, e: &Entity) -> Side {
        if e.is_controlled_by(self.player.id) {
            Side::Player
        } else {
            Side::Opponent
        }
    }

    /// 实体是否由这一方控制。
    pub fn is_controlled_by_side(&self, e: &Entity, side: Side) -> bool {
        e.is_controlled_by(self.side(side).id)
    }

    /// `player.playerEntities`（该方控制、且没有排队中的创建期标签），按 id 升序。
    pub fn side_entities(&self, side: Side) -> impl Iterator<Item = &Entity> + '_ {
        let id = self.side(side).id;
        self.entities
            .iter()
            .filter(move |e| !e.info.has_outstanding_tag_changes && e.is_controlled_by(id))
    }

    /// `player.hand` / `board` / `deck` / `graveyard`…，按 id 升序。
    pub fn side_in_zone(&self, side: Side, zone: Zone) -> impl Iterator<Item = &Entity> + '_ {
        self.side_entities(side).filter(move |e| e.is_in_zone(zone))
    }

    /// `player.revealedEntities`。
    pub fn revealed_entities(&self, side: Side) -> impl Iterator<Item = &Entity> + '_ {
        let id = self.side(side).id;
        // 食魂者之镰把实体直接建在坟场：对手的不算公开，我方的等换牌结束。
        let show_start_graveyard = side == Side::Player && self.is_mulligan_done();
        self.entities.iter().filter(move |e| {
            !e.info.has_outstanding_tag_changes
                && (e.is_controlled_by(id) || e.info.original_controller == id)
                && e.has_card_id()
                && (show_start_graveyard
                    || !(e.info.in_graveyard_at_start_of_game && e.is_in_zone(Zone::Graveyard)))
        })
    }

    /// 当前分段号。
    pub fn segment(&self) -> u32 {
        self.create_game_count.saturating_sub(1)
    }

    /// 是否在块内（`currentBlock != nil`）。
    pub fn in_block(&self) -> bool {
        !self.parser.blocks.is_empty()
    }

    /// `gameEntity`：名字为 `GameEntity` 的实体。
    pub fn game_entity(&self) -> Option<&Entity> {
        self.entities
            .iter()
            .find(|e| e.name.as_deref() == Some("GameEntity"))
    }

    /// `playerEntity`：`PLAYER_ID == player.id` 的第一个实体。
    pub fn player_entity(&self) -> Option<&Entity> {
        let id = self.player.id;
        self.entities
            .iter()
            .find(|e| e.tag(GameTag::PlayerId) == id)
    }

    /// `opponentEntity`：有 `PLAYER_ID` 且不是我方的第一个实体。
    pub fn opponent_entity(&self) -> Option<&Entity> {
        let id = self.player.id;
        self.entities
            .iter()
            .find(|e| e.has(GameTag::PlayerId) && e.tag(GameTag::PlayerId) != id)
    }

    /// `entity.isPlayer(eventHandler:)`。
    pub fn is_player_entity(&self, e: &Entity) -> bool {
        e.tag(GameTag::PlayerId) == self.player.id
    }

    /// `determinedPlayers()`。
    pub fn determined_players(&self) -> bool {
        self.player.id > 0 && self.opponent.id > 0
    }

    fn log_game_type_name(&self) -> Option<&str> {
        if self.is_in_menu {
            return None;
        }
        self.log_game_type.as_deref().filter(|t| *t != "GT_UNKNOWN")
    }

    /// `isBattlegroundsMatch()`（离线只有日志 `GameType=` 可用）。
    pub fn is_battlegrounds_match(&self) -> bool {
        self.log_game_type_name()
            .is_some_and(|t| t.starts_with("GT_BATTLEGROUNDS"))
    }

    /// `isTraditionalHearthstoneMatch`。
    pub fn is_traditional_match(&self) -> bool {
        match self.log_game_type_name() {
            Some(t) => !t.starts_with("GT_BATTLEGROUNDS") && !t.starts_with("GT_MERCENARIES"),
            None => false,
        }
    }

    /// `currentGameType` 的 Oracle 写法（离线 = 日志兜底值）。
    pub fn current_game_type(&self) -> &str {
        self.log_game_type_name().unwrap_or("GT_UNKNOWN")
    }

    /// `currentFormatType` 的 Oracle 写法。
    pub fn current_format_type(&self) -> &str {
        if self.is_in_menu {
            return "FT_UNKNOWN";
        }
        self.log_format_type.as_deref().unwrap_or("FT_UNKNOWN")
    }

    /// `isMulliganDone()`。
    pub fn is_mulligan_done(&self) -> bool {
        if self.is_battlegrounds_match() {
            return true;
        }
        let done = i64::from(hs_model::Mulligan::Done.to_u32());
        let player = self.entities.iter().find(|e| self.is_player_entity(e));
        let opponent = self
            .entities
            .iter()
            .find(|e| e.has(GameTag::PlayerId) && !self.is_player_entity(e));
        match (player, opponent) {
            (Some(p), Some(o)) => {
                p.tag(GameTag::MulliganState) == done && o.tag(GameTag::MulliganState) == done
            }
            _ => false,
        }
    }

    /// `turnNumber()`。
    pub fn turn_number(&self) -> i64 {
        if !self.is_mulligan_done() {
            return 0;
        }
        match self.game_entity() {
            Some(g) => (g.tag(GameTag::Turn) + 1) / 2,
            None => 0,
        }
    }

    /// 估算堆内存（字节），供检查点环内存摸底。
    pub fn heap_bytes(&self) -> usize {
        self.entities.heap_bytes()
            + self.parser.tmp_entities.capacity() * size_of::<Entity>()
            + self
                .parser
                .tmp_entities
                .iter()
                .map(Entity::heap_bytes)
                .sum::<usize>()
            + self.parser.queue.capacity() * size_of::<QueuedTagAction>()
            + self.parser.blocks.heap_bytes()
            + self.hooks.heap_bytes()
            + self.player.heap_bytes()
            + self.opponent.heap_bytes()
            + self.turn_queue.capacity() * size_of::<PlayerTurn>()
            + (self.deferred_checks.capacity() + self.postponed_checks.capacity())
                * size_of::<DeferredCheck>()
    }
}
