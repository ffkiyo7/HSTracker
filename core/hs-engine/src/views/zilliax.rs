//! 奇利亚斯豪华版 3000 型（`Helper.resolveZilliax3000`）。
//!
//! 套牌里写的是本体，抽出来的实体却带外观模块的卡 id。列表一律按本体记账，最后才换上外观与各模块之和。

use hs_carddb::{CardIdx, db};
use hs_model::CardRow;

use super::rows::listable;
use crate::cards::ZILLIAX_DELUXE_3000;
use crate::state::DeckSideboard;

/// 外观模块换算成本体，其余原样。
pub(super) fn base_card(card: CardIdx) -> CardIdx {
    if db().card(card).zilliax_cosmetic_module() {
        ZILLIAX_DELUXE_3000
    } else {
        card
    }
}

/// 把本体那几行换成拼好的样子：外观、费用、攻击力、生命值。
///
/// 旧版是拿外观模块的卡顶替整行，连张数与状态也一起丢了；这里保留行自己的状态（12-13 用户拍板）。
pub(super) fn assemble(rows: &mut [CardRow], sideboards: &[DeckSideboard]) {
    let Some(sideboard) = sideboards.iter().find(|s| s.owner.is(ZILLIAX_DELUXE_3000)) else {
        return;
    };
    let modules: Vec<_> = sideboard
        .cards
        .iter()
        .filter(|c| c.count > 0)
        .filter_map(|c| Some(db().card(listable(&c.card)?)))
        .collect();
    if modules.is_empty() {
        return;
    }
    let cosmetic = modules.iter().find(|m| !m.zilliax_functional_module());
    let functional = || modules.iter().filter(|m| m.zilliax_functional_module());
    for row in rows.iter_mut().filter(|r| r.card.is(ZILLIAX_DELUXE_3000)) {
        if let Some(c) = cosmetic {
            row.card = c.idx().into();
        }
        row.cost = functional().map(|m| m.cost()).sum();
        row.attack = functional().map(|m| m.attack()).sum();
        row.health = functional().map(|m| m.health()).sum();
    }
}
