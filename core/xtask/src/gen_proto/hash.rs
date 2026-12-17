//! 规范化 AST → `SCHEMA_HASH: u64`（FNV-1a 64，T2-08 §3.1）。
//!
//! 规范文本只含类型名、字段名 / 顺序 / 类型、枚举 tag 与面板 id，不含注释与空白：
//! `struct A{x:u32,y:Option<string>};enum E{X=0,Y=1(a:A)};panels{p=1:A}`。

use super::parser::{Field, Item, Schema};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64。
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h = FNV_OFFSET;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

fn fields(fs: &[Field]) -> String {
    fs.iter()
        .map(|f| format!("{}:{}", f.name, f.ty.canonical()))
        .collect::<Vec<_>>()
        .join(",")
}

/// 规范文本。
pub(crate) fn canonical(schema: &Schema) -> String {
    let mut parts = Vec::new();
    for item in &schema.items {
        parts.push(match item {
            Item::Struct(s) => format!("struct {}{{{}}}", s.name, fields(&s.fields)),
            Item::Enum(e) => {
                let vs: Vec<_> = e
                    .variants
                    .iter()
                    .map(|v| {
                        if v.fields.is_empty() {
                            format!("{}={}", v.name, v.tag)
                        } else {
                            format!("{}={}({})", v.name, v.tag, fields(&v.fields))
                        }
                    })
                    .collect();
                format!("enum {}{{{}}}", e.name, vs.join(","))
            }
        });
    }
    let ps: Vec<_> = schema
        .panels
        .iter()
        .map(|p| format!("{}={}:{}", p.name, p.id, p.ty))
        .collect();
    parts.push(format!("panels{{{}}}", ps.join(",")));
    parts.join(";")
}

/// `SCHEMA_HASH`。
pub(crate) fn schema_hash(schema: &Schema) -> u64 {
    fnv1a64(canonical(schema).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::super::parser::parse;
    use super::*;

    #[test]
    fn fnv_known_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn comments_and_whitespace_do_not_matter_but_everything_else_does() {
        let base = "struct A { x: u32 } enum E { X = 0, Y(a: A) = 1 } panels { p = 1: A }";
        let h = schema_hash(&parse(base).unwrap());
        let spaced = "# c\nstruct A {\n  x: u32, # c\n}\nenum E { X = 0, Y(a: A) = 1, }\npanels { p = 1: A, }";
        assert_eq!(schema_hash(&parse(spaced).unwrap()), h);
        assert_eq!(
            canonical(&parse(base).unwrap()),
            "struct A{x:u32};enum E{X=0,Y=1(a:A)};panels{p=1:A}"
        );
        for changed in [
            "struct A { y: u32 } enum E { X = 0, Y(a: A) = 1 } panels { p = 1: A }",
            "struct A { x: u64 } enum E { X = 0, Y(a: A) = 1 } panels { p = 1: A }",
            "struct A { x: u32 } enum E { X = 0, Y(a: A) = 2 } panels { p = 1: A }",
            "struct A { x: u32 } enum E { X = 0, Y(a: A) = 1 } panels { p = 2: A }",
            "struct A { x: u32 } enum E { X = 0, Z(a: A) = 1 } panels { p = 1: A }",
        ] {
            assert_ne!(schema_hash(&parse(changed).unwrap()), h, "{changed}");
        }
    }
}
