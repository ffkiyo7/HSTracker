//! `proto/schema.def` 词法 / 语法解析与 AST 校验（手写递归下降，零外部依赖）。

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

/// 字段类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ty {
    Bool,
    U8,
    U16,
    U32,
    U64,
    I32,
    I64,
    F32,
    String,
    Bytes,
    Option(Box<Ty>),
    Vec(Box<Ty>),
    Named(String),
}

impl Ty {
    /// 规范写法（哈希与报错用）。
    pub(crate) fn canonical(&self) -> String {
        match self {
            Ty::Bool => "bool".into(),
            Ty::U8 => "u8".into(),
            Ty::U16 => "u16".into(),
            Ty::U32 => "u32".into(),
            Ty::U64 => "u64".into(),
            Ty::I32 => "i32".into(),
            Ty::I64 => "i64".into(),
            Ty::F32 => "f32".into(),
            Ty::String => "string".into(),
            Ty::Bytes => "bytes".into(),
            Ty::Option(t) => format!("Option<{}>", t.canonical()),
            Ty::Vec(t) => format!("Vec<{}>", t.canonical()),
            Ty::Named(n) => n.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) ty: Ty,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StructDef {
    pub(crate) name: String,
    pub(crate) fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Variant {
    pub(crate) name: String,
    pub(crate) tag: u8,
    pub(crate) fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnumDef {
    pub(crate) name: String,
    pub(crate) variants: Vec<Variant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    Struct(StructDef),
    Enum(EnumDef),
}

impl Item {
    pub(crate) fn name(&self) -> &str {
        match self {
            Item::Struct(s) => &s.name,
            Item::Enum(e) => &e.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Panel {
    pub(crate) name: String,
    pub(crate) id: u16,
    pub(crate) ty: String,
}

/// 整份 schema（声明顺序保留，生成物与哈希都按声明顺序）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Schema {
    pub(crate) items: Vec<Item>,
    pub(crate) panels: Vec<Panel>,
}

impl Schema {
    pub(crate) fn item(&self, name: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.name() == name)
    }

    /// 编码后的最少字节数。
    pub(crate) fn min_size(&self, ty: &Ty) -> usize {
        match ty {
            Ty::Bool | Ty::U8 => 1,
            Ty::U16 => 2,
            Ty::U32 | Ty::I32 | Ty::F32 => 4,
            Ty::U64 | Ty::I64 => 8,
            Ty::String | Ty::Bytes | Ty::Vec(_) => 4,
            Ty::Option(_) => 1,
            Ty::Named(n) => self.item_min_size(n),
        }
    }

    pub(crate) fn item_min_size(&self, name: &str) -> usize {
        match self.item(name).expect("已校验") {
            Item::Struct(s) => s.fields.iter().map(|f| self.min_size(&f.ty)).sum(),
            Item::Enum(e) => {
                1 + e
                    .variants
                    .iter()
                    .map(|v| v.fields.iter().map(|f| self.min_size(&f.ty)).sum::<usize>())
                    .min()
                    .unwrap_or(0)
            }
        }
    }

    /// 是否（传递地）含 `f32`（Rust 侧不能派生 `Eq`）。
    pub(crate) fn has_float(&self, ty: &Ty) -> bool {
        match ty {
            Ty::F32 => true,
            Ty::Option(t) | Ty::Vec(t) => self.has_float(t),
            Ty::Named(n) => self.item_has_float(n),
            _ => false,
        }
    }

    pub(crate) fn item_has_float(&self, name: &str) -> bool {
        match self.item(name).expect("已校验") {
            Item::Struct(s) => s.fields.iter().any(|f| self.has_float(&f.ty)),
            Item::Enum(e) => e
                .variants
                .iter()
                .any(|v| v.fields.iter().any(|f| self.has_float(&f.ty))),
        }
    }

    /// Rust 侧能否派生 `Default`（枚举要求 tag 最小的变体无数据）。
    pub(crate) fn has_default(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Named(n) => self.item_has_default(n),
            _ => true,
        }
    }

    pub(crate) fn item_has_default(&self, name: &str) -> bool {
        match self.item(name).expect("已校验") {
            Item::Struct(s) => s.fields.iter().all(|f| self.has_default(&f.ty)),
            Item::Enum(e) => default_variant(e).is_some(),
        }
    }
}

/// tag 最小的变体若无数据，就是默认值。
pub(crate) fn default_variant(e: &EnumDef) -> Option<&Variant> {
    e.variants
        .iter()
        .min_by_key(|v| v.tag)
        .filter(|v| v.fields.is_empty())
}

/// 解析错误（带行号）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParseError {
    pub(crate) line: usize,
    pub(crate) msg: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line == 0 {
            write!(f, "schema.def：{}", self.msg)
        } else {
            write!(f, "schema.def 第 {} 行：{}", self.line, self.msg)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    Num(u64),
    Punct(char),
}

fn lex(src: &str) -> Result<Vec<(Tok, usize)>, ParseError> {
    let mut out = Vec::new();
    for (i, raw) in src.lines().enumerate() {
        let line = i + 1;
        let text = raw.split('#').next().unwrap_or("");
        let b = text.as_bytes();
        let mut p = 0;
        while p < b.len() {
            let c = b[p];
            if c.is_ascii_whitespace() {
                p += 1;
            } else if c.is_ascii_alphabetic() || c == b'_' {
                let s = p;
                while p < b.len() && (b[p].is_ascii_alphanumeric() || b[p] == b'_') {
                    p += 1;
                }
                out.push((Tok::Ident(text[s..p].to_owned()), line));
            } else if c.is_ascii_digit() {
                let s = p;
                while p < b.len() && b[p].is_ascii_digit() {
                    p += 1;
                }
                let n = text[s..p].parse::<u64>().map_err(|_| ParseError {
                    line,
                    msg: format!("数字过大：{}", &text[s..p]),
                })?;
                out.push((Tok::Num(n), line));
            } else if b"{}()<>,:=".contains(&c) {
                out.push((Tok::Punct(c as char), line));
                p += 1;
            } else {
                return Err(ParseError {
                    line,
                    msg: format!(
                        "无法识别的字符 {:?}",
                        text[p..].chars().next().unwrap_or('?')
                    ),
                });
            }
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    pos: usize,
}

impl Parser {
    fn line(&self) -> usize {
        self.toks
            .get(self.pos)
            .or_else(|| self.toks.last())
            .map_or(0, |t| t.1)
    }

    fn err<T>(&self, msg: impl Into<String>) -> Result<T, ParseError> {
        Err(ParseError {
            line: self.line(),
            msg: msg.into(),
        })
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.0)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).map(|t| t.0.clone());
        self.pos += 1;
        t
    }

    fn punct(&mut self, c: char) -> Result<(), ParseError> {
        match self.peek() {
            Some(Tok::Punct(p)) if *p == c => {
                self.pos += 1;
                Ok(())
            }
            other => self.err(format!("期望 `{c}`，得到 {other:?}")),
        }
    }

    fn eat_punct(&mut self, c: char) -> bool {
        if matches!(self.peek(), Some(Tok::Punct(p)) if *p == c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn ident(&mut self) -> Result<String, ParseError> {
        match self.peek() {
            Some(Tok::Ident(_)) => match self.next() {
                Some(Tok::Ident(s)) => Ok(s),
                _ => unreachable!(),
            },
            other => self.err(format!("期望标识符，得到 {other:?}")),
        }
    }

    fn num(&mut self) -> Result<u64, ParseError> {
        match self.peek() {
            Some(Tok::Num(n)) => {
                let n = *n;
                self.pos += 1;
                Ok(n)
            }
            other => self.err(format!("期望数字，得到 {other:?}")),
        }
    }

    fn ty(&mut self) -> Result<Ty, ParseError> {
        let name = self.ident()?;
        Ok(match name.as_str() {
            "bool" => Ty::Bool,
            "u8" => Ty::U8,
            "u16" => Ty::U16,
            "u32" => Ty::U32,
            "u64" => Ty::U64,
            "i32" => Ty::I32,
            "i64" => Ty::I64,
            "f32" => Ty::F32,
            "string" => Ty::String,
            "bytes" => Ty::Bytes,
            "Option" | "Vec" => {
                self.punct('<')?;
                let inner = Box::new(self.ty()?);
                self.punct('>')?;
                if name == "Option" {
                    Ty::Option(inner)
                } else {
                    Ty::Vec(inner)
                }
            }
            _ => Ty::Named(name),
        })
    }

    /// `name: Type` 列表，直到 `close`（允许末尾逗号）。
    fn fields(&mut self, close: char) -> Result<Vec<Field>, ParseError> {
        let mut fields = Vec::new();
        while !self.eat_punct(close) {
            let name = self.ident()?;
            self.punct(':')?;
            let ty = self.ty()?;
            fields.push(Field { name, ty });
            if !self.eat_punct(',') {
                self.punct(close)?;
                break;
            }
        }
        Ok(fields)
    }

    fn parse(&mut self) -> Result<Schema, ParseError> {
        let mut items = Vec::new();
        let mut panels = None;
        while self.peek().is_some() {
            let kw = self.ident()?;
            match kw.as_str() {
                "struct" => {
                    let name = self.ident()?;
                    self.punct('{')?;
                    let fields = self.fields('}')?;
                    items.push(Item::Struct(StructDef { name, fields }));
                }
                "enum" => {
                    let name = self.ident()?;
                    self.punct('{')?;
                    let mut variants = Vec::new();
                    while !self.eat_punct('}') {
                        let vname = self.ident()?;
                        let fields = if self.eat_punct('(') {
                            self.fields(')')?
                        } else {
                            Vec::new()
                        };
                        self.punct('=')?;
                        let tag = self.num()?;
                        let Ok(tag) = u8::try_from(tag) else {
                            return self.err(format!("{name}::{vname} 的 tag {tag} 超出 u8"));
                        };
                        variants.push(Variant {
                            name: vname,
                            tag,
                            fields,
                        });
                        if !self.eat_punct(',') {
                            self.punct('}')?;
                            break;
                        }
                    }
                    items.push(Item::Enum(EnumDef { name, variants }));
                }
                "panels" => {
                    if panels.is_some() {
                        return self.err("panels 只能声明一次");
                    }
                    self.punct('{')?;
                    let mut list = Vec::new();
                    while !self.eat_punct('}') {
                        let name = self.ident()?;
                        self.punct('=')?;
                        let id = self.num()?;
                        let Ok(id) = u16::try_from(id) else {
                            return self.err(format!("面板 {name} 的 id {id} 超出 u16"));
                        };
                        self.punct(':')?;
                        let ty = self.ident()?;
                        list.push(Panel { name, id, ty });
                        if !self.eat_punct(',') {
                            self.punct('}')?;
                            break;
                        }
                    }
                    panels = Some(list);
                }
                other => return self.err(format!("期望 struct / enum / panels，得到 `{other}`")),
            }
        }
        let Some(panels) = panels else {
            return Err(ParseError {
                line: 0,
                msg: "缺少 panels 声明".into(),
            });
        };
        Ok(Schema { items, panels })
    }
}

/// Rust 与 Swift 的关键字（含 Swift 上下文关键字里会撞车的几个），字段名、变体名都不得使用。
#[rustfmt::skip]
const RESERVED: &[&str] = &[
    // Rust
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while", "abstract", "become", "box", "do", "final", "macro", "override", "priv",
    "typeof", "unsized", "virtual", "yield", "try", "gen",
    // Swift
    "associatedtype", "class", "deinit", "extension", "fileprivate", "func", "import", "init",
    "inout", "internal", "open", "operator", "private", "precedencegroup", "protocol", "public",
    "rethrows", "subscript", "typealias", "var", "case", "default", "defer", "fallthrough", "guard",
    "repeat", "switch", "catch", "throw", "throws", "is", "nil", "super", "Self", "Any", "Type",
    "Protocol", "any", "some",
    // 生成代码自己用的名字
    "encode", "decode", "w", "r",
];

fn is_snake(s: &str) -> bool {
    s.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !s.contains("__")
        && !s.ends_with('_')
}

fn is_pascal(s: &str) -> bool {
    s.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
        && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// 内置类型名，自定义类型不得重名。
#[rustfmt::skip]
const BUILTIN: &[&str] = &[
    "bool", "u8", "u16", "u32", "u64", "i32", "i64", "f32", "string", "bytes", "Option", "Vec",
    // 生成代码与运行时占用的名字
    "PanelId", "SnapshotPanels", "SCHEMA_HASH", "ProtoError", "Reader", "Writer", "String", "Bool",
    "Int32", "Int64", "UInt8", "UInt16", "UInt32", "UInt64", "Float", "Array", "Optional",
];

/// 解析并校验。
pub(crate) fn parse(src: &str) -> Result<Schema, ParseError> {
    let toks = lex(src)?;
    let schema = Parser { toks, pos: 0 }.parse()?;
    validate(&schema)?;
    Ok(schema)
}

fn verr<T>(msg: String) -> Result<T, ParseError> {
    Err(ParseError { line: 0, msg })
}

fn check_fields(owner: &str, fields: &[Field]) -> Result<(), ParseError> {
    let mut seen = HashSet::new();
    for f in fields {
        if !is_snake(&f.name) {
            return verr(format!("{owner}.{} 不是 snake_case", f.name));
        }
        if RESERVED.contains(&f.name.as_str()) || RESERVED.contains(&camel(&f.name).as_str()) {
            return verr(format!("{owner}.{} 是保留字", f.name));
        }
        if !seen.insert(&f.name) {
            return verr(format!("{owner}.{} 重复", f.name));
        }
    }
    Ok(())
}

/// snake_case → lowerCamelCase。
pub(crate) fn camel(s: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in s.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// PascalCase → lowerCamelCase。
pub(crate) fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

fn validate(schema: &Schema) -> Result<(), ParseError> {
    let mut names = HashSet::new();
    for item in &schema.items {
        let name = item.name();
        if !is_pascal(name) {
            return verr(format!("类型名 {name} 不是 PascalCase"));
        }
        if BUILTIN.contains(&name) {
            return verr(format!("类型名 {name} 与内置名字冲突"));
        }
        if !names.insert(name) {
            return verr(format!("类型 {name} 重复定义"));
        }
    }
    let check_ty = |owner: &str, ty: &Ty| -> Result<(), ParseError> {
        let mut t = ty;
        loop {
            match t {
                Ty::Option(i) => t = i,
                Ty::Vec(i) => {
                    if schema_min_size_hint(schema, i) == Some(0) {
                        return verr(format!(
                            "{owner}：Vec 的元素 {} 编码可能为 0 字节，畸形长度前缀会拖住解码器",
                            i.canonical()
                        ));
                    }
                    t = i
                }
                Ty::Named(n) => {
                    if !names.contains(n.as_str()) {
                        return verr(format!("{owner}：未定义的类型 {n}"));
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
    };
    for item in &schema.items {
        match item {
            Item::Struct(s) => {
                check_fields(&s.name, &s.fields)?;
                for f in &s.fields {
                    check_ty(&format!("{}.{}", s.name, f.name), &f.ty)?;
                }
            }
            Item::Enum(e) => {
                if e.variants.is_empty() {
                    return verr(format!("枚举 {} 没有变体", e.name));
                }
                let mut tags = HashSet::new();
                let mut vnames = HashSet::new();
                for v in &e.variants {
                    if !is_pascal(&v.name) {
                        return verr(format!("{}::{} 不是 PascalCase", e.name, v.name));
                    }
                    if RESERVED.contains(&lower_first(&v.name).as_str()) {
                        return verr(format!("{}::{} 是保留字", e.name, v.name));
                    }
                    if !tags.insert(v.tag) {
                        return verr(format!("{} 的 tag {} 重复", e.name, v.tag));
                    }
                    if !vnames.insert(&v.name) {
                        return verr(format!("{}::{} 重复", e.name, v.name));
                    }
                    let owner = format!("{}::{}", e.name, v.name);
                    check_fields(&owner, &v.fields)?;
                    for f in &v.fields {
                        check_ty(&format!("{owner}.{}", f.name), &f.ty)?;
                    }
                }
            }
        }
    }
    check_acyclic(schema)?;
    let mut pids = HashSet::new();
    let mut pnames = HashSet::new();
    if schema.panels.is_empty() {
        return verr("panels 为空".into());
    }
    for p in &schema.panels {
        if !is_snake(&p.name) {
            return verr(format!("面板名 {} 不是 snake_case", p.name));
        }
        if p.id == 0 {
            return verr(format!("面板 {} 的 id 不能为 0", p.name));
        }
        if !pids.insert(p.id) {
            return verr(format!("面板 id {} 重复", p.id));
        }
        if !pnames.insert(&p.name) {
            return verr(format!("面板 {} 重复", p.name));
        }
        match schema.item(&p.ty) {
            Some(Item::Struct(_)) => {}
            Some(Item::Enum(_)) => return verr(format!("面板 {} 的类型必须是 struct", p.name)),
            None => return verr(format!("面板 {}：未定义的类型 {}", p.name, p.ty)),
        }
    }
    Ok(())
}

/// 校验期（类型可能还没确认无环）安全地估最少字节数；遇到环返回 `None`。
fn schema_min_size_hint(schema: &Schema, ty: &Ty) -> Option<usize> {
    fn go(schema: &Schema, ty: &Ty, stack: &mut Vec<String>) -> Option<usize> {
        match ty {
            Ty::Named(n) => {
                if stack.contains(n) {
                    return None;
                }
                stack.push(n.clone());
                let r = match schema.item(n)? {
                    Item::Struct(s) => s
                        .fields
                        .iter()
                        .map(|f| go(schema, &f.ty, stack))
                        .sum::<Option<usize>>(),
                    Item::Enum(e) => e
                        .variants
                        .iter()
                        .map(|v| {
                            v.fields
                                .iter()
                                .map(|f| go(schema, &f.ty, stack))
                                .sum::<Option<usize>>()
                        })
                        .collect::<Option<Vec<_>>>()
                        .map(|v| 1 + v.into_iter().min().unwrap_or(0)),
                };
                stack.pop();
                r
            }
            other => Some(schema.min_size(other)),
        }
    }
    go(schema, ty, &mut Vec::new())
}

/// 类型引用图必须无环（否则畸形输入可以无限嵌套，且 Rust / Swift 值类型无法直接表示）。
fn check_acyclic(schema: &Schema) -> Result<(), ParseError> {
    fn refs(ty: &Ty, out: &mut Vec<String>) {
        match ty {
            Ty::Option(t) | Ty::Vec(t) => refs(t, out),
            Ty::Named(n) => out.push(n.clone()),
            _ => {}
        }
    }
    let mut graph: HashMap<&str, Vec<String>> = HashMap::new();
    for item in &schema.items {
        let mut out = Vec::new();
        match item {
            Item::Struct(s) => s.fields.iter().for_each(|f| refs(&f.ty, &mut out)),
            Item::Enum(e) => e
                .variants
                .iter()
                .flat_map(|v| &v.fields)
                .for_each(|f| refs(&f.ty, &mut out)),
        }
        graph.insert(item.name(), out);
    }
    // 0 未访问，1 在栈上，2 完成
    let mut state: HashMap<&str, u8> = HashMap::new();
    fn dfs<'a>(
        n: &'a str,
        graph: &'a HashMap<&str, Vec<String>>,
        state: &mut HashMap<&'a str, u8>,
        path: &mut Vec<&'a str>,
    ) -> Result<(), String> {
        match state.get(n) {
            Some(2) => return Ok(()),
            Some(1) => {
                let mut s = String::new();
                for p in path.iter() {
                    let _ = write!(s, "{p} → ");
                }
                s.push_str(n);
                return Err(s);
            }
            _ => {}
        }
        state.insert(n, 1);
        path.push(n);
        for r in &graph[n] {
            dfs(r, graph, state, path)?;
        }
        path.pop();
        state.insert(n, 2);
        Ok(())
    }
    for item in &schema.items {
        dfs(item.name(), &graph, &mut state, &mut Vec::new()).map_err(|p| ParseError {
            line: 0,
            msg: format!("类型引用成环：{p}"),
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = "
        # 注释
        struct A { x: u32, y: Option<Vec<string>>, }
        enum E { Unit = 0, Data(a: A, b: i64) = 3 }
        struct Empty {}
        panels { p = 1: A, q = 2: Empty }
    ";

    #[test]
    fn parses_all_constructs() {
        let s = parse(OK).unwrap();
        assert_eq!(s.items.len(), 3);
        assert_eq!(s.panels.len(), 2);
        let Some(Item::Enum(e)) = s.item("E") else {
            panic!()
        };
        assert_eq!(e.variants[1].tag, 3);
        assert_eq!(e.variants[1].fields[0].ty, Ty::Named("A".into()));
        assert_eq!(s.item_min_size("A"), 5);
        assert_eq!(s.item_min_size("E"), 1);
        assert_eq!(s.item_min_size("Empty"), 0);
    }

    fn err(src: &str) -> String {
        parse(src).unwrap_err().to_string()
    }

    #[test]
    fn rejects_bad_schemas() {
        let p = "panels { p = 1: A }";
        assert!(err(&format!("enum A {{ X = 0, Y = 0 }} {p}")).contains("重复"));
        assert!(err(&format!("struct A {{ x: Nope }} {p}")).contains("未定义"));
        assert!(err(&format!("struct A {{ x: A }} {p}")).contains("成环"));
        assert!(
            err(&format!(
                "struct A {{ x: Option<B> }} struct B {{ a: Vec<A> }} {p}"
            ))
            .contains("成环")
        );
        assert!(err(&format!("struct E {{}} struct A {{ x: Vec<E> }} {p}")).contains("0 字节"));
        assert!(err(&format!("struct A {{ type: u8 }} {p}")).contains("保留字"));
        assert!(err(&format!("struct A {{ x: u8, x: u8 }} {p}")).contains("重复"));
        assert!(err(&format!("struct A {{ X: u8 }} {p}")).contains("snake_case"));
        assert!(err(&format!("enum A {{ X = 256 }} {p}")).contains("超出 u8"));
        assert!(err("struct A {}").contains("缺少 panels"));
        assert!(err("struct A {} panels { p = 0: A }").contains("不能为 0"));
        assert!(err("struct A {} panels { p = 1: A, q = 1: A }").contains("重复"));
        assert!(err("enum A { X = 0 } panels { p = 1: A }").contains("必须是 struct"));
        assert!(err("struct A { x: u8 $ } panels { p = 1: A }").contains("第 1 行"));
    }

    #[test]
    fn camel_case() {
        assert_eq!(camel("deck_list_index"), "deckListIndex");
        assert_eq!(camel("x"), "x");
        assert_eq!(lower_first("DrawnByEntity"), "drawnByEntity");
    }
}
