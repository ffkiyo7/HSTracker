// 由 `scripts/build-rust.sh xtask sync-cards` 生成，勿手改；`xtask sync-cards --check` 校验新鲜度。
//
// 来源：`HSTracker/Logging/Enums/{Zone,Step,PlayState,Mulligan,State,TagClass}.swift`。
// 旧版 `TagChangeHandler.parseTag` 按这些枚举的 `init?(rawString:)` 解析对应标签的 `value=`。

/// Swift `Zone`（`Zone.swift`），值 = rawValue。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    Invalid,
    Play,
    Deck,
    Hand,
    Graveyard,
    Removedfromgame,
    Setaside,
    Secret,
    LettuceAbility,
    Cosmetic,
    /// Swift 枚举里没有的值（新数据兜底，不打断编译）。
    Other(u32),
}

impl Zone {
    /// 按值取枚举；未知值落到 `Other`。
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Invalid,
            1 => Self::Play,
            2 => Self::Deck,
            3 => Self::Hand,
            4 => Self::Graveyard,
            5 => Self::Removedfromgame,
            6 => Self::Setaside,
            7 => Self::Secret,
            8 => Self::LettuceAbility,
            9 => Self::Cosmetic,
            _ => Self::Other(v),
        }
    }

    /// 枚举值。
    pub const fn to_u32(self) -> u32 {
        match self {
            Self::Invalid => 0,
            Self::Play => 1,
            Self::Deck => 2,
            Self::Hand => 3,
            Self::Graveyard => 4,
            Self::Removedfromgame => 5,
            Self::Setaside => 6,
            Self::Secret => 7,
            Self::LettuceAbility => 8,
            Self::Cosmetic => 9,
            Self::Other(v) => v,
        }
    }

    /// Swift case 名；`Other` 返回 `None`。
    pub const fn swift_name(self) -> Option<&'static str> {
        match self {
            Self::Invalid => Some("invalid"),
            Self::Play => Some("play"),
            Self::Deck => Some("deck"),
            Self::Hand => Some("hand"),
            Self::Graveyard => Some("graveyard"),
            Self::Removedfromgame => Some("removedfromgame"),
            Self::Setaside => Some("setaside"),
            Self::Secret => Some("secret"),
            Self::LettuceAbility => Some("lettuce_ability"),
            Self::Cosmetic => Some("cosmetic"),
            Self::Other(_) => None,
        }
    }

    /// 按日志里的名字取枚举，语义同 Swift `init?(rawString:)` 的按名部分：ASCII 小写后
    /// 等于 Swift case 名。只认名字；数字退回由调用方按 `from_u32` 判断是否已知值。
    pub fn from_log_name(name: &str) -> Option<Self> {
        const NAMES: [(&str, Zone); 10] = [
            ("invalid", Zone::Invalid),
            ("play", Zone::Play),
            ("deck", Zone::Deck),
            ("hand", Zone::Hand),
            ("graveyard", Zone::Graveyard),
            ("removedfromgame", Zone::Removedfromgame),
            ("setaside", Zone::Setaside),
            ("secret", Zone::Secret),
            ("lettuce_ability", Zone::LettuceAbility),
            ("cosmetic", Zone::Cosmetic),
        ];
        const ZONE_SLOTS: [u16; 64] = [
            0, 0, 0, 0, 7, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 5, 0, 0, 0,
            0, 1, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 8, 0, 0,
            0, 0, 3, 6, 0, 0, 0, 0, 10, 0, 0, 0, 0, 0, 0, 0,
        ];
        let mut h = log_name_hash(name) as usize & 63;
        loop {
            let slot = ZONE_SLOTS[h] as usize;
            if slot == 0 {
                return None;
            }
            let (case, value) = NAMES[slot - 1];
            if case.eq_ignore_ascii_case(name) {
                return Some(value);
            }
            h = (h + 1) & 63;
        }
    }
}

/// Swift `Step`（`Step.swift`），值 = rawValue。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    Invalid,
    BeginFirst,
    BeginShuffle,
    BeginDraw,
    BeginMulligan,
    MainBegin,
    MainReady,
    MainResource,
    MainDraw,
    MainStart,
    MainAction,
    MainCombat,
    MainEnd,
    MainNext,
    FinalWrapup,
    FinalGameover,
    MainCleanup,
    MainStartTriggers,
    MainSetActionStepType,
    MainPreAction,
    MainPostAction,
    /// Swift 枚举里没有的值（新数据兜底，不打断编译）。
    Other(u32),
}

impl Step {
    /// 按值取枚举；未知值落到 `Other`。
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Invalid,
            1 => Self::BeginFirst,
            2 => Self::BeginShuffle,
            3 => Self::BeginDraw,
            4 => Self::BeginMulligan,
            5 => Self::MainBegin,
            6 => Self::MainReady,
            7 => Self::MainResource,
            8 => Self::MainDraw,
            9 => Self::MainStart,
            10 => Self::MainAction,
            11 => Self::MainCombat,
            12 => Self::MainEnd,
            13 => Self::MainNext,
            14 => Self::FinalWrapup,
            15 => Self::FinalGameover,
            16 => Self::MainCleanup,
            17 => Self::MainStartTriggers,
            18 => Self::MainSetActionStepType,
            19 => Self::MainPreAction,
            20 => Self::MainPostAction,
            _ => Self::Other(v),
        }
    }

    /// 枚举值。
    pub const fn to_u32(self) -> u32 {
        match self {
            Self::Invalid => 0,
            Self::BeginFirst => 1,
            Self::BeginShuffle => 2,
            Self::BeginDraw => 3,
            Self::BeginMulligan => 4,
            Self::MainBegin => 5,
            Self::MainReady => 6,
            Self::MainResource => 7,
            Self::MainDraw => 8,
            Self::MainStart => 9,
            Self::MainAction => 10,
            Self::MainCombat => 11,
            Self::MainEnd => 12,
            Self::MainNext => 13,
            Self::FinalWrapup => 14,
            Self::FinalGameover => 15,
            Self::MainCleanup => 16,
            Self::MainStartTriggers => 17,
            Self::MainSetActionStepType => 18,
            Self::MainPreAction => 19,
            Self::MainPostAction => 20,
            Self::Other(v) => v,
        }
    }

    /// Swift case 名；`Other` 返回 `None`。
    pub const fn swift_name(self) -> Option<&'static str> {
        match self {
            Self::Invalid => Some("invalid"),
            Self::BeginFirst => Some("begin_first"),
            Self::BeginShuffle => Some("begin_shuffle"),
            Self::BeginDraw => Some("begin_draw"),
            Self::BeginMulligan => Some("begin_mulligan"),
            Self::MainBegin => Some("main_begin"),
            Self::MainReady => Some("main_ready"),
            Self::MainResource => Some("main_resource"),
            Self::MainDraw => Some("main_draw"),
            Self::MainStart => Some("main_start"),
            Self::MainAction => Some("main_action"),
            Self::MainCombat => Some("main_combat"),
            Self::MainEnd => Some("main_end"),
            Self::MainNext => Some("main_next"),
            Self::FinalWrapup => Some("final_wrapup"),
            Self::FinalGameover => Some("final_gameover"),
            Self::MainCleanup => Some("main_cleanup"),
            Self::MainStartTriggers => Some("main_start_triggers"),
            Self::MainSetActionStepType => Some("main_set_action_step_type"),
            Self::MainPreAction => Some("main_pre_action"),
            Self::MainPostAction => Some("main_post_action"),
            Self::Other(_) => None,
        }
    }

    /// 按日志里的名字取枚举，语义同 Swift `init?(rawString:)` 的按名部分：ASCII 小写后
    /// 等于 Swift case 名。只认名字；数字退回由调用方按 `from_u32` 判断是否已知值。
    pub fn from_log_name(name: &str) -> Option<Self> {
        const NAMES: [(&str, Step); 21] = [
            ("invalid", Step::Invalid),
            ("begin_first", Step::BeginFirst),
            ("begin_shuffle", Step::BeginShuffle),
            ("begin_draw", Step::BeginDraw),
            ("begin_mulligan", Step::BeginMulligan),
            ("main_begin", Step::MainBegin),
            ("main_ready", Step::MainReady),
            ("main_resource", Step::MainResource),
            ("main_draw", Step::MainDraw),
            ("main_start", Step::MainStart),
            ("main_action", Step::MainAction),
            ("main_combat", Step::MainCombat),
            ("main_end", Step::MainEnd),
            ("main_next", Step::MainNext),
            ("final_wrapup", Step::FinalWrapup),
            ("final_gameover", Step::FinalGameover),
            ("main_cleanup", Step::MainCleanup),
            ("main_start_triggers", Step::MainStartTriggers),
            ("main_set_action_step_type", Step::MainSetActionStepType),
            ("main_pre_action", Step::MainPreAction),
            ("main_post_action", Step::MainPostAction),
        ];
        const STEP_SLOTS: [u16; 128] = [
            0, 0, 0, 0, 0, 0, 7, 18, 5, 13, 0, 0, 0, 0, 10, 0,
            0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 11, 0, 0, 0, 14, 0, 0, 0, 8, 16, 19,
            15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 21, 0,
            0, 0, 0, 0, 0, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 17,
            0, 0, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0,
            0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0,
        ];
        let mut h = log_name_hash(name) as usize & 127;
        loop {
            let slot = STEP_SLOTS[h] as usize;
            if slot == 0 {
                return None;
            }
            let (case, value) = NAMES[slot - 1];
            if case.eq_ignore_ascii_case(name) {
                return Some(value);
            }
            h = (h + 1) & 127;
        }
    }
}

/// Swift `PlayState`（`PlayState.swift`），值 = rawValue。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayState {
    Invalid,
    Playing,
    Winning,
    Losing,
    Won,
    Lost,
    Tied,
    Disconnected,
    Conceded,
    /// Swift 枚举里没有的值（新数据兜底，不打断编译）。
    Other(u32),
}

impl PlayState {
    /// 按值取枚举；未知值落到 `Other`。
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Invalid,
            1 => Self::Playing,
            2 => Self::Winning,
            3 => Self::Losing,
            4 => Self::Won,
            5 => Self::Lost,
            6 => Self::Tied,
            7 => Self::Disconnected,
            8 => Self::Conceded,
            _ => Self::Other(v),
        }
    }

    /// 枚举值。
    pub const fn to_u32(self) -> u32 {
        match self {
            Self::Invalid => 0,
            Self::Playing => 1,
            Self::Winning => 2,
            Self::Losing => 3,
            Self::Won => 4,
            Self::Lost => 5,
            Self::Tied => 6,
            Self::Disconnected => 7,
            Self::Conceded => 8,
            Self::Other(v) => v,
        }
    }

    /// Swift case 名；`Other` 返回 `None`。
    pub const fn swift_name(self) -> Option<&'static str> {
        match self {
            Self::Invalid => Some("invalid"),
            Self::Playing => Some("playing"),
            Self::Winning => Some("winning"),
            Self::Losing => Some("losing"),
            Self::Won => Some("won"),
            Self::Lost => Some("lost"),
            Self::Tied => Some("tied"),
            Self::Disconnected => Some("disconnected"),
            Self::Conceded => Some("conceded"),
            Self::Other(_) => None,
        }
    }

    /// 按日志里的名字取枚举，语义同 Swift `init?(rawString:)` 的按名部分：ASCII 小写后
    /// 等于 Swift case 名。只认名字；数字退回由调用方按 `from_u32` 判断是否已知值。
    pub fn from_log_name(name: &str) -> Option<Self> {
        const NAMES: [(&str, PlayState); 9] = [
            ("invalid", PlayState::Invalid),
            ("playing", PlayState::Playing),
            ("winning", PlayState::Winning),
            ("losing", PlayState::Losing),
            ("won", PlayState::Won),
            ("lost", PlayState::Lost),
            ("tied", PlayState::Tied),
            ("disconnected", PlayState::Disconnected),
            ("conceded", PlayState::Conceded),
        ];
        const PLAY_STATE_SLOTS: [u16; 64] = [
            8, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 6,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0,
            0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 7, 0,
            3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4,
        ];
        let mut h = log_name_hash(name) as usize & 63;
        loop {
            let slot = PLAY_STATE_SLOTS[h] as usize;
            if slot == 0 {
                return None;
            }
            let (case, value) = NAMES[slot - 1];
            if case.eq_ignore_ascii_case(name) {
                return Some(value);
            }
            h = (h + 1) & 63;
        }
    }
}

/// Swift `Mulligan`（`Mulligan.swift`），值 = rawValue。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mulligan {
    Invalid,
    Input,
    Dealing,
    Waiting,
    Done,
    /// Swift 枚举里没有的值（新数据兜底，不打断编译）。
    Other(u32),
}

impl Mulligan {
    /// 按值取枚举；未知值落到 `Other`。
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Invalid,
            1 => Self::Input,
            2 => Self::Dealing,
            3 => Self::Waiting,
            4 => Self::Done,
            _ => Self::Other(v),
        }
    }

    /// 枚举值。
    pub const fn to_u32(self) -> u32 {
        match self {
            Self::Invalid => 0,
            Self::Input => 1,
            Self::Dealing => 2,
            Self::Waiting => 3,
            Self::Done => 4,
            Self::Other(v) => v,
        }
    }

    /// Swift case 名；`Other` 返回 `None`。
    pub const fn swift_name(self) -> Option<&'static str> {
        match self {
            Self::Invalid => Some("invalid"),
            Self::Input => Some("input"),
            Self::Dealing => Some("dealing"),
            Self::Waiting => Some("waiting"),
            Self::Done => Some("done"),
            Self::Other(_) => None,
        }
    }

    /// 按日志里的名字取枚举，语义同 Swift `init?(rawString:)` 的按名部分：ASCII 小写后
    /// 等于 Swift case 名。只认名字；数字退回由调用方按 `from_u32` 判断是否已知值。
    pub fn from_log_name(name: &str) -> Option<Self> {
        const NAMES: [(&str, Mulligan); 5] = [
            ("invalid", Mulligan::Invalid),
            ("input", Mulligan::Input),
            ("dealing", Mulligan::Dealing),
            ("waiting", Mulligan::Waiting),
            ("done", Mulligan::Done),
        ];
        const MULLIGAN_SLOTS: [u16; 32] = [
            0, 1, 5, 2, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0,
            0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let mut h = log_name_hash(name) as usize & 31;
        loop {
            let slot = MULLIGAN_SLOTS[h] as usize;
            if slot == 0 {
                return None;
            }
            let (case, value) = NAMES[slot - 1];
            if case.eq_ignore_ascii_case(name) {
                return Some(value);
            }
            h = (h + 1) & 31;
        }
    }
}

/// Swift `State`（`State.swift`），值 = rawValue。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Invalid,
    Loading,
    Running,
    Complete,
    /// Swift 枚举里没有的值（新数据兜底，不打断编译）。
    Other(u32),
}

impl State {
    /// 按值取枚举；未知值落到 `Other`。
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Invalid,
            1 => Self::Loading,
            2 => Self::Running,
            3 => Self::Complete,
            _ => Self::Other(v),
        }
    }

    /// 枚举值。
    pub const fn to_u32(self) -> u32 {
        match self {
            Self::Invalid => 0,
            Self::Loading => 1,
            Self::Running => 2,
            Self::Complete => 3,
            Self::Other(v) => v,
        }
    }

    /// Swift case 名；`Other` 返回 `None`。
    pub const fn swift_name(self) -> Option<&'static str> {
        match self {
            Self::Invalid => Some("invalid"),
            Self::Loading => Some("loading"),
            Self::Running => Some("running"),
            Self::Complete => Some("complete"),
            Self::Other(_) => None,
        }
    }

    /// 按日志里的名字取枚举，语义同 Swift `init?(rawString:)` 的按名部分：ASCII 小写后
    /// 等于 Swift case 名。只认名字；数字退回由调用方按 `from_u32` 判断是否已知值。
    pub fn from_log_name(name: &str) -> Option<Self> {
        const NAMES: [(&str, State); 4] = [
            ("invalid", State::Invalid),
            ("loading", State::Loading),
            ("running", State::Running),
            ("complete", State::Complete),
        ];
        const STATE_SLOTS: [u16; 16] = [
            0, 1, 3, 0, 0, 0, 0, 0, 4, 0, 0, 2, 0, 0, 0, 0,
        ];
        let mut h = log_name_hash(name) as usize & 15;
        loop {
            let slot = STATE_SLOTS[h] as usize;
            if slot == 0 {
                return None;
            }
            let (case, value) = NAMES[slot - 1];
            if case.eq_ignore_ascii_case(name) {
                return Some(value);
            }
            h = (h + 1) & 15;
        }
    }
}

/// Swift `TagClass`（`TagClass.swift`），值 = rawValue。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagClass {
    Invalid,
    Deathknight,
    Druid,
    Hunter,
    Mage,
    Paladin,
    Priest,
    Rogue,
    Shaman,
    Warlock,
    Warrior,
    Dream,
    Whizbang,
    Demonhunter,
    /// Swift 枚举里没有的值（新数据兜底，不打断编译）。
    Other(u32),
}

impl TagClass {
    /// 按值取枚举；未知值落到 `Other`。
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Invalid,
            1 => Self::Deathknight,
            2 => Self::Druid,
            3 => Self::Hunter,
            4 => Self::Mage,
            5 => Self::Paladin,
            6 => Self::Priest,
            7 => Self::Rogue,
            8 => Self::Shaman,
            9 => Self::Warlock,
            10 => Self::Warrior,
            11 => Self::Dream,
            12 => Self::Whizbang,
            13 => Self::Demonhunter,
            _ => Self::Other(v),
        }
    }

    /// 枚举值。
    pub const fn to_u32(self) -> u32 {
        match self {
            Self::Invalid => 0,
            Self::Deathknight => 1,
            Self::Druid => 2,
            Self::Hunter => 3,
            Self::Mage => 4,
            Self::Paladin => 5,
            Self::Priest => 6,
            Self::Rogue => 7,
            Self::Shaman => 8,
            Self::Warlock => 9,
            Self::Warrior => 10,
            Self::Dream => 11,
            Self::Whizbang => 12,
            Self::Demonhunter => 13,
            Self::Other(v) => v,
        }
    }

    /// Swift case 名；`Other` 返回 `None`。
    pub const fn swift_name(self) -> Option<&'static str> {
        match self {
            Self::Invalid => Some("invalid"),
            Self::Deathknight => Some("deathknight"),
            Self::Druid => Some("druid"),
            Self::Hunter => Some("hunter"),
            Self::Mage => Some("mage"),
            Self::Paladin => Some("paladin"),
            Self::Priest => Some("priest"),
            Self::Rogue => Some("rogue"),
            Self::Shaman => Some("shaman"),
            Self::Warlock => Some("warlock"),
            Self::Warrior => Some("warrior"),
            Self::Dream => Some("dream"),
            Self::Whizbang => Some("whizbang"),
            Self::Demonhunter => Some("demonhunter"),
            Self::Other(_) => None,
        }
    }

    /// 按日志里的名字取枚举，语义同 Swift `init?(rawString:)` 的按名部分：ASCII 小写后
    /// 等于 Swift case 名。只认名字；数字退回由调用方按 `from_u32` 判断是否已知值。
    pub fn from_log_name(name: &str) -> Option<Self> {
        const NAMES: [(&str, TagClass); 14] = [
            ("invalid", TagClass::Invalid),
            ("deathknight", TagClass::Deathknight),
            ("druid", TagClass::Druid),
            ("hunter", TagClass::Hunter),
            ("mage", TagClass::Mage),
            ("paladin", TagClass::Paladin),
            ("priest", TagClass::Priest),
            ("rogue", TagClass::Rogue),
            ("shaman", TagClass::Shaman),
            ("warlock", TagClass::Warlock),
            ("warrior", TagClass::Warrior),
            ("dream", TagClass::Dream),
            ("whizbang", TagClass::Whizbang),
            ("demonhunter", TagClass::Demonhunter),
        ];
        const TAG_CLASS_SLOTS: [u16; 64] = [
            10, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 13, 0,
            11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6, 12, 0, 0,
            0, 1, 0, 0, 0, 0, 14, 0, 0, 0, 0, 5, 8, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 4, 3, 0, 0, 2, 0, 0, 9, 0,
        ];
        let mut h = log_name_hash(name) as usize & 63;
        loop {
            let slot = TAG_CLASS_SLOTS[h] as usize;
            if slot == 0 {
                return None;
            }
            let (case, value) = NAMES[slot - 1];
            if case.eq_ignore_ascii_case(name) {
                return Some(value);
            }
            h = (h + 1) & 63;
        }
    }
}

/// 日志名查找用的哈希：FNV-1a（32 位）作用于 ASCII 小写后的字节，再折叠高 16 位。
#[inline]
fn log_name_hash(name: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in name.as_bytes() {
        h ^= b.to_ascii_lowercase() as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^ (h >> 16)
}
