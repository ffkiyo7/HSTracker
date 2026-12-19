//! 实体数据（12-12 拍板方案 C：对局数据类型归 `hs-model`，状态机归 `hs-engine`）。
//!
//! 纯值：`Clone` 即完整深拷贝，`PartialEq` 逐字段比较；只带简单读写方法，不含日志解析与卡牌特例。

use hs_carddb::{CardIdx, CardSet, CardType, DbfId, GameTag, cards};

use crate::{CardMark, CardMarkInputs, EntityCardRef, ExtraInfo, Zone};

/// `CardIds.NonCollectible.Neutral.TheCoinBasic`
const THE_COIN: CardIdx = cards::GAME_005;
/// `CardIds.Collectible.Warrior.FromTheDepths`
const FROM_THE_DEPTHS: CardIdx = cards::TSC_940;
/// `CardIds.Collectible.Druid.Waveshaping`
const WAVESHAPING: CardIdx = cards::TIME_701;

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

/// `info.storedCardIds` 的一项。旧版全是字符串：卡 id，或（对手的 Fizzle 快照里）还没公开的手牌实体 id。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredCard {
    /// 卡。
    Card(EntityCardRef),
    /// 还不知道是什么的实体。
    Entity(u32),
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

    fn zone_value(&self) -> i64 {
        match self.tag(GameTag::FakeZone) {
            fake if fake > 0 => fake,
            _ => self.tag(GameTag::Zone),
        }
    }

    /// `isInZone(zone:)`：有 `FAKE_ZONE` 时以它为准。
    pub fn is_in_zone(&self, zone: Zone) -> bool {
        self.zone_value() == i64::from(zone.to_u32())
    }

    /// 当前所在区（口径同 [`Self::is_in_zone`]，要判好几个区时只查一次标签）。
    pub fn current_zone(&self) -> Zone {
        Zone::from_u32(u32::try_from(self.zone_value()).unwrap_or(0))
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
        self.card.is(THE_COIN) || (self.is_spell() && self.tag(GameTag::CoinCard) == 1)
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
        self.has(GameTag::Dredge) || self.card.is_any(&[FROM_THE_DEPTHS, WAVESHAPING])
    }

    /// `isPlayableHero`。
    pub fn is_playable_hero(&self) -> bool {
        self.is_hero()
            && self
                .card
                .card()
                .is_some_and(|c| c.collectible() && c.set() != Some(CardSet::HeroSkins))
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

    /// `isLocation`。
    pub fn is_location(&self) -> bool {
        self.card_type_is(CardType::Location)
    }

    /// `isPlayableCard`：能从手牌打出去的牌。
    pub fn is_playable_card(&self) -> bool {
        self.is_minion()
            || self.is_location()
            || self.is_spell()
            || self.is_weapon()
            || self.is_playable_hero()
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
