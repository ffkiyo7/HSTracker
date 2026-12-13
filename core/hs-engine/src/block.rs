//! 区块栈（`Block` / `PowerGameStateParser.currentBlock`，`PowerGameStateParser.swift:73-92`）。

use hs_carddb::CardIdx;
use hs_model::EntityCardRef;

/// 一个 `BLOCK_START … BLOCK_END` 区块。
///
/// 字段照抄旧版 `BlockStartRegex` 的取值：正则只在 `Entity=` 是方括号实体时匹配，匹配失败时
/// `block_type` / `card_id` 等全为 `None`（例如 `Entity=GameEntity` 的块）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Block {
    /// 区块 id（`maxBlockId` 自增）。
    pub id: u32,
    /// `BlockType=`（正则匹配时才有）。
    pub block_type: Option<Box<str>>,
    /// 方括号实体的 `cardId=`。
    pub card: EntityCardRef,
    /// `Target=` 方括号实体的 `cardId=`。
    pub target: EntityCardRef,
    /// `TriggerKeyword=`。旧版正则漏了捕获组，实际存的是 `EffectCardId=`，12-12 拍板修正。
    pub trigger_keyword: Option<Box<str>>,
    /// `sourceEntityId`（TRIGGER / POWER 块才赋值，默认 0）。
    pub source_entity_id: u32,
    /// `hideShowEntities`（`OVERRIDE_HISTORY`）。
    pub hide_show_entities: bool,
    /// `hasFullEntityHeroPackets`。
    pub has_full_entity_hero_packets: bool,
    /// 本块已经处理的探底牌数（`dredgeCounter`）。
    pub dredge_counter: i64,
    /// 对手在本块里做了交易（`isTradeableAction`）。
    pub is_tradeable_action: bool,
}

impl Block {
    /// `type == t`。
    pub fn is_type(&self, t: &str) -> bool {
        self.block_type.as_deref() == Some(t)
    }

    /// `cardId == card`。
    pub fn card_is(&self, card: CardIdx) -> bool {
        self.card.is(card)
    }
}

/// 区块栈：栈顶即 `currentBlock`。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockStack {
    stack: Vec<Block>,
}

impl BlockStack {
    /// `currentBlock`。
    pub fn current(&self) -> Option<&Block> {
        self.stack.last()
    }

    /// 可变 `currentBlock`。
    pub fn current_mut(&mut self) -> Option<&mut Block> {
        self.stack.last_mut()
    }

    /// `currentBlock?.parent`。
    pub fn parent(&self) -> Option<&Block> {
        self.stack.len().checked_sub(2).map(|i| &self.stack[i])
    }

    /// `blockStart`：压入子块。
    pub fn push(&mut self, block: Block) {
        self.stack.push(block);
    }

    /// `blockEnd`：`currentBlock = currentBlock?.parent`。
    pub fn pop(&mut self) -> Option<Block> {
        self.stack.pop()
    }

    /// 清空（PowerTaskList `CREATE_GAME`）。
    pub fn clear(&mut self) {
        self.stack.clear();
    }

    /// 是否为空（块外）。
    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    /// 深度。
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    /// 估算堆内存（字节）。
    pub fn heap_bytes(&self) -> usize {
        let s = |b: &Option<Box<str>>| b.as_ref().map_or(0, |s| s.len());
        self.stack.capacity() * size_of::<Block>()
            + self
                .stack
                .iter()
                .map(|b| {
                    s(&b.block_type)
                        + b.card.heap_bytes()
                        + b.target.heap_bytes()
                        + s(&b.trigger_keyword)
                })
                .sum::<usize>()
    }
}
