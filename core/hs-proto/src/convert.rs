//! `hs-model` 视图 → 协议类型（只单向：前端不回传快照）；输入事件里的设置 / 卡组反向转回 `hs-model`。
//!
//! 引擎视图（`hs_engine::views::*`）产出的都是 `hs-model` 类型，组装成 [`SnapshotPanels`] 的那几行
//! 胶水放在同时依赖引擎与协议的下游（阶段 4 `hs-app`，测试里直接写），本 crate 不依赖 `hs-engine`。
//!
//! [`SnapshotPanels`]: crate::wire::SnapshotPanels

use hs_model as m;

use crate::wire as w;

impl From<&m::EntityCardRef> for w::CardRef {
    fn from(c: &m::EntityCardRef) -> Self {
        match c {
            m::EntityCardRef::None => Self::None,
            m::EntityCardRef::Known(idx) => Self::Known { card_idx: idx.0 },
            m::EntityCardRef::Fake(spec) => Self::Fake {
                card: w::FakeCard {
                    original_card_idx: spec.original_card_id.0,
                    card_type: spec.card_type.map(|t| t.to_u32()),
                    rarity: spec.rarity.map(|r| r.to_u32()),
                    cost: spec.cost,
                    tags: spec
                        .tags()
                        .iter()
                        .map(|(tag, value)| w::CardTag {
                            tag: tag.to_u32(),
                            value: *value,
                        })
                        .collect(),
                },
            },
            m::EntityCardRef::RawUnknown(id) => Self::Unknown {
                card_id: id.to_string(),
            },
        }
    }
}

impl From<m::ExtraInfo> for w::ExtraInfo {
    fn from(e: m::ExtraInfo) -> Self {
        match e {
            m::ExtraInfo::None => Self::None,
            m::ExtraInfo::Incindius {
                turn_played,
                counter,
            } => Self::Incindius {
                turn_played,
                counter,
            },
            m::ExtraInfo::Assembled {
                first_half_dbf_id,
                second_half_dbf_id,
            } => Self::Assembled {
                first_half_dbf_id: first_half_dbf_id.0,
                second_half_dbf_id: second_half_dbf_id.0,
            },
        }
    }
}

impl From<m::CardZoneStatus> for w::ZoneStatus {
    fn from(s: m::CardZoneStatus) -> Self {
        match s {
            m::CardZoneStatus::None => Self::None,
            m::CardZoneStatus::Graveyard => Self::Graveyard,
            m::CardZoneStatus::Burned => Self::Burned,
        }
    }
}

impl From<&m::CardRow> for w::CardRow {
    fn from(r: &m::CardRow) -> Self {
        Self {
            card: (&r.card).into(),
            count: r.count,
            cost: r.cost,
            attack: r.attack,
            health: r.health,
            is_created: r.is_created,
            zone_status: r.zone_status.into(),
            was_discarded: r.was_discarded,
            highlight_in_hand: r.highlight_in_hand,
            jousted: r.jousted,
            extra_info: r.extra_info.into(),
            deck_list_index: r.deck_list_index,
            suffix: r.suffix(),
        }
    }
}

fn rows(rs: &[m::CardRow]) -> Vec<w::CardRow> {
    rs.iter().map(Into::into).collect()
}

impl From<&m::CardZoneGroups> for w::CardZoneGroups {
    fn from(g: &m::CardZoneGroups) -> Self {
        Self {
            deck: rows(&g.deck),
            hand: rows(&g.hand),
            played: rows(&g.played),
        }
    }
}

impl From<m::TrackerCounts> for w::TrackerCounts {
    fn from(c: m::TrackerCounts) -> Self {
        Self {
            deck: c.deck,
            hand: c.hand,
            has_coin: c.has_coin,
            game_started: c.game_started,
        }
    }
}

impl From<&m::PlayerTrackerView> for w::PlayerTrackerPanel {
    fn from(v: &m::PlayerTrackerView) -> Self {
        Self {
            groups: v.groups.as_ref().map(Into::into),
            cards: rows(&v.cards),
            top: rows(&v.top),
            bottom: rows(&v.bottom),
            sideboards: v
                .sideboards
                .iter()
                .map(|s| w::Sideboard {
                    owner: (&s.owner).into(),
                    cards: rows(&s.cards),
                })
                .collect(),
            godfrey_cards: rows(&v.godfrey_cards),
            counts: v.counts.into(),
        }
    }
}

impl From<&m::OpponentTrackerView> for w::OpponentTrackerPanel {
    fn from(v: &m::OpponentTrackerView) -> Self {
        Self {
            cards: rows(&v.cards),
            groups: v.groups.as_ref().map(Into::into),
            godfrey_cards: rows(&v.godfrey_cards),
            counts: v.counts.into(),
        }
    }
}

impl From<m::CardMark> for w::CardMark {
    fn from(c: m::CardMark) -> Self {
        match c {
            m::CardMark::None => Self::None,
            m::CardMark::Coin => Self::Coin,
            m::CardMark::Returned => Self::Returned,
            m::CardMark::Mulliganed => Self::Mulliganed,
            m::CardMark::Created => Self::Created,
            m::CardMark::DrawnByEntity => Self::DrawnByEntity,
            m::CardMark::Kept => Self::Kept,
            m::CardMark::Forged => Self::Forged,
            m::CardMark::Shattered => Self::Shattered,
            m::CardMark::ShatterCombined => Self::ShatterCombined,
            m::CardMark::Prepared => Self::Prepared,
        }
    }
}

impl From<&[m::OpponentHandCard]> for w::OpponentHandPanel {
    fn from(hand: &[m::OpponentHandCard]) -> Self {
        Self {
            cards: hand
                .iter()
                .map(|c| w::OpponentHandCard {
                    entity_id: c.id,
                    zone_pos: c.zone_pos,
                    card: (&c.card).into(),
                    mark: c.mark.into(),
                    turn: c.turn,
                    created: c.created,
                    creator_card: c.creator_card.as_ref().map(Into::into),
                    cost_reduction: c.cost_reduction,
                })
                .collect(),
        }
    }
}

impl From<&m::Mode> for w::GameMode {
    fn from(mode: &m::Mode) -> Self {
        match mode {
            m::Mode::Invalid => Self::Invalid,
            m::Mode::Gameplay => Self::Gameplay,
            m::Mode::Hub => Self::Hub,
            m::Mode::Tournament => Self::Tournament,
            m::Mode::Adventure => Self::Adventure,
            m::Mode::Other(name) => Self::Other {
                name: name.to_string(),
            },
        }
    }
}

impl From<&m::SessionView> for w::SessionStatePanel {
    fn from(s: &m::SessionView) -> Self {
        let phase = match s {
            m::SessionView::Idle => w::SessionPhase::Idle,
            m::SessionView::InQueue {
                find_game_state,
                deck_bound,
            } => w::SessionPhase::InQueue {
                find_game_state: find_game_state.clone(),
                deck_bound: *deck_bound,
            },
            m::SessionView::InGame {
                mode,
                game_type,
                format_type,
            } => w::SessionPhase::InGame {
                mode: mode.into(),
                game_type: game_type.clone(),
                format_type: format_type.clone(),
            },
        };
        Self { phase }
    }
}

impl From<m::TrackerSettings> for w::TrackerSettings {
    fn from(s: m::TrackerSettings) -> Self {
        Self {
            group_cards_by_zone: s.group_cards_by_zone,
            show_player_get: s.show_player_get,
            show_opponent_created: s.show_opponent_created,
            highlight_discarded: s.highlight_discarded,
            remove_cards_from_deck: s.remove_cards_from_deck,
            highlight_cards_in_hand: s.highlight_cards_in_hand,
            clear_trackers_end: s.clear_trackers_end,
        }
    }
}

impl From<&w::TrackerSettings> for m::TrackerSettings {
    fn from(s: &w::TrackerSettings) -> Self {
        Self {
            group_cards_by_zone: s.group_cards_by_zone,
            show_player_get: s.show_player_get,
            show_opponent_created: s.show_opponent_created,
            highlight_discarded: s.highlight_discarded,
            remove_cards_from_deck: s.remove_cards_from_deck,
            highlight_cards_in_hand: s.highlight_cards_in_hand,
            clear_trackers_end: s.clear_trackers_end,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hs_carddb::cards;
    use hs_model::{CardIdx, CardType, DbfId, FakeCardSpec, GameTag};

    #[test]
    fn card_refs_keep_every_field() {
        assert_eq!(
            w::CardRef::from(&m::EntityCardRef::Known(CardIdx(42))),
            w::CardRef::Known { card_idx: 42 }
        );
        let mut spec = FakeCardSpec::new(cards::CATA_136);
        spec.card_type = Some(CardType::Minion);
        spec.cost = Some(3);
        spec.set_tag(GameTag::Elite, 1);
        let w::CardRef::Fake { card } = w::CardRef::from(&m::EntityCardRef::from(spec)) else {
            panic!()
        };
        assert_eq!(card.original_card_idx, cards::CATA_136.0);
        assert_eq!(card.card_type, Some(CardType::Minion.to_u32()));
        assert_eq!(card.rarity, None);
        assert_eq!(card.cost, Some(3));
        assert_eq!(
            card.tags,
            vec![w::CardTag {
                tag: GameTag::Elite.to_u32(),
                value: 1
            }]
        );
        assert_eq!(
            w::CardRef::from(&m::EntityCardRef::from_log("PET_15_4")),
            w::CardRef::Unknown {
                card_id: "PET_15_4".into()
            }
        );
    }

    #[test]
    fn rows_carry_suffix_and_extra_info() {
        let mut row = m::CardRow::new(m::EntityCardRef::Known(cards::CS2_231));
        row.extra_info = m::ExtraInfo::Incindius {
            turn_played: 4,
            counter: 2,
        };
        let wire = w::CardRow::from(&row);
        assert_eq!(wire.suffix.as_deref(), Some("(+2)"));
        assert_eq!(
            wire.extra_info,
            w::ExtraInfo::Incindius {
                turn_played: 4,
                counter: 2
            }
        );
        row.extra_info = m::ExtraInfo::Assembled {
            first_half_dbf_id: DbfId(7),
            second_half_dbf_id: DbfId(0),
        };
        assert_eq!(w::CardRow::from(&row).suffix, None);
    }

    #[test]
    fn settings_round_trip() {
        let s = m::TrackerSettings {
            show_player_get: true,
            clear_trackers_end: true,
            ..m::TrackerSettings::default()
        };
        assert_eq!(m::TrackerSettings::from(&w::TrackerSettings::from(s)), s);
    }
}
