//! 奥秘推导的接线（T3-04）：旧版各处 `secretsManager` 调用 → [`hs_rules::secrets::Secrets`]。
//!
//! 每个函数注明旧版的调用点；这里只负责凑上下文和「该不该调」，排除条件全在 `hs-rules`。

use hs_carddb::Race;
use hs_model::{GameTag, TagClass, Zone};
use hs_rules::secrets::{SecretCheck, SecretCtx, Secrets};

use crate::state::{DeferredCheck, Entity, GameState, Side};

/// 以当前场面处理一个事件。
fn with<R>(st: &mut GameState, f: impl FnOnce(&mut Secrets, &SecretCtx<'_>) -> R) -> R {
    let ctx = SecretCtx {
        entities: &st.entities,
        player_id: st.player.id,
        opponent_id: st.opponent.id,
        turn: st.turn_number(),
        // 照抄旧版：`PROPOSED_ATTACKER` / `PROPOSED_DEFENDER` 记进了 `proposedAttackerEntityId` 等字段，
        // 而快速战斗读的 `Game.proposedAttacker`（Game.swift:1450）从来没人写，恒为 0。
        proposed_attack: None,
    };
    f(&mut st.rules.secrets, &ctx)
}

/// 同 [`with`]，另带一个实体；实体不存在就不做。
fn with_entity(st: &mut GameState, id: u32, f: impl FnOnce(&mut Secrets, &SecretCtx<'_>, &Entity)) {
    with(st, |s, ctx| {
        if let Some(e) = ctx.entities.get(id) {
            f(s, ctx, e);
        }
    });
}

fn defer(st: &mut GameState, check: Option<SecretCheck>) {
    st.deferred_checks.extend(check.map(DeferredCheck::Secret));
}

fn is_player_turn(st: &GameState) -> bool {
    st.player_entity()
        .is_some_and(|p| p.has(GameTag::CurrentPlayer))
}

/// 排空延迟检查时执行。
pub(crate) fn run_check(st: &mut GameState, check: SecretCheck) {
    with(st, |s, ctx| s.run_check(ctx, check));
}

// ---- 奥秘的来去 ----

/// 对手挂上奥秘（`opponentSecretPlayed`，Game.swift:4162）。
pub(crate) fn opponent_secret_played(st: &mut GameState, id: u32) {
    // 旧版要先定出职业：`CLASS` 认得就用它，不认得退回对手的职业，都没有就不加。
    let known_class = st
        .entities
        .get(id)
        .and_then(|e| u32::try_from(e.tag(GameTag::Class)).ok())
        .is_some_and(|c| !matches!(TagClass::from_u32(c), TagClass::Other(_)));
    if known_class || st.opponent.original_class.is_some() {
        with_entity(st, id, Secrets::new_secret);
    }
}

/// 场上或奥秘区的实体换了控制者（`opponentStolen`，Game.swift:4313；`playerStolen`，:4019）。
pub(crate) fn stolen(st: &mut GameState, id: u32, by: Side) {
    if !st.entities.get(id).is_some_and(Entity::is_secret) {
        return;
    }
    match by {
        Side::Player => remove(st, id),
        // 旧版拿 `CLASS` 的数字去查职业名，从来查不到，于是总要退回对手的职业。
        Side::Opponent if st.opponent.original_class.is_some() => {
            with_entity(st, id, Secrets::new_secret);
        }
        Side::Opponent => {}
    }
}

/// 奥秘离开奥秘区（`zoneChangeFromSecret`，TagChangeActions.swift:1260；
/// `handleOpponentSecretRemove`，Game.swift:4277）。
pub(crate) fn remove(st: &mut GameState, id: u32) {
    with_entity(st, id, Secrets::remove_secret);
}

/// 对手的奥秘触发（`opponentSecretTriggered`，Player.swift:1233；随后移除，Game.swift:4286）。
pub(crate) fn triggered(st: &mut GameState, id: u32) {
    st.rules.secrets.secret_triggered(id);
    remove(st, id);
}

// ---- 打牌 ----

/// 我方打出一张牌，或从手里挂上奥秘 / 任务（Game.swift:3381、:3420）。
pub(crate) fn card_played(st: &mut GameState, id: u32) {
    let parent = st.parser.blocks.current().and_then(|b| b.card.known());
    with_entity(st, id, |s, ctx, e| s.card_played(ctx, e, parent));
}

/// 我方打出随从（Game.swift:4390）；磁力附到机械上的不算（TagChangeActions.swift:1345-1357）。
pub(crate) fn minion_played(st: &mut GameState, id: u32) {
    let Some(e) = st.entities.get(id).filter(|e| e.is_minion()) else {
        return;
    };
    let magnetic = e.has(GameTag::Modular) && is_player_turn(st) && {
        let next = e.tag(GameTag::ZonePosition) + 1;
        st.side_in_zone(Side::Player, Zone::Play)
            .find(|x| x.tag(GameTag::ZonePosition) == next)
            .and_then(|x| x.card.card())
            .is_some_and(|c| c.race() == Race::Mechanical)
    };
    if !magnetic {
        with_entity(st, id, Secrets::minion_played);
    }
}

/// 我方抽牌（Game.swift:3930）。
pub(crate) fn card_drawn(st: &mut GameState) {
    with(st, Secrets::card_drawn);
}

/// 我方用英雄技能（Game.swift:4040）。
pub(crate) fn hero_power(st: &mut GameState) {
    with(st, Secrets::hero_power);
}

/// 我方 `RESOURCES_USED` 变了（`onResourcesUsedChange`，TagChangeActions.swift:227）。
pub(crate) fn resources_used(st: &mut GameState, id: u32, value: i64) {
    let Some(p) = st.player_entity().filter(|p| p.id == id) else {
        return;
    };
    let mana = (available_mana(p) - value).max(0);
    with(st, |s, ctx| s.player_mana_remaining(ctx, mana));
}

fn available_mana(player: &Entity) -> i64 {
    player.tag(GameTag::Resources) + player.tag(GameTag::TempResources)
}

// ---- 战斗、死亡、伤害 ----

/// `DEFENDING` / `ATTACKING` 变了（`defending(entity:)` / `attacking(entity:)`，Game.swift:4355-4374）。
/// 攻击者与防御者先后到齐时推一次。
pub(crate) fn combat_tag(st: &mut GameState, id: u32, value: i64, attacking: bool) {
    let Some(e) = st.entities.get(id) else {
        return;
    };
    let owner = if attacking {
        Side::Player
    } else {
        Side::Opponent
    };
    let ours = st.is_controlled_by_side(e, owner);
    let set = (value == 1).then_some(id);
    if attacking {
        st.hooks.attacker = set;
    } else {
        st.hooks.defender = set;
    }
    if set.is_none() || !ours {
        return;
    }
    if let (Some(a), Some(d)) = (st.hooks.attacker, st.hooks.defender) {
        with(st, |s, ctx| {
            if let (Some(a), Some(d)) = (ctx.entities.get(a), ctx.entities.get(d)) {
                s.attack(ctx, a, d);
            }
        });
    }
}

/// 场上的牌进坟场（`playerPlayToGraveyard`，Game.swift:3967；`opponentPlayToGraveyard`，:4204-4236）。
pub(crate) fn died(st: &mut GameState, side: Side, id: u32) {
    let player_turn = is_player_turn(st);
    let Some(e) = st.entities.get(id) else {
        return;
    };
    let (minion, transformed) = (e.is_minion(), !e.info.original_card.is_none());
    match side {
        Side::Player => {
            if player_turn && minion {
                with_entity(st, id, Secrets::player_minion_death);
            }
        }
        Side::Opponent if player_turn => {
            if minion {
                let check = with(st, |s, ctx| {
                    s.opponent_minion_death(ctx, ctx.entities.get(id)?)
                });
                defer(st, check);
            }
        }
        Side::Opponent => {
            if transformed {
                defer(st, Some(SecretCheck::RemoveTransformed(id)));
            }
        }
    }
}

/// `DAMAGE` 变了（`damageChange`，TagChangeActions.swift:917；`entityDamage`，Game.swift:4408）。
pub(crate) fn damage_change(st: &mut GameState, id: u32, value: i64, prev: i64) {
    if value <= 0 || !is_player_turn(st) {
        return;
    }
    let check = with(st, |s, ctx| {
        let target = ctx.entities.get(id)?;
        let dealer = ctx.entities.get_i64(target.tag(GameTag::LastAffectedBy))?;
        s.damaged(ctx, dealer, target, value - prev)
    });
    defer(st, check);
}

/// `ARMOR` 变了（`armorChange`，TagChangeActions.swift:645；`handleEntityLostArmor`，Game.swift:3282）。
pub(crate) fn armor_change(st: &mut GameState, id: u32, value: i64, prev: i64) {
    if value > 0 && is_player_turn(st) {
        with_entity(st, id, |s, ctx, e| s.lost_armor(ctx, e, prev - value));
    }
}

// ---- 回合 ----

/// 非英雄的 `NUM_TURNS_IN_PLAY` 变了（`turnsInPlayChange`，Game.swift:2941）。
pub(crate) fn turns_in_play_change(st: &mut GameState, id: u32) {
    with_entity(st, id, Secrets::turns_in_play_change);
}

/// 新回合开始（`handleTurnStart`，Game.swift:2996、:3000）。在对方的 `onTurnEnd()` **之后**调，
/// 所以对手回合开始时我方「本回合打过的牌」已经清空（照抄，抄袭因此从不被排除）。
pub(crate) fn turn_start(st: &mut GameState, is_player: bool) {
    if is_player {
        st.rules.secrets.player_turn_start();
    } else {
        let played = st.player.cards_played_this_turn.len();
        with(st, |s, ctx| s.opponent_turn_start(ctx, played));
    }
}

/// 我方回合收尾（`stepChange` 到 `main_cleanup`，TagChangeActions.swift:582）。
pub(crate) fn main_cleanup(st: &mut GameState) {
    let Some(p) = st.player_entity().filter(|p| p.has(GameTag::CurrentPlayer)) else {
        return;
    };
    let mana = available_mana(p) - p.tag(GameTag::ResourcesUsed);
    with(st, |s, ctx| s.player_turn_ended(ctx, mana));
}

/// 实体被揭示为随从（`minionRevealed`，TagChangeActions.swift:1583）。
pub(crate) fn revealed_as_minion(st: &mut GameState, id: u32) {
    with_entity(st, id, Secrets::revealed_as_minion);
}
