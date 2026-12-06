//! `CardDefs.xml` 流式解析（quick-xml），逐事件照抄旧版 `Tools/CardDefsCompiler/main.swift` 的 `Transcoder`：
//!
//! - `<Entity CardID ID>` 开一张卡；`CardID` 缺省 `""`，`ID` 按 `Int32(...) ?? 0`；
//! - `<Tag enumID>`：`enumID` 不是合法 `Int32` 的整条忽略；`type="LocString"` 开一个本地化槽，
//!   否则记 `(id, Int32(value) ?? 0)`；
//! - `<ReferencedTag enumID>` 记成引用标签（旧版用负 id 区分，这里用枚举区分）；
//! - 本地化槽内的任何子元素都当语言元素；同一槽里同一语言只认第一次出现（`slotFilled`）；
//! - 文本按 XML 1.0 规范化换行并解开实体；CDATA 旧版没实现 `foundCDATA`，这里同样丢弃。
//!
//! 只保留 zhCN / enUS 两种语言，其余语言旧版也只在显示语言不是它们时才用得上。

use quick_xml::Reader;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};

/// 文档顺序的一个普通标签或引用标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RawTag {
    Tag { id: i32, value: i32 },
    Referenced { id: i32 },
}

/// 一个 `LocString` 槽：标签号与 zhCN / enUS 文本（`None` = XML 里没有这个语言元素）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LocSlot {
    pub(crate) tag_id: i32,
    pub(crate) zh: Option<String>,
    pub(crate) en: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RawEntity {
    pub(crate) card_id: String,
    pub(crate) dbf_id: i32,
    pub(crate) tags: Vec<RawTag>,
    pub(crate) locs: Vec<LocSlot>,
}

#[derive(Debug, Default)]
struct State {
    entities: Vec<RawEntity>,
    current: RawEntity,
    /// 本地化槽是否打开（旧版 `localizedTagOpen`）
    loc_open: bool,
    /// 正在收集文本的语言元素名（旧版 `language`）
    language: Option<String>,
    text: String,
}

fn attr(e: &BytesStart<'_>, key: &str) -> Result<Option<String>, String> {
    for a in e.attributes() {
        let a = a.map_err(|err| format!("XML 属性解析失败：{err}"))?;
        if a.key.as_ref() == key {
            let v = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|err| format!("XML 属性值解析失败：{err}"))?;
            return Ok(Some(v.into_owned()));
        }
    }
    Ok(None)
}

fn parse_i32(s: Option<&str>) -> Option<i32> {
    s.and_then(|s| s.parse::<i32>().ok())
}

impl State {
    fn start(&mut self, e: &BytesStart<'_>) -> Result<(), String> {
        let name = e.name();
        match name.as_ref() {
            "Entity" => {
                self.current = RawEntity {
                    card_id: attr(e, "CardID")?.unwrap_or_default(),
                    dbf_id: parse_i32(attr(e, "ID")?.as_deref()).unwrap_or(0),
                    tags: Vec::new(),
                    locs: Vec::new(),
                };
            }
            "Tag" => {
                let Some(id) = parse_i32(attr(e, "enumID")?.as_deref()) else {
                    return Ok(());
                };
                if attr(e, "type")?.as_deref() == Some("LocString") {
                    self.current.locs.push(LocSlot {
                        tag_id: id,
                        zh: None,
                        en: None,
                    });
                    self.loc_open = true;
                } else {
                    let value = parse_i32(attr(e, "value")?.as_deref()).unwrap_or(0);
                    self.current.tags.push(RawTag::Tag { id, value });
                }
            }
            "ReferencedTag" => {
                if let Some(id) = parse_i32(attr(e, "enumID")?.as_deref()) {
                    self.current.tags.push(RawTag::Referenced { id });
                }
            }
            other => {
                if self.loc_open {
                    self.language = Some(other.to_owned());
                    self.text.clear();
                }
            }
        }
        Ok(())
    }

    fn end(&mut self, name: &str) {
        match name {
            "Entity" => self.entities.push(std::mem::take(&mut self.current)),
            "Tag" => self.loc_open = false,
            other => {
                if self.language.as_deref() == Some(other) {
                    let value = std::mem::take(&mut self.text);
                    if let Some(slot) = self.current.locs.last_mut() {
                        let target = match other {
                            "zhCN" => Some(&mut slot.zh),
                            "enUS" => Some(&mut slot.en),
                            _ => None,
                        };
                        if let Some(target) = target
                            && target.is_none()
                        {
                            *target = Some(value);
                        }
                    }
                    self.language = None;
                }
            }
        }
    }
}

/// 解析整份 XML，返回文档顺序的全部 `<Entity>`。
pub(crate) fn parse(xml: &str) -> Result<Vec<RawEntity>, String> {
    let mut reader = Reader::from_str(xml);
    let mut st = State::default();
    loop {
        let pos = reader.buffer_position();
        let ev = reader
            .read_event()
            .map_err(|err| format!("XML 解析失败（字节偏移 {pos}）：{err}"))?;
        match ev {
            Event::Start(e) => st.start(&e)?,
            Event::Empty(e) => {
                st.start(&e)?;
                let name = e.name();
                st.end(name.as_ref());
            }
            Event::End(e) => {
                let name = e.name();
                st.end(name.as_ref());
            }
            Event::Text(t) => {
                if st.language.is_some() {
                    st.text.push_str(&t.xml10_content());
                }
            }
            Event::GeneralRef(r) => {
                if st.language.is_some() {
                    if let Some(ch) = r
                        .resolve_char_ref()
                        .map_err(|err| format!("XML 字符引用非法（字节偏移 {pos}）：{err}"))?
                    {
                        st.text.push(ch);
                    } else if let Some(s) = quick_xml::escape::resolve_predefined_entity(&r) {
                        st.text.push_str(s);
                    } else {
                        return Err(format!("XML 出现未定义实体 `&{};`（字节偏移 {pos}）", &*r));
                    }
                }
            }
            Event::Eof => break,
            // CDATA（旧版不处理 foundCDATA）、注释、声明、PI、DOCTYPE 一律忽略
            _ => {}
        }
    }
    Ok(st.entities)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_swift_transcoder() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<CardDefs build="1">
<Entity CardID="A_1" ID="7" version="2">
	<Tag enumID="185" name="CARDNAME" type="LocString">
		<deDE>x</deDE>
		<enUS>Fish &amp; &lt;Chips&gt; &#x41;</enUS>
		<zhCN>鱼</zhCN>
		<zhCN>第二次出现不算</zhCN>
	</Tag>
	<Tag enumID="184" name="CARDTEXT" type="LocString">
		<zhCN/>
	</Tag>
	<Tag enumID="45" name="HEALTH" type="Int" value="30"/>
	<Tag enumID="bad" name="X" type="Int" value="1"/>
	<Tag enumID="48" name="COST" type="Int" value="99999999999"/>
	<Tag enumID="380" name="HERO_POWER" type="Card" value="60224" cardID="HERO_10bp"/>
	<Tag enumID="9999" type="String">ignored text</Tag>
	<ReferencedTag enumID="190" name="TAUNT" type="Int" value="1"/>
	<Power definition="x"><PlayRequirement/></Power>
</Entity>
<Entity ID="oops"/>
</CardDefs>"#;
        let es = parse(xml).unwrap();
        assert_eq!(es.len(), 2);
        let e = &es[0];
        assert_eq!(e.card_id, "A_1");
        assert_eq!(e.dbf_id, 7);
        assert_eq!(
            e.tags,
            vec![
                RawTag::Tag { id: 45, value: 30 },
                RawTag::Tag { id: 48, value: 0 },
                RawTag::Tag {
                    id: 380,
                    value: 60224
                },
                RawTag::Tag { id: 9999, value: 0 },
                RawTag::Referenced { id: 190 },
            ]
        );
        assert_eq!(e.locs.len(), 2);
        assert_eq!(e.locs[0].zh.as_deref(), Some("鱼"));
        assert_eq!(e.locs[0].en.as_deref(), Some("Fish & <Chips> A"));
        assert_eq!(e.locs[1].tag_id, 184);
        assert_eq!(e.locs[1].zh.as_deref(), Some(""));
        assert_eq!(e.locs[1].en, None);
        assert_eq!(es[1].card_id, "");
        assert_eq!(es[1].dbf_id, 0);
    }
}
