//! Golden 用例（`proto_golden` example 与 `tests/codec_roundtrip.rs` 共用）。
//!
//! - [`rust_cases`]：Rust 编码、Swift 解码断言并复编，Rust 逐字节核对（Rust → Swift → Rust）；
//! - [`swift_cases`]：Swift 驱动（`tests/swift/roundtrip.swift`）照同样的值构造并编码，Rust 解码比对值、
//!   复编比对字节（Swift → Rust → Swift）。两边的值必须手工保持一致。

#![allow(dead_code)]

use hs_carddb::cards;
use hs_proto::wire::*;
use hs_proto::{Encode, SnapshotBuilder};

/// 一个用例：种类（决定按哪个类型解码）、名字、字节。
pub(crate) struct Case {
    pub(crate) kind: &'static str,
    pub(crate) name: &'static str,
    pub(crate) bytes: Vec<u8>,
}

fn case(kind: &'static str, name: &'static str, v: &impl Encode) -> Case {
    Case {
        kind,
        name,
        bytes: v.to_bytes(),
    }
}

/// 覆盖全部边界值的一行。
pub(crate) fn row_boundaries() -> CardRow {
    CardRow {
        card: CardRef::Known { card_idx: u32::MAX },
        count: i32::MIN,
        cost: i32::MAX,
        attack: -1,
        health: 0,
        is_created: true,
        zone_status: ZoneStatus::Burned,
        was_discarded: true,
        highlight_in_hand: true,
        jousted: true,
        extra_info: ExtraInfo::Incindius {
            turn_played: i32::MIN,
            counter: u16::MAX,
        },
        deck_list_index: Some(i64::MIN),
        suffix: Some("(+65535)".into()),
    }
}

fn row_fake() -> CardRow {
    CardRow {
        card: CardRef::Fake {
            card: FakeCard {
                original_card_idx: 7,
                card_type: Some(4),
                rarity: None,
                cost: Some(-3),
                tags: vec![
                    CardTag {
                        tag: 0,
                        value: i64::MAX,
                    },
                    CardTag {
                        tag: u32::MAX,
                        value: i64::MIN,
                    },
                ],
            },
        },
        count: 2,
        cost: 0,
        attack: 0,
        health: 0,
        is_created: false,
        zone_status: ZoneStatus::Graveyard,
        was_discarded: false,
        highlight_in_hand: false,
        jousted: false,
        extra_info: ExtraInfo::Assembled {
            first_half_dbf_id: 0,
            second_half_dbf_id: u32::MAX,
        },
        deck_list_index: Some(i64::MAX),
        suffix: None,
    }
}

fn row_unknown() -> CardRow {
    CardRow {
        card: CardRef::Unknown {
            card_id: "中文卡牌·测试🃏".into(),
        },
        count: 1,
        cost: 5,
        attack: 4,
        health: 3,
        is_created: false,
        zone_status: ZoneStatus::None,
        was_discarded: false,
        highlight_in_hand: false,
        jousted: false,
        extra_info: ExtraInfo::None,
        deck_list_index: None,
        suffix: None,
    }
}

/// 多面板、多种取值混合的一帧内容。
pub(crate) fn rich_panels() -> SnapshotPanels {
    SnapshotPanels {
        player_tracker: PlayerTrackerPanel {
            groups: Some(CardZoneGroups {
                deck: vec![row_boundaries()],
                hand: vec![],
                played: vec![row_fake(), row_unknown()],
            }),
            cards: vec![],
            top: vec![row_fake()],
            bottom: vec![],
            sideboards: vec![Sideboard {
                owner: CardRef::Known { card_idx: 1 },
                cards: vec![row_unknown()],
            }],
            godfrey_cards: vec![],
            counts: TrackerCounts {
                deck: i64::MAX,
                hand: i64::MIN,
                has_coin: true,
                game_started: false,
            },
        },
        opponent_tracker: OpponentTrackerPanel {
            cards: vec![row_unknown()],
            groups: None,
            godfrey_cards: vec![row_boundaries()],
            counts: TrackerCounts {
                deck: 30,
                hand: 3,
                has_coin: false,
                game_started: true,
            },
        },
        opponent_hand: OpponentHandPanel {
            cards: vec![
                OpponentHandCard {
                    entity_id: u32::MAX,
                    zone_pos: -1,
                    card: CardRef::None,
                    mark: CardMark::ShatterCombined,
                    turn: i64::MAX,
                    created: true,
                    creator_card: Some(CardRef::Unknown {
                        card_id: "创造者".into(),
                    }),
                    cost_reduction: i64::MIN,
                },
                OpponentHandCard {
                    entity_id: 0,
                    zone_pos: 1,
                    card: CardRef::Known { card_idx: 0 },
                    mark: CardMark::None,
                    turn: 0,
                    created: false,
                    creator_card: None,
                    cost_reduction: 0,
                },
            ],
        },
        session_state: SessionStatePanel {
            phase: SessionPhase::InGame {
                mode: GameMode::Other {
                    name: "冒险模式".into(),
                },
                game_type: "GT_RANKED".into(),
                format_type: "FT_STANDARD".into(),
            },
        },
        sync_alerts: SyncAlertsPanel {
            alerts: vec![
                SyncAlert::LogConfigMissing,
                SyncAlert::LogSectionMissing {
                    section: "Power".into(),
                },
                SyncAlert::LogSectionMisconfigured {
                    section: "Power".into(),
                    key: "Verbose".into(),
                },
                SyncAlert::GameNetLoggerMissing,
                SyncAlert::SessionDirMissing,
            ],
        },
        ..SnapshotPanels::default()
    }
}

/// [`rich_panels`] 只改对手手牌。
pub(crate) fn rich_panels_v2() -> SnapshotPanels {
    let mut p = rich_panels();
    p.opponent_hand.cards.pop();
    p
}

fn card_info_extreme() -> CardInfo {
    CardInfo {
        card_idx: u32::MAX,
        dbf_id: 0,
        card_id: String::new(),
        name_zh: "测试·卡名（含全角）".into(),
        name_en: "Test \"Card\" \\ name".into(),
        cost: i32::MIN,
        attack: i32::MAX,
        health: -1,
        card_class: u32::MAX,
        card_type: 0,
        rarity: 5,
        card_set: None,
        collectible: false,
        mechanics: vec![],
    }
}

/// Rust → Swift → Rust 用例。
pub(crate) fn rust_cases() -> Vec<Case> {
    let mut b = SnapshotBuilder::new();
    let empty = b.publish(&SnapshotPanels::default()).to_vec();
    let mut b = SnapshotBuilder::new();
    let v1 = b.publish(&rich_panels()).to_vec();
    let v2 = b.publish(&rich_panels_v2()).to_vec();
    let cs2_231 = hs_proto::card_info(cards::CS2_231).expect("CS2_231");
    vec![
        Case {
            kind: "meta",
            name: "schema_hash",
            bytes: hs_proto::SCHEMA_HASH.to_bytes(),
        },
        Case {
            kind: "frame",
            name: "empty",
            bytes: empty,
        },
        Case {
            kind: "frame",
            name: "rich_v1",
            bytes: v1,
        },
        Case {
            kind: "frame",
            name: "rich_v2",
            bytes: v2,
        },
        case("cardrow", "boundaries", &row_boundaries()),
        case("cardrow", "unknown_zh", &row_unknown()),
        case("cardinfo", "cs2_231", &cs2_231),
        case("cardinfo", "extreme", &card_info_extreme()),
        case("coldresp", "not_found", &ColdResponse::NotFound),
        case("coldresp", "card", &ColdResponse::Card { info: cs2_231 }),
        case(
            "coldresp",
            "error_zh",
            &ColdResponse::Error {
                message: "错误：未知请求".into(),
            },
        ),
    ]
}

fn settings_alternating() -> TrackerSettings {
    TrackerSettings {
        group_cards_by_zone: true,
        show_player_get: false,
        show_opponent_created: true,
        highlight_discarded: false,
        remove_cards_from_deck: true,
        highlight_cards_in_hand: false,
        clear_trackers_end: true,
    }
}

/// Swift → Rust → Swift 用例的期望值（Swift 驱动构造同样的值）。
pub(crate) fn swift_input_events() -> Vec<(&'static str, InputEvent)> {
    vec![
        (
            "hover_none",
            InputEvent::Hover {
                target: HoverTarget::None,
            },
        ),
        (
            "hover_card",
            InputEvent::Hover {
                target: HoverTarget::Card { card_idx: u32::MAX },
            },
        ),
        (
            "hover_entity",
            InputEvent::Hover {
                target: HoverTarget::Entity { entity_id: 0 },
            },
        ),
        (
            "settings",
            InputEvent::SettingsChanged {
                settings: settings_alternating(),
            },
        ),
        (
            "geometry",
            InputEvent::WindowGeometry {
                x: -1920.5,
                y: 0.0,
                width: 3840.0,
                height: f32::MAX,
                scale: f32::MIN_POSITIVE,
            },
        ),
        (
            "process",
            InputEvent::HearthstoneProcessState {
                running: true,
                frontmost: false,
            },
        ),
        (
            "deck_override",
            InputEvent::ManualDeckOverride {
                deck: Some(DeckDef {
                    player_class: "德鲁伊".into(),
                    cards: vec![
                        DeckCard {
                            card_id: "CS2_231".into(),
                            count: 2,
                        },
                        DeckCard {
                            card_id: String::new(),
                            count: u32::MAX,
                        },
                    ],
                    sideboards: vec![DeckSideboard {
                        owner_card_id: "ETC_080".into(),
                        cards: vec![DeckCard {
                            card_id: "CS2_231".into(),
                            count: 1,
                        }],
                    }],
                }),
            },
        ),
        (
            "deck_override_clear",
            InputEvent::ManualDeckOverride { deck: None },
        ),
        (
            "link_opponent_empty",
            InputEvent::LinkOpponentDeck {
                cards: Some(vec![]),
            },
        ),
        (
            "link_opponent_clear",
            InputEvent::LinkOpponentDeck { cards: None },
        ),
        (
            "mirror_hint",
            InputEvent::OptionalMirrorHint {
                key: "opponent_name".into(),
                value: "对手#1234".into(),
            },
        ),
    ]
}

/// Swift 构造的冷查询请求。
pub(crate) fn swift_cold_requests() -> Vec<(&'static str, ColdRequest)> {
    vec![
        ("card_info", ColdRequest::CardInfo { card_idx: 0 }),
        (
            "by_card_id",
            ColdRequest::CardByCardId {
                card_id: "CS2_231".into(),
            },
        ),
        ("by_dbf_id", ColdRequest::CardByDbfId { dbf_id: u32::MAX }),
    ]
}

/// Swift 构造的引擎配置。
pub(crate) fn swift_engine_configs() -> Vec<(&'static str, EngineConfig)> {
    vec![
        (
            "full",
            EngineConfig {
                logs_root: "/Applications/Hearthstone/Logs".into(),
                log_config_path: "/Users/测试/Library/Preferences/Blizzard/Hearthstone/log.config"
                    .into(),
                corpus_root: Some("/Volumes/GM7/hstracker-corpus".into()),
                settings: settings_alternating(),
            },
        ),
        (
            "no_corpus",
            EngineConfig {
                logs_root: String::new(),
                log_config_path: String::new(),
                corpus_root: None,
                settings: TrackerSettings {
                    group_cards_by_zone: false,
                    show_player_get: true,
                    show_opponent_created: false,
                    highlight_discarded: true,
                    remove_cards_from_deck: false,
                    highlight_cards_in_hand: true,
                    clear_trackers_end: false,
                },
            },
        ),
    ]
}
