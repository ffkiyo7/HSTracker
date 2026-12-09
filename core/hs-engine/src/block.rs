//! 区块栈（`Block` / `PowerGameStateParser.currentBlock`，`PowerGameStateParser.swift:73-92`）。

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
    pub card_id: Option<Box<str>>,
    /// `Target=` 方括号实体的 `cardId=`（非空才有）。
    pub target: Option<Box<str>>,
    /// 旧版 `triggerKeyword`：正则分组错位，实际存的是 `EffectCardId=`（照抄）。
    pub trigger_keyword: Option<Box<str>>,
    /// `sourceEntityId`（TRIGGER / POWER 块才赋值，默认 0）。
    pub source_entity_id: u32,
    /// `hideShowEntities`（`OVERRIDE_HISTORY`）。
    pub hide_show_entities: bool,
    /// `hasFullEntityHeroPackets`。
    pub has_full_entity_hero_packets: bool,
}

impl Block {
    /// `type == t`。
    pub fn is_type(&self, t: &str) -> bool {
        self.block_type.as_deref() == Some(t)
    }

    /// `cardId == id`。
    pub fn card_id_is(&self, id: &str) -> bool {
        self.card_id.as_deref() == Some(id)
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
                .map(|b| s(&b.block_type) + s(&b.card_id) + s(&b.target) + s(&b.trigger_keyword))
                .sum::<usize>()
    }
}
