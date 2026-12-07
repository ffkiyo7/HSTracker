//! `Power.log` 词法。
//!
//! 行过滤逐字照抄 `LogReaderManager.swift:99-102`：内容以 `PowerTaskList.DebugPrintPower`、
//! `GameState.`、`PowerProcessor.EndCurrentTaskList` 开头，或包含 `Begin Spectating`、
//! `Start Spectator`、`End Spectator`。
//!
//! 事件语法对照 `PowerGameStateParser.swift`（实体与标签）、`ChoicesHandler.swift`（选择）、
//! `GameInfoHandler.swift`（`DebugPrintGame`）。旧版不解析的 `DebugPrintOptions` / `SendOption` /
//! `DebugPrintPowerList` 也给出类型化事件，不进 `Unknown`。

use hs_model::{
    CardType, EntityId, GameTag, Mulligan, PlayState, PlayerId, State, Step, TagClass, Zone,
};
use std::sync::LazyLock;

use memchr::memmem::Finder;

use crate::clock::SessionClock;
use crate::entity::{EntityRef, parse_entity_ref};
use crate::num::{int32, swift_int, uint};
use crate::scan::{Grammar, Lexer};
use crate::text::{FastSplit, rfind};

/// `DebugPrintPower` 行的来源：`PowerTaskList`（旧版实体状态只吃这一路）或 `GameState`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerSource {
    /// `PowerTaskList.DebugPrintPower()`
    PowerTaskList,
    /// `GameState.DebugPrintPower()`
    GameState,
}

/// `tag=` 的解析结果。旧版 `GameTag(rawString:)`：ASCII 小写后等于 Swift case 名，或是已知
/// rawValue 的整数；否则返回 nil，整条标签被旧版丢弃。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKey<'a> {
    /// 旧版认得的标签（不会是 `GameTag::Other`）。
    Known(GameTag),
    /// 旧版不认得的标签名或数字原文。
    Unknown(&'a str),
}

/// `value=` 的解析结果：原文 + 照抄 `TagChangeHandler.parseTag` 的数值（`i64`，同旧版 64 位 `Int`）。
///
/// `ZONE` / `MULLIGAN_STATE` / `PLAYSTATE` / `CARDTYPE` / `CLASS` / `STATE` / `STEP` 的值按各自枚举的
/// `init?(rawString:)` 解析（名字 → 值，已知整数 → 值，否则 0）；其余标签按整数解析，失败为 0。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagValue<'a> {
    /// 原文。
    pub raw: &'a str,
    /// 数值。
    pub value: i64,
}

/// 旁观相关行（过滤规则里的 `contains` 三项）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Spectator {
    /// 包含 `Begin Spectating`
    BeginSpectating,
    /// 包含 `Start Spectator`
    StartSpectator,
    /// 包含 `End Spectator`
    EndSpectator,
}

/// `DebugPrintPower()` 的行（两路来源同一语法）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintPower<'a> {
    /// `CREATE_GAME`
    CreateGame,
    /// `GameEntity EntityID=N`
    GameEntity {
        /// `EntityID=`
        id: EntityId,
    },
    /// `Player EntityID=N PlayerID=N GameAccountId=[hi=N lo=N]`
    Player {
        /// `EntityID=`
        id: EntityId,
        /// `PlayerID=`
        player_id: PlayerId,
        /// `hi=`
        account_hi: u64,
        /// `lo=`
        account_lo: u64,
    },
    /// `FULL_ENTITY - Creating ID=N CardID=X`
    FullEntityCreating {
        /// `ID=`
        id: EntityId,
        /// `CardID=`（可能为空）
        card_id: &'a str,
    },
    /// `FULL_ENTITY - Updating <实体> CardID=X`
    FullEntityUpdating {
        /// 实体
        entity: EntityRef<'a>,
        /// `CardID=`
        card_id: &'a str,
    },
    /// `SHOW_ENTITY - Updating Entity=<实体> CardID=X`
    ShowEntity {
        /// 实体
        entity: EntityRef<'a>,
        /// `CardID=`
        card_id: &'a str,
    },
    /// `CHANGE_ENTITY - Updating Entity=<实体> CardID=X`
    ChangeEntity {
        /// 实体
        entity: EntityRef<'a>,
        /// `CardID=`
        card_id: &'a str,
    },
    /// `HIDE_ENTITY - Entity=<实体> tag=T value=V`
    HideEntity {
        /// 实体
        entity: EntityRef<'a>,
        /// `tag=`
        tag: TagKey<'a>,
        /// `value=`
        value: TagValue<'a>,
    },
    /// `TAG_CHANGE Entity=<实体> tag=T value=V[ DEF CHANGE]`
    TagChange {
        /// 实体
        entity: EntityRef<'a>,
        /// `tag=`
        tag: TagKey<'a>,
        /// `value=`
        value: TagValue<'a>,
        /// 行尾带 `DEF CHANGE`
        def_change: bool,
    },
    /// `CACHED_TAG_FOR_DORMANT_CHANGE Entity=<实体> tag=T value=V`。
    /// 注意旧版 `TagChangeRegex` 按子串匹配，会把它当成 `TAG_CHANGE` 处理（T2-05 照此复刻）。
    CachedTagForDormantChange {
        /// 实体
        entity: EntityRef<'a>,
        /// `tag=`
        tag: TagKey<'a>,
        /// `value=`
        value: TagValue<'a>,
    },
    /// 实体创建块里的 `tag=T value=V`
    Tag {
        /// `tag=`
        tag: TagKey<'a>,
        /// `value=`
        value: TagValue<'a>,
    },
    /// `BLOCK_START BlockType=B Entity=<实体> EffectCardId=X EffectIndex=N Target=<实体> SubOption=N[ TriggerKeyword=K]`
    BlockStart {
        /// `BlockType=`
        block_type: &'a str,
        /// `Entity=`
        entity: EntityRef<'a>,
        /// `EffectCardId=` 原文
        effect_card_id: &'a str,
        /// `EffectIndex=`
        effect_index: i32,
        /// `Target=`
        target: EntityRef<'a>,
        /// `SubOption=`
        sub_option: i32,
        /// `TriggerKeyword=`（旧格式没有）
        trigger_keyword: Option<&'a str>,
    },
    /// `BLOCK_END`
    BlockEnd,
    /// `META_DATA - Meta=M Data=N InfoCount=N`
    MetaData {
        /// `Meta=`
        meta: &'a str,
        /// `Data=`
        data: i64,
        /// `InfoCount=`
        info_count: u32,
    },
    /// `Info[n] = <实体或数字>`
    MetaInfo {
        /// 下标
        index: u32,
        /// 值
        entity: EntityRef<'a>,
    },
    /// `SUB_SPELL_START - SpellPrefabGUID=G Source=N TargetCount=N`
    SubSpellStart {
        /// `SpellPrefabGUID=`
        prefab_guid: &'a str,
        /// `Source=`
        source: EntityId,
        /// `TargetCount=`
        target_count: u32,
    },
    /// 子法术块里的 `Source = <实体>`
    SubSpellSource {
        /// 实体
        entity: EntityRef<'a>,
    },
    /// 子法术块里的 `Targets[n] = <实体>`
    SubSpellTarget {
        /// 下标
        index: u32,
        /// 实体
        entity: EntityRef<'a>,
    },
    /// `SUB_SPELL_END`
    SubSpellEnd,
    /// `SHUFFLE_DECK PlayerID=N`
    ShuffleDeck {
        /// `PlayerID=`
        player_id: PlayerId,
    },
    /// `RESET_GAME`
    ResetGame,
    /// `ERROR: …`（客户端自报的未处理类型，如 `unhandled PowType TAG_LIST_CHANGE`）
    Error {
        /// `ERROR: ` 之后的原文
        message: &'a str,
    },
}

/// `GameState.DebugPrintGame()` 的行（`GameInfoHandler`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameInfo<'a> {
    /// `BuildNumber=N`
    BuildNumber(u32),
    /// `GameType=X`
    GameType(&'a str),
    /// `FormatType=X`
    FormatType(&'a str),
    /// `ScenarioID=N`
    ScenarioId(i64),
    /// `PlayerID=N, PlayerName=S`
    PlayerName {
        /// `PlayerID=`
        player_id: PlayerId,
        /// `PlayerName=`（可能含空格）
        name: &'a str,
    },
}

/// 选择相关的行（`ChoicesHandler`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceEvent<'a> {
    /// `DebugPrintEntityChoices() - id=N Player=S TaskList=N ChoiceType=X CountMin=N CountMax=N`
    EntityChoices {
        /// `id=`
        id: u32,
        /// `Player=`（玩家名）
        player: &'a str,
        /// `TaskList=`（可能为空）
        task_list: Option<u32>,
        /// `ChoiceType=`
        choice_type: &'a str,
        /// `CountMin=`
        count_min: u32,
        /// `CountMax=`
        count_max: u32,
    },
    /// `DebugPrintEntityChoices() -   Source=<实体>`
    EntityChoicesSource(EntityRef<'a>),
    /// `DebugPrintEntityChoices() -   Entities[n]=<实体>`
    EntityChoicesEntity {
        /// 下标
        index: u32,
        /// 实体
        entity: EntityRef<'a>,
    },
    /// `DebugPrintEntitiesChosen() - id=N Player=S EntitiesCount=N`
    EntitiesChosen {
        /// `id=`
        id: u32,
        /// `Player=`
        player: &'a str,
        /// `EntitiesCount=`
        count: u32,
    },
    /// `DebugPrintEntitiesChosen() -   Entities[n]=<实体>`
    EntitiesChosenEntity {
        /// 下标
        index: u32,
        /// 实体
        entity: EntityRef<'a>,
    },
    /// `SendChoices() - id=N ChoiceType=X`
    SendChoices {
        /// `id=`
        id: u32,
        /// `ChoiceType=`
        choice_type: &'a str,
    },
    /// `SendChoices() -   m_chosenEntities[n]=<实体>`
    SendChoicesEntity {
        /// 下标
        index: u32,
        /// 实体
        entity: EntityRef<'a>,
    },
    /// `OnEntityChoices() - id=N playerId=N <尾巴>`
    OnEntityChoices {
        /// `id=`
        id: u32,
        /// `playerId=`
        player_id: PlayerId,
        /// 其后的原文（如 `queued`）
        tail: &'a str,
    },
    /// `OnEntitiesChosen() - id=N playerId=N <尾巴>`
    OnEntitiesChosen {
        /// `id=`
        id: u32,
        /// `playerId=`
        player_id: PlayerId,
        /// 其后的原文
        tail: &'a str,
    },
}

/// 出牌选项相关的行（旧版不解析）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionsEvent<'a> {
    /// `DebugPrintOptions() - id=N`
    Header {
        /// `id=`
        id: u32,
    },
    /// `option N type=T mainEntity=<实体或空> error=E errorParam=P`
    Option {
        /// 下标
        index: u32,
        /// `type=`
        option_type: &'a str,
        /// `mainEntity=`（可能为空）
        main_entity: Option<EntityRef<'a>>,
        /// `error=`
        error: &'a str,
        /// `errorParam=`（可能为空）
        error_param: &'a str,
    },
    /// `target N entity=<实体> error=E errorParam=P`
    Target {
        /// 下标
        index: u32,
        /// `entity=`
        entity: EntityRef<'a>,
        /// `error=`
        error: &'a str,
        /// `errorParam=`
        error_param: &'a str,
    },
    /// `subOption N entity=<实体> error=E errorParam=P`
    SubOption {
        /// 下标
        index: u32,
        /// `entity=`
        entity: EntityRef<'a>,
        /// `error=`
        error: &'a str,
        /// `errorParam=`
        error_param: &'a str,
    },
    /// `SendOption() - selectedOption=N selectedSubOption=N selectedTarget=N selectedPosition=N`
    Send {
        /// `selectedOption=`
        option: i32,
        /// `selectedSubOption=`
        sub_option: i32,
        /// `selectedTarget=`
        target: i32,
        /// `selectedPosition=`
        position: i32,
    },
}

/// `Power.log` 的词法事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent<'a> {
    /// `PowerTaskList.DebugPrintPower()` / `GameState.DebugPrintPower()`
    Print(PowerSource, PrintPower<'a>),
    /// `GameState.DebugPrintGame()`
    GameInfo(GameInfo<'a>),
    /// 选择相关
    Choice(ChoiceEvent<'a>),
    /// 出牌选项相关
    Options(OptionsEvent<'a>),
    /// `GameState.DebugPrintPowerList() - Count=N`
    PowerListCount(u32),
    /// `PowerProcessor.EndCurrentTaskList() - m_currentTaskList=N`
    EndCurrentTaskList(u32),
    /// 旁观
    Spectator(Spectator),
    /// 通过过滤但不认识的行（原文为内容）。
    Unknown(&'a str),
}

/// `Power.log` 语法。
#[derive(Debug, Clone, Copy)]
pub struct PowerGrammar;

/// `Power.log` 词法器。
pub type PowerLexer<'a> = Lexer<'a, PowerGrammar>;

/// `Power.log` 词法：借用 `bytes`，逐行产出通过过滤的事件。
pub fn lex_power<'a>(bytes: &'a [u8], clock: &SessionClock) -> PowerLexer<'a> {
    Lexer::new(bytes, clock)
}

const PTL_PRINT: &str = "PowerTaskList.DebugPrintPower";
const GS: &str = "GameState.";
const END_TASK_LIST: &str = "PowerProcessor.EndCurrentTaskList";

/// 旁观三项的子串搜索器（只建一次）。
static SPECTATOR: LazyLock<[(Finder<'static>, Spectator); 3]> = LazyLock::new(|| {
    [
        (Finder::new(b"Begin Spectating"), Spectator::BeginSpectating),
        (Finder::new(b"Start Spectator"), Spectator::StartSpectator),
        (Finder::new(b"End Spectator"), Spectator::EndSpectator),
    ]
});

fn spectator(content: &[u8]) -> Option<Spectator> {
    SPECTATOR
        .iter()
        .find(|(f, _)| f.find(content).is_some())
        .map(|(_, s)| *s)
}

impl Grammar for PowerGrammar {
    type Event<'a> = PowerEvent<'a>;
    const SOURCE: hs_model::SourceFile = hs_model::SourceFile::Power;
    const PREFIX: &'static [u8] = b"D ";

    fn keep(content: &[u8]) -> bool {
        content.starts_with(PTL_PRINT.as_bytes())
            || content.starts_with(GS.as_bytes())
            || content.starts_with(END_TASK_LIST.as_bytes())
            || spectator(content).is_some()
    }

    fn parse(content: &str) -> PowerEvent<'_> {
        parse_power(content)
            .or_else(|| spectator(content.as_bytes()).map(PowerEvent::Spectator))
            .unwrap_or(PowerEvent::Unknown(content))
    }
}

/// `"<方法>() - <正文>"` 去掉方法前缀与分隔，再去掉正文前的缩进空格。
fn body<'a>(content: &'a str, method: &str) -> Option<&'a str> {
    content
        .strip_prefix(method)?
        .strip_prefix("() -")
        .map(|s| &s[s.bytes().take_while(|&b| b == b' ').count()..])
}

fn parse_power(content: &str) -> Option<PowerEvent<'_>> {
    if let Some(b) = body(content, PTL_PRINT) {
        return parse_print(b).map(|p| PowerEvent::Print(PowerSource::PowerTaskList, p));
    }
    let gs = content.strip_prefix(GS);
    if let Some(gs) = gs {
        if let Some(b) = body(gs, "DebugPrintPower") {
            return parse_print(b).map(|p| PowerEvent::Print(PowerSource::GameState, p));
        }
        if let Some(b) = body(gs, "DebugPrintOptions") {
            return parse_options(b).map(PowerEvent::Options);
        }
        if let Some(b) = body(gs, "SendOption") {
            return parse_send_option(b).map(PowerEvent::Options);
        }
        if let Some(b) = body(gs, "DebugPrintPowerList") {
            return uint(b.strip_prefix("Count=")?.trim_end_matches(' '))
                .map(PowerEvent::PowerListCount);
        }
        if let Some(b) = body(gs, "DebugPrintEntityChoices") {
            return parse_entity_choices(b).map(PowerEvent::Choice);
        }
        if let Some(b) = body(gs, "DebugPrintEntitiesChosen") {
            return parse_entities_chosen(b).map(PowerEvent::Choice);
        }
        if let Some(b) = body(gs, "SendChoices") {
            return parse_send_choices(b).map(PowerEvent::Choice);
        }
        if let Some(b) = body(gs, "DebugPrintGame") {
            return parse_game_info(b).map(PowerEvent::GameInfo);
        }
        if let Some(b) = body(gs, "OnEntityChoices") {
            let (id, player_id, tail) = parse_on_choice(b)?;
            return Some(PowerEvent::Choice(ChoiceEvent::OnEntityChoices {
                id,
                player_id,
                tail,
            }));
        }
        if let Some(b) = body(gs, "OnEntitiesChosen") {
            let (id, player_id, tail) = parse_on_choice(b)?;
            return Some(PowerEvent::Choice(ChoiceEvent::OnEntitiesChosen {
                id,
                player_id,
                tail,
            }));
        }
        return None;
    }
    if let Some(b) = body(content, END_TASK_LIST) {
        return uint(b.strip_prefix("m_currentTaskList=")?.trim_end_matches(' '))
            .map(PowerEvent::EndCurrentTaskList);
    }
    None
}

fn player_id(s: &str) -> Option<PlayerId> {
    uint(s).and_then(|v| u8::try_from(v).ok()).map(PlayerId)
}

/// 无符号整数：只收 ASCII 数字（不收正负号），溢出 `u64` 为 `None`。
fn ulong(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.bytes().try_fold(0u64, |v, d| {
        v.checked_mul(10)?.checked_add(u64::from(d - b'0'))
    })
}

/// 照抄旧版 `GameTag(rawString:)`。
fn tag_key(s: &str) -> TagKey<'_> {
    // Swift case 名不会以数字或正负号开头，数字 tag 直接走整数分支（省一次哈希查找）。
    let numeric = s
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_digit() || *b == b'+' || *b == b'-');
    if !numeric && let Some(t) = GameTag::from_log_name(s) {
        return TagKey::Known(t);
    }
    if let Some(v) = swift_int(s).and_then(|v| u32::try_from(v).ok()) {
        let t = GameTag::from_u32(v);
        if !matches!(t, GameTag::Other(_)) {
            return TagKey::Known(t);
        }
    }
    TagKey::Unknown(s)
}

/// 枚举型值：名字 → 值；已知整数 → 值；否则 0（`.invalid`）。
fn enum_value(raw: &str, by_name: Option<u32>, known: impl Fn(u32) -> bool) -> i64 {
    if let Some(v) = by_name {
        return i64::from(v);
    }
    match swift_int(raw).and_then(|v| u32::try_from(v).ok()) {
        Some(v) if known(v) => i64::from(v),
        _ => 0,
    }
}

/// 照抄 `TagChangeHandler.parseTag`。
fn tag_value<'a>(tag: &TagKey<'_>, raw: &'a str) -> TagValue<'a> {
    let value = match tag {
        TagKey::Known(GameTag::Zone) => {
            enum_value(raw, Zone::from_log_name(raw).map(Zone::to_u32), |v| {
                !matches!(Zone::from_u32(v), Zone::Other(_))
            })
        }
        TagKey::Known(GameTag::MulliganState) => enum_value(
            raw,
            Mulligan::from_log_name(raw).map(Mulligan::to_u32),
            |v| !matches!(Mulligan::from_u32(v), Mulligan::Other(_)),
        ),
        TagKey::Known(GameTag::Playstate) => enum_value(
            raw,
            PlayState::from_log_name(raw).map(PlayState::to_u32),
            |v| !matches!(PlayState::from_u32(v), PlayState::Other(_)),
        ),
        TagKey::Known(GameTag::Cardtype) => enum_value(
            raw,
            CardType::from_log_name(raw).map(CardType::to_u32),
            |v| !matches!(CardType::from_u32(v), CardType::Other(_)),
        ),
        TagKey::Known(GameTag::Class) => enum_value(
            raw,
            TagClass::from_log_name(raw).map(TagClass::to_u32),
            |v| !matches!(TagClass::from_u32(v), TagClass::Other(_)),
        ),
        TagKey::Known(GameTag::State) => {
            enum_value(raw, State::from_log_name(raw).map(State::to_u32), |v| {
                !matches!(State::from_u32(v), State::Other(_))
            })
        }
        TagKey::Known(GameTag::Step) => {
            enum_value(raw, Step::from_log_name(raw).map(Step::to_u32), |v| {
                !matches!(Step::from_u32(v), Step::Other(_))
            })
        }
        _ => swift_int(raw).unwrap_or(0),
    };
    TagValue { raw, value }
}

/// `tag=T value=V<尾巴>`：`(tag, value, 尾巴去首尾空格)`。
fn tag_and_value(s: &str) -> Option<(TagKey<'_>, TagValue<'_>, &str)> {
    let rest = s.strip_prefix("tag=")?;
    // 旧版正则 `tag=(\w+) value=(\w+)`：标签名与值都不含空格，按空格切即可。
    let sp = rest.bytes().position(|b| b == b' ')?;
    let (tag, rest) = (&rest[..sp], rest[sp..].strip_prefix(" value=")?);
    let (raw, tail) = match rest.bytes().position(|b| b == b' ') {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => (rest, ""),
    };
    if tag.is_empty() || raw.is_empty() {
        return None;
    }
    let key = tag_key(tag);
    Some((key, tag_value(&key, raw), tail.trim_matches(' ')))
}

/// `Entity=<实体> tag=T value=V<尾巴>`：实体按旧版贪婪正则取最后一个 ` tag=` 之前。
fn entity_tag_value(s: &str) -> Option<(EntityRef<'_>, TagKey<'_>, TagValue<'_>, &str)> {
    let rest = s.strip_prefix("Entity=")?;
    let i = rfind(rest, " tag=")?;
    let (tag, value, tail) = tag_and_value(&rest[i + 1..])?;
    Some((parse_entity_ref(&rest[..i]), tag, value, tail))
}

/// `<实体> CardID=X`
fn entity_card_id(s: &str) -> Option<(EntityRef<'_>, &str)> {
    let (e, card) = s.frsplit(" CardID=")?;
    Some((parse_entity_ref(e), card.trim_end_matches(' ')))
}

/// `Name[n]<sep><值>`，`sep` 为 `=` 或 ` = `。
fn indexed<'a>(s: &'a str, name: &str) -> Option<(u32, &'a str)> {
    let rest = s.strip_prefix(name)?.strip_prefix('[')?;
    let (idx, rest) = rest.split_once(']')?;
    let value = rest
        .trim_start_matches(' ')
        .strip_prefix('=')?
        .trim_start_matches(' ');
    Some((uint(idx)?, value.trim_end_matches(' ')))
}

fn parse_print(b: &str) -> Option<PrintPower<'_>> {
    let bytes = b.as_bytes();
    match bytes.first()? {
        b'T' => {
            if let Some(r) = b.strip_prefix("TAG_CHANGE ") {
                let (entity, tag, value, tail) = entity_tag_value(r)?;
                let def_change = match tail {
                    "" => false,
                    "DEF CHANGE" => true,
                    _ => return None,
                };
                return Some(PrintPower::TagChange {
                    entity,
                    tag,
                    value,
                    def_change,
                });
            }
            let (index, v) = indexed(b, "Targets")?;
            Some(PrintPower::SubSpellTarget {
                index,
                entity: parse_entity_ref(v),
            })
        }
        b't' => {
            let (tag, value, tail) = tag_and_value(b)?;
            tail.is_empty().then_some(PrintPower::Tag { tag, value })
        }
        b'B' => {
            if b.trim_end_matches(' ') == "BLOCK_END" {
                return Some(PrintPower::BlockEnd);
            }
            parse_block_start(b.strip_prefix("BLOCK_START ")?)
        }
        b'M' => {
            let r = b.strip_prefix("META_DATA - Meta=")?;
            let (meta, r) = r.fsplit(" Data=")?;
            let (data, count) = r.fsplit(" InfoCount=")?;
            Some(PrintPower::MetaData {
                meta,
                data: swift_int(data)?,
                info_count: uint(count.trim_end_matches(' '))?,
            })
        }
        b'I' => {
            let (index, v) = indexed(b, "Info")?;
            Some(PrintPower::MetaInfo {
                index,
                entity: parse_entity_ref(v),
            })
        }
        b'F' => {
            let r = b.strip_prefix("FULL_ENTITY - ")?;
            if let Some(r) = r.strip_prefix("Creating ID=") {
                let (id, card) = r.fsplit(" CardID=")?;
                return Some(PrintPower::FullEntityCreating {
                    id: EntityId(uint(id)?),
                    card_id: card.trim_end_matches(' '),
                });
            }
            let (entity, card_id) = entity_card_id(r.strip_prefix("Updating ")?)?;
            Some(PrintPower::FullEntityUpdating { entity, card_id })
        }
        b'S' => {
            if let Some(r) = b.strip_prefix("SHOW_ENTITY - Updating Entity=") {
                let (entity, card_id) = entity_card_id(r)?;
                return Some(PrintPower::ShowEntity { entity, card_id });
            }
            if let Some(r) = b.strip_prefix("SUB_SPELL_START - SpellPrefabGUID=") {
                let (guid, r) = r.frsplit(" Source=")?;
                let (src, count) = r.fsplit(" TargetCount=")?;
                return Some(PrintPower::SubSpellStart {
                    prefab_guid: guid,
                    source: EntityId(uint(src)?),
                    target_count: uint(count.trim_end_matches(' '))?,
                });
            }
            if b.trim_end_matches(' ') == "SUB_SPELL_END" {
                return Some(PrintPower::SubSpellEnd);
            }
            if let Some(r) = b.strip_prefix("SHUFFLE_DECK PlayerID=") {
                return Some(PrintPower::ShuffleDeck {
                    player_id: player_id(r.trim_end_matches(' '))?,
                });
            }
            let v = b
                .strip_prefix("Source")?
                .trim_start_matches(' ')
                .strip_prefix('=')?;
            Some(PrintPower::SubSpellSource {
                entity: parse_entity_ref(v.trim_matches(' ')),
            })
        }
        b'H' => {
            let (entity, tag, value, tail) = entity_tag_value(b.strip_prefix("HIDE_ENTITY - ")?)?;
            tail.is_empty()
                .then_some(PrintPower::HideEntity { entity, tag, value })
        }
        b'P' => {
            let r = b.strip_prefix("Player EntityID=")?;
            let (id, r) = r.fsplit(" PlayerID=")?;
            let (pid, r) = r.fsplit(" GameAccountId=[hi=")?;
            let (hi, r) = r.fsplit(" lo=")?;
            let lo = r.trim_end_matches(' ').strip_suffix(']')?;
            Some(PrintPower::Player {
                id: EntityId(uint(id)?),
                player_id: player_id(pid)?,
                account_hi: ulong(hi)?,
                account_lo: ulong(lo)?,
            })
        }
        b'C' => {
            if let Some(r) = b.strip_prefix("CHANGE_ENTITY - Updating Entity=") {
                let (entity, card_id) = entity_card_id(r)?;
                return Some(PrintPower::ChangeEntity { entity, card_id });
            }
            if b.trim_end_matches(' ') == "CREATE_GAME" {
                return Some(PrintPower::CreateGame);
            }
            let (entity, tag, value, tail) =
                entity_tag_value(b.strip_prefix("CACHED_TAG_FOR_DORMANT_CHANGE ")?)?;
            tail.is_empty()
                .then_some(PrintPower::CachedTagForDormantChange { entity, tag, value })
        }
        b'G' => {
            let id = b
                .strip_prefix("GameEntity EntityID=")?
                .trim_end_matches(' ');
            Some(PrintPower::GameEntity {
                id: EntityId(uint(id)?),
            })
        }
        b'R' => (b.trim_end_matches(' ') == "RESET_GAME").then_some(PrintPower::ResetGame),
        b'E' => Some(PrintPower::Error {
            message: b.strip_prefix("ERROR: ")?,
        }),
        _ => None,
    }
}

fn parse_block_start(r: &str) -> Option<PrintPower<'_>> {
    let r = r.strip_prefix("BlockType=")?;
    let (block_type, r) = r.fsplit(" Entity=")?;
    let (entity, r) = r.fsplit(" EffectCardId=")?;
    let (effect_card_id, r) = r.fsplit(" EffectIndex=")?;
    let (effect_index, r) = r.fsplit(" Target=")?;
    let (target, r) = r.frsplit(" SubOption=")?;
    let r = r.trim_end_matches(' ');
    let (sub_option, trigger_keyword) = match r.split_once(' ') {
        Some((s, k)) => (s, Some(k.strip_prefix("TriggerKeyword=")?)),
        None => (r, None),
    };
    Some(PrintPower::BlockStart {
        block_type,
        entity: parse_entity_ref(entity),
        effect_card_id,
        effect_index: int32(effect_index)?,
        target: parse_entity_ref(target),
        sub_option: int32(sub_option)?,
        trigger_keyword,
    })
}

/// `<名字> N entity=<实体> error=E errorParam=P` 里 `N` 之后的部分。
fn option_tail<'a>(r: &'a str, entity_key: &str) -> Option<(u32, &'a str, &'a str, &'a str)> {
    let (idx, r) = r.split_once(' ')?;
    let r = r.strip_prefix(entity_key)?;
    let (entity, r) = r.frsplit(" error=")?;
    let (error, param) = r.fsplit(" errorParam=")?;
    Some((uint(idx)?, entity, error, param.trim_end_matches(' ')))
}

fn parse_options(b: &str) -> Option<OptionsEvent<'_>> {
    if let Some(id) = b.strip_prefix("id=") {
        return Some(OptionsEvent::Header {
            id: uint(id.trim_end_matches(' '))?,
        });
    }
    if let Some(r) = b.strip_prefix("option ") {
        let (idx, r) = r.fsplit(" type=")?;
        let (option_type, r) = r.fsplit(" mainEntity=")?;
        let (main, r) = r.frsplit(" error=")?;
        let (error, param) = r.fsplit(" errorParam=")?;
        return Some(OptionsEvent::Option {
            index: uint(idx)?,
            option_type,
            main_entity: (!main.is_empty()).then(|| parse_entity_ref(main)),
            error,
            error_param: param.trim_end_matches(' '),
        });
    }
    if let Some(r) = b.strip_prefix("target ") {
        let (index, e, error, error_param) = option_tail(r, "entity=")?;
        return Some(OptionsEvent::Target {
            index,
            entity: parse_entity_ref(e),
            error,
            error_param,
        });
    }
    let (index, e, error, error_param) = option_tail(b.strip_prefix("subOption ")?, "entity=")?;
    Some(OptionsEvent::SubOption {
        index,
        entity: parse_entity_ref(e),
        error,
        error_param,
    })
}

fn parse_send_option(b: &str) -> Option<OptionsEvent<'_>> {
    let r = b.strip_prefix("selectedOption=")?;
    let (option, r) = r.fsplit(" selectedSubOption=")?;
    let (sub_option, r) = r.fsplit(" selectedTarget=")?;
    let (target, position) = r.fsplit(" selectedPosition=")?;
    Some(OptionsEvent::Send {
        option: int32(option)?,
        sub_option: int32(sub_option)?,
        target: int32(target)?,
        position: int32(position.trim_end_matches(' '))?,
    })
}

fn parse_entity_choices(b: &str) -> Option<ChoiceEvent<'_>> {
    if let Some(r) = b.strip_prefix("id=") {
        let (id, r) = r.fsplit(" Player=")?;
        let (player, r) = r.frsplit(" TaskList=")?;
        let (task_list, r) = r.fsplit(" ChoiceType=")?;
        let (choice_type, r) = r.fsplit(" CountMin=")?;
        let (count_min, count_max) = r.fsplit(" CountMax=")?;
        return Some(ChoiceEvent::EntityChoices {
            id: uint(id)?,
            player,
            task_list: if task_list.is_empty() {
                None
            } else {
                Some(uint(task_list)?)
            },
            choice_type,
            count_min: uint(count_min)?,
            count_max: uint(count_max.trim_end_matches(' '))?,
        });
    }
    if let Some(v) = b.strip_prefix("Source=") {
        return Some(ChoiceEvent::EntityChoicesSource(parse_entity_ref(
            v.trim_end_matches(' '),
        )));
    }
    let (index, v) = indexed(b, "Entities")?;
    Some(ChoiceEvent::EntityChoicesEntity {
        index,
        entity: parse_entity_ref(v),
    })
}

fn parse_entities_chosen(b: &str) -> Option<ChoiceEvent<'_>> {
    if let Some(r) = b.strip_prefix("id=") {
        let (id, r) = r.fsplit(" Player=")?;
        let (player, count) = r.frsplit(" EntitiesCount=")?;
        return Some(ChoiceEvent::EntitiesChosen {
            id: uint(id)?,
            player,
            count: uint(count.trim_end_matches(' '))?,
        });
    }
    let (index, v) = indexed(b, "Entities")?;
    Some(ChoiceEvent::EntitiesChosenEntity {
        index,
        entity: parse_entity_ref(v),
    })
}

fn parse_send_choices(b: &str) -> Option<ChoiceEvent<'_>> {
    if let Some(r) = b.strip_prefix("id=") {
        let (id, choice_type) = r.fsplit(" ChoiceType=")?;
        return Some(ChoiceEvent::SendChoices {
            id: uint(id)?,
            choice_type: choice_type.trim_end_matches(' '),
        });
    }
    let (index, v) = indexed(b, "m_chosenEntities")?;
    Some(ChoiceEvent::SendChoicesEntity {
        index,
        entity: parse_entity_ref(v),
    })
}

fn parse_on_choice(b: &str) -> Option<(u32, PlayerId, &str)> {
    let r = b.strip_prefix("id=")?;
    let (id, r) = r.fsplit(" playerId=")?;
    let (pid, tail) = match r.split_once(' ') {
        Some((p, t)) => (p, t),
        None => (r, ""),
    };
    Some((uint(id)?, player_id(pid)?, tail.trim_end_matches(' ')))
}

fn parse_game_info(b: &str) -> Option<GameInfo<'_>> {
    let b = b.trim_end_matches(' ');
    if let Some(v) = b.strip_prefix("BuildNumber=") {
        return uint(v).map(GameInfo::BuildNumber);
    }
    if let Some(v) = b.strip_prefix("GameType=") {
        return Some(GameInfo::GameType(v));
    }
    if let Some(v) = b.strip_prefix("FormatType=") {
        return Some(GameInfo::FormatType(v));
    }
    if let Some(v) = b.strip_prefix("ScenarioID=") {
        return swift_int(v).map(GameInfo::ScenarioId);
    }
    let r = b.strip_prefix("PlayerID=")?;
    let (pid, name) = r.fsplit(", PlayerName=")?;
    Some(GameInfo::PlayerName {
        player_id: player_id(pid)?,
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_model::EntityId;

    fn ev(content: &str) -> PowerEvent<'_> {
        PowerGrammar::parse(content)
    }

    fn ptl(content: &str) -> PrintPower<'_> {
        match ev(content) {
            PowerEvent::Print(PowerSource::PowerTaskList, p) => p,
            other => panic!("{content} → {other:?}"),
        }
    }

    #[test]
    fn filter_rules() {
        for keep in [
            "PowerTaskList.DebugPrintPower() - BLOCK_END",
            "PowerTaskList.DebugPrintPowerX",
            "GameState.anything",
            "PowerProcessor.EndCurrentTaskList() - m_currentTaskList=1",
            "Foo Begin Spectating bar",
            "x Start Spectator",
            "End Spectator",
        ] {
            assert!(PowerGrammar::keep(keep.as_bytes()), "{keep}");
        }
        for drop in [
            "PowerTaskList.DebugDump() - x",
            "PowerProcessor.PrepareHistoryForCurrentTaskList() - x",
            "GameState",
            "",
        ] {
            assert!(!PowerGrammar::keep(drop.as_bytes()), "{drop}");
        }
    }

    #[test]
    fn tag_change_and_values() {
        let PrintPower::TagChange {
            entity,
            tag,
            value,
            def_change,
        } = ptl(
            "PowerTaskList.DebugPrintPower() -     TAG_CHANGE Entity=[entityName=殉船 id=35 zone=HAND zonePos=1 cardId=TTN_454 player=1] tag=ZONE value=DECK ",
        )
        else {
            panic!()
        };
        assert!(matches!(entity, EntityRef::Bracket(b) if b.id == EntityId(35)));
        assert_eq!(tag, TagKey::Known(GameTag::Zone));
        assert_eq!(
            value,
            TagValue {
                raw: "DECK",
                value: 2
            }
        );
        assert!(!def_change);

        let PrintPower::TagChange {
            entity, def_change, ..
        } = ptl(
            "PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=UNKNOWN HUMAN PLAYER tag=TIMEOUT value=75 DEF CHANGE",
        )
        else {
            panic!()
        };
        assert_eq!(entity, EntityRef::Name("UNKNOWN HUMAN PLAYER"));
        assert!(def_change);

        // 数字 tag：已知值认，未知值不认
        assert_eq!(tag_key("49"), TagKey::Known(GameTag::Zone));
        assert_eq!(tag_key("4741"), TagKey::Known(GameTag::from_u32(4741)));
        assert_eq!(tag_key("999999"), TagKey::Unknown("999999"));
        assert_eq!(tag_key("NOT_A_TAG"), TagKey::Unknown("NOT_A_TAG"));
        // 值：枚举名、已知数字、未知数字归 0、大数
        let z = TagKey::Known(GameTag::Zone);
        assert_eq!(tag_value(&z, "HAND").value, 3);
        assert_eq!(tag_value(&z, "3").value, 3);
        assert_eq!(tag_value(&z, "99").value, 0);
        assert_eq!(tag_value(&z, "NOPE").value, 0);
        let s = TagKey::Known(GameTag::Step);
        assert_eq!(tag_value(&s, "MAIN_ACTION").value, 10);
        let h = TagKey::Known(GameTag::Health);
        assert_eq!(tag_value(&h, "2133051101").value, 2_133_051_101);
        assert_eq!(tag_value(&h, "3000000000").value, 3_000_000_000);
        assert_eq!(tag_value(&h, "x").value, 0);
        assert_eq!(tag_value(&h, "-1").value, -1);
    }

    #[test]
    fn entity_lines() {
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() - FULL_ENTITY - Creating ID=4 CardID="),
            PrintPower::FullEntityCreating {
                id: EntityId(4),
                card_id: ""
            }
        );
        assert!(matches!(
            ptl("PowerTaskList.DebugPrintPower() -     FULL_ENTITY - Updating F1zz CardID="),
            PrintPower::FullEntityUpdating {
                entity: EntityRef::Name("F1zz"),
                card_id: ""
            }
        ));
        assert!(matches!(
            ptl(
                "PowerTaskList.DebugPrintPower() -     SHOW_ENTITY - Updating Entity=35 CardID=TTN_454"
            ),
            PrintPower::ShowEntity {
                entity: EntityRef::Id(EntityId(35)),
                card_id: "TTN_454"
            }
        ));
        assert!(matches!(
            ptl(
                "PowerTaskList.DebugPrintPower() -     CHANGE_ENTITY - Updating Entity=[entityName=雷诺的手枪 id=169 zone=PLAY zonePos=0 cardId=WW_0700p player=2] CardID=WW_0700p1"
            ),
            PrintPower::ChangeEntity {
                card_id: "WW_0700p1",
                ..
            }
        ));
        assert!(matches!(
            ptl(
                "PowerTaskList.DebugPrintPower() -     HIDE_ENTITY - Entity=[entityName=殉船 id=35 zone=HAND zonePos=1 cardId=TTN_454 player=1] tag=ZONE value=DECK"
            ),
            PrintPower::HideEntity {
                value: TagValue { value: 2, .. },
                ..
            }
        ));
        assert!(matches!(
            ptl("PowerTaskList.DebugPrintPower() -         tag=ZONE_POSITION value=5"),
            PrintPower::Tag {
                tag: TagKey::Known(GameTag::ZonePosition),
                value: TagValue { value: 5, .. }
            }
        ));
        assert_eq!(
            ptl(
                "PowerTaskList.DebugPrintPower() -     Player EntityID=2 PlayerID=1 GameAccountId=[hi=144115211015832391 lo=125646327]"
            ),
            PrintPower::Player {
                id: EntityId(2),
                player_id: PlayerId(1),
                account_hi: 144_115_211_015_832_391,
                account_lo: 125_646_327
            }
        );
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() -         GameEntity EntityID=1"),
            PrintPower::GameEntity { id: EntityId(1) }
        );
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() -     CREATE_GAME"),
            PrintPower::CreateGame
        );
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() -     RESET_GAME"),
            PrintPower::ResetGame
        );
        assert!(matches!(
            ptl(
                "PowerTaskList.DebugPrintPower() -                 CACHED_TAG_FOR_DORMANT_CHANGE Entity=110 tag=HEALTH value=3"
            ),
            PrintPower::CachedTagForDormantChange {
                value: TagValue { value: 3, .. },
                ..
            }
        ));
    }

    #[test]
    fn block_and_meta_lines() {
        assert_eq!(
            ptl(
                "PowerTaskList.DebugPrintPower() - BLOCK_START BlockType=TRIGGER Entity=1 EffectCardId=System.Collections.Generic.List`1[System.String] EffectIndex=-1 Target=0 SubOption=-1 TriggerKeyword=TAG_NOT_SET"
            ),
            PrintPower::BlockStart {
                block_type: "TRIGGER",
                entity: EntityRef::Id(EntityId(1)),
                effect_card_id: "System.Collections.Generic.List`1[System.String]",
                effect_index: -1,
                target: EntityRef::Id(EntityId(0)),
                sub_option: -1,
                trigger_keyword: Some("TAG_NOT_SET"),
            }
        );
        assert!(matches!(
            ptl(
                "PowerTaskList.DebugPrintPower() - BLOCK_START BlockType=PLAY Entity=[entityName=幸运币 id=101 zone=HAND zonePos=5 cardId=TTN_COIN2 player=1] EffectCardId= EffectIndex=0 Target=[entityName=UNKNOWN ENTITY [cardType=INVALID] id=35 zone=DECK zonePos=0 cardId= player=1] SubOption=-1 "
            ),
            PrintPower::BlockStart {
                block_type: "PLAY",
                trigger_keyword: None,
                target: EntityRef::Bracket(_),
                ..
            }
        ));
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() - BLOCK_END"),
            PrintPower::BlockEnd
        );
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() -     META_DATA - Meta=DAMAGE Data=3 InfoCount=1"),
            PrintPower::MetaData {
                meta: "DAMAGE",
                data: 3,
                info_count: 1
            }
        );
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() -                 Info[0] = 23"),
            PrintPower::MetaInfo {
                index: 0,
                entity: EntityRef::Id(EntityId(23))
            }
        );
        assert!(matches!(
            ptl(
                "PowerTaskList.DebugPrintPower() -     SUB_SPELL_START - SpellPrefabGUID=ReuseFX_X:2b3f Source=97 TargetCount=1"
            ),
            PrintPower::SubSpellStart {
                prefab_guid: "ReuseFX_X:2b3f",
                source: EntityId(97),
                target_count: 1
            }
        ));
        assert!(matches!(
            ptl(
                "PowerTaskList.DebugPrintPower() -                       Source = [entityName=宝藏经销商 id=55 zone=PLAY zonePos=1 cardId=TOY_518 player=1]"
            ),
            PrintPower::SubSpellSource {
                entity: EntityRef::Bracket(_)
            }
        ));
        assert!(matches!(
            ptl(
                "PowerTaskList.DebugPrintPower() -                       Targets[0] = [entityName=x id=60 zone=PLAY zonePos=0 cardId=HERO_09 player=2]"
            ),
            PrintPower::SubSpellTarget {
                index: 0,
                entity: EntityRef::Bracket(_)
            }
        ));
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() -     SUB_SPELL_END"),
            PrintPower::SubSpellEnd
        );
        assert_eq!(
            ptl("PowerTaskList.DebugPrintPower() -     SHUFFLE_DECK PlayerID=1"),
            PrintPower::ShuffleDeck {
                player_id: PlayerId(1)
            }
        );
        assert!(matches!(
            ev("GameState.DebugPrintPower() - ERROR: unhandled PowType TAG_LIST_CHANGE"),
            PowerEvent::Print(
                PowerSource::GameState,
                PrintPower::Error {
                    message: "unhandled PowType TAG_LIST_CHANGE"
                }
            )
        ));
    }

    #[test]
    fn game_state_lines() {
        assert_eq!(
            ev("GameState.DebugPrintGame() - BuildNumber=258741"),
            PowerEvent::GameInfo(GameInfo::BuildNumber(258_741))
        );
        assert_eq!(
            ev("GameState.DebugPrintGame() - PlayerID=2, PlayerName=UNKNOWN HUMAN PLAYER"),
            PowerEvent::GameInfo(GameInfo::PlayerName {
                player_id: PlayerId(2),
                name: "UNKNOWN HUMAN PLAYER"
            })
        );
        assert_eq!(
            ev(
                "GameState.DebugPrintEntityChoices() - id=1 Player=F1zz#51167 TaskList=6 ChoiceType=MULLIGAN CountMin=0 CountMax=5"
            ),
            PowerEvent::Choice(ChoiceEvent::EntityChoices {
                id: 1,
                player: "F1zz#51167",
                task_list: Some(6),
                choice_type: "MULLIGAN",
                count_min: 0,
                count_max: 5
            })
        );
        assert!(matches!(
            ev(
                "GameState.DebugPrintEntityChoices() -   Entities[1]=[entityName=UNKNOWN ENTITY [cardType=INVALID] id=43 zone=DECK zonePos=0 cardId= player=1]"
            ),
            PowerEvent::Choice(ChoiceEvent::EntityChoicesEntity { index: 1, .. })
        ));
        assert_eq!(
            ev("GameState.DebugPrintEntityChoices() -   Source=GameEntity"),
            PowerEvent::Choice(ChoiceEvent::EntityChoicesSource(EntityRef::GameEntity))
        );
        assert_eq!(
            ev("GameState.DebugPrintEntitiesChosen() - id=2 Player=TvTTA#5963 EntitiesCount=0"),
            PowerEvent::Choice(ChoiceEvent::EntitiesChosen {
                id: 2,
                player: "TvTTA#5963",
                count: 0
            })
        );
        assert_eq!(
            ev("GameState.SendChoices() - id=1 ChoiceType=MULLIGAN"),
            PowerEvent::Choice(ChoiceEvent::SendChoices {
                id: 1,
                choice_type: "MULLIGAN"
            })
        );
        assert!(matches!(
            ev(
                "GameState.SendChoices() -   m_chosenEntities[0]=[entityName=彩虹裁缝 id=41 zone=HAND zonePos=4 cardId=TOY_823 player=1]"
            ),
            PowerEvent::Choice(ChoiceEvent::SendChoicesEntity { index: 0, .. })
        ));
        assert_eq!(
            ev("GameState.OnEntityChoices() - id=1 playerId=1 queued"),
            PowerEvent::Choice(ChoiceEvent::OnEntityChoices {
                id: 1,
                player_id: PlayerId(1),
                tail: "queued"
            })
        );
        assert!(matches!(
            ev(
                "GameState.DebugPrintOptions() -   option 0 type=END_TURN mainEntity= error=INVALID errorParam="
            ),
            PowerEvent::Options(OptionsEvent::Option {
                index: 0,
                option_type: "END_TURN",
                main_entity: None,
                error: "INVALID",
                error_param: ""
            })
        ));
        assert!(matches!(
            ev(
                "GameState.DebugPrintOptions() -     target 1 entity=[entityName=瓷娃娃斯嘉丽 id=97 zone=PLAY zonePos=0 cardId=HERO_11s player=1] error=REQ_ENEMY_TARGET errorParam="
            ),
            PowerEvent::Options(OptionsEvent::Target {
                index: 1,
                error: "REQ_ENEMY_TARGET",
                ..
            })
        ));
        assert_eq!(
            ev("GameState.DebugPrintOptions() - id=3"),
            PowerEvent::Options(OptionsEvent::Header { id: 3 })
        );
        assert_eq!(
            ev(
                "GameState.SendOption() - selectedOption=1 selectedSubOption=-1 selectedTarget=0 selectedPosition=0"
            ),
            PowerEvent::Options(OptionsEvent::Send {
                option: 1,
                sub_option: -1,
                target: 0,
                position: 0
            })
        );
        assert_eq!(
            ev("GameState.DebugPrintPowerList() - Count=165"),
            PowerEvent::PowerListCount(165)
        );
        assert_eq!(
            ev("PowerProcessor.EndCurrentTaskList() - m_currentTaskList=2"),
            PowerEvent::EndCurrentTaskList(2)
        );
        assert_eq!(
            ev("Foo - Begin Spectating"),
            PowerEvent::Spectator(Spectator::BeginSpectating)
        );
        assert_eq!(
            ev("GameState.Whatever() - x"),
            PowerEvent::Unknown("GameState.Whatever() - x")
        );
        assert_eq!(
            ev("PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=1 tag=X value=1 junk"),
            PowerEvent::Unknown(
                "PowerTaskList.DebugPrintPower() - TAG_CHANGE Entity=1 tag=X value=1 junk"
            )
        );
    }

    #[test]
    fn lexer_end_to_end() {
        let log = b"D 23:56:11.0572520 GameState.DebugPrintPower() - CREATE_GAME\r\n\
D 23:56:11.0572520 PowerTaskList.DebugDump() - filtered\n\
short\n\
D 00:00:01.0000000 PowerTaskList.DebugPrintPower() - BLOCK_END\n";
        let clock = SessionClock {
            session_start_secs: Some(23 * 3600),
        };
        let mut lx = lex_power(log, &clock);
        let a = lx.next().unwrap().unwrap();
        assert_eq!(a.at.line_no, 1);
        assert_eq!(
            a.event,
            PowerEvent::Print(PowerSource::GameState, PrintPower::CreateGame)
        );
        assert_eq!(a.time.day_offset, 0);
        let b = lx.next().unwrap().unwrap();
        assert_eq!(b.at.line_no, 4);
        assert_eq!(b.time.day_offset, 1);
        assert!(lx.next().is_none());
        let s = lx.stats();
        assert_eq!((s.raw_lines, s.kept, s.filtered), (5, 2, 3));
    }

    #[test]
    fn invalid_utf8_is_an_error_not_a_panic() {
        let log = b"D 00:00:01.0000000 GameState.DebugPrintPower() - \xff\xfe BLOCK_END\nD 00:00:02.0000000 GameState.DebugPrintPower() - BLOCK_END";
        let items: Vec<_> = lex_power(log, &SessionClock::without_start()).collect();
        assert_eq!(items.len(), 2);
        assert!(items[0].is_err());
        assert!(items[1].is_ok());
    }
}
