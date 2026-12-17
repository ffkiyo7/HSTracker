//! 生成 `app/Sources/Generated/Proto.swift`：运行时 + 类型 + 编解码 + 快照帧。
//!
//! 只用 Swift 标准库（不 import Foundation），全部类型 `Sendable, Equatable`，
//! 要求 `swiftc -swift-version 6 -warnings-as-errors` 零警告。

use std::fmt::Write as _;

use super::parser::{Field, Item, Schema, Ty, camel, lower_first};
use super::rust_gen::HEADER;

fn swift_ty(ty: &Ty) -> String {
    match ty {
        Ty::Bool => "Bool".into(),
        Ty::U8 => "UInt8".into(),
        Ty::U16 => "UInt16".into(),
        Ty::U32 => "UInt32".into(),
        Ty::U64 => "UInt64".into(),
        Ty::I32 => "Int32".into(),
        Ty::I64 => "Int64".into(),
        Ty::F32 => "Float".into(),
        Ty::String => "String".into(),
        Ty::Bytes => "[UInt8]".into(),
        Ty::Option(t) => format!("{}?", swift_ty(t)),
        Ty::Vec(t) => format!("[{}]", swift_ty(t)),
        Ty::Named(n) => n.clone(),
    }
}

/// 运行时：错误、读写器、基础类型编解码。与 schema 无关，原样写入。
const RUNTIME: &str = r#"
/// 协议编解码错误。任何畸形或截断输入都只会抛出它，不会崩溃。
public enum ProtoError: Error, Sendable, Equatable {
    case truncated
    case invalidBool(UInt8)
    case invalidOption(UInt8)
    case invalidTag(type: String, tag: UInt8)
    case invalidUtf8
    case lengthTooLarge
    case trailingBytes
    case badMagic
    case schemaMismatch(expected: UInt64, found: UInt64)
    case panelOutOfBounds
    case duplicatePanel(UInt16)
    case unknownPanel(UInt16)
    case missingPanel(UInt16)
}

/// 小端写入器。
public struct ProtoWriter: Sendable {
    public private(set) var bytes: [UInt8] = []

    public init() {}

    public mutating func putU8(_ v: UInt8) {
        bytes.append(v)
    }

    public mutating func putLE<T: FixedWidthInteger & UnsignedInteger>(_ v: T) {
        for i in 0..<(T.bitWidth / 8) {
            bytes.append(UInt8(truncatingIfNeeded: v >> (i * 8)))
        }
    }

    public mutating func putRaw(_ b: some Sequence<UInt8>) {
        bytes.append(contentsOf: b)
    }

    /// 回填已写入位置的小端整数（帧头目录用）。
    mutating func patchLE<T: FixedWidthInteger & UnsignedInteger>(_ v: T, at pos: Int) {
        for i in 0..<(T.bitWidth / 8) {
            bytes[pos + i] = UInt8(truncatingIfNeeded: v >> (i * 8))
        }
    }
}

/// 带边界的小端读取器。
public struct ProtoReader: Sendable {
    let bytes: [UInt8]
    var pos: Int
    let end: Int

    public init(_ bytes: [UInt8]) {
        self.bytes = bytes
        self.pos = 0
        self.end = bytes.count
    }

    init(_ bytes: [UInt8], from start: Int, to end: Int) {
        self.bytes = bytes
        self.pos = start
        self.end = end
    }

    public var remaining: Int { end - pos }

    public mutating func readU8() throws -> UInt8 {
        guard pos < end else { throw ProtoError.truncated }
        let v = bytes[pos]
        pos += 1
        return v
    }

    public mutating func readLE<T: FixedWidthInteger & UnsignedInteger>(_: T.Type) throws -> T {
        let n = T.bitWidth / 8
        guard n <= remaining else { throw ProtoError.truncated }
        var v: T = 0
        for i in 0..<n {
            v |= T(bytes[pos + i]) << (i * 8)
        }
        pos += n
        return v
    }

    public mutating func take(_ n: Int) throws -> ArraySlice<UInt8> {
        guard n >= 0, n <= remaining else { throw ProtoError.truncated }
        let s = bytes[pos..<(pos + n)]
        pos += n
        return s
    }

    /// 元素数前缀：按每个元素至少 `minSize` 字节检查剩余长度，防畸形长度前缀撑爆内存。
    mutating func readCount(minSize: Int) throws -> Int {
        let n = Int(try readLE(UInt32.self))
        guard n <= remaining / max(minSize, 1) else { throw ProtoError.lengthTooLarge }
        return n
    }
}

/// 协议类型的编解码。
public protocol ProtoCodable: Sendable, Equatable {
    /// 编码后的最少字节数。
    static var protoMinSize: Int { get }
    func encode(to w: inout ProtoWriter)
    init(from r: inout ProtoReader) throws
}

extension ProtoCodable {
    /// 编码成独立字节串。
    public func encoded() -> [UInt8] {
        var w = ProtoWriter()
        encode(to: &w)
        return w.bytes
    }

    /// 从独立字节串解码，必须正好用完全部字节。
    public init(decoding bytes: [UInt8]) throws {
        var r = ProtoReader(bytes)
        self = try Self(from: &r)
        guard r.remaining == 0 else { throw ProtoError.trailingBytes }
    }
}

extension Bool: ProtoCodable {
    public static var protoMinSize: Int { 1 }
    public func encode(to w: inout ProtoWriter) { w.putU8(self ? 1 : 0) }
    public init(from r: inout ProtoReader) throws {
        let b = try r.readU8()
        switch b {
        case 0: self = false
        case 1: self = true
        default: throw ProtoError.invalidBool(b)
        }
    }
}

extension UInt8: ProtoCodable {
    public static var protoMinSize: Int { 1 }
    public func encode(to w: inout ProtoWriter) { w.putU8(self) }
    public init(from r: inout ProtoReader) throws { self = try r.readU8() }
}

extension UInt16: ProtoCodable {
    public static var protoMinSize: Int { 2 }
    public func encode(to w: inout ProtoWriter) { w.putLE(self) }
    public init(from r: inout ProtoReader) throws { self = try r.readLE(UInt16.self) }
}

extension UInt32: ProtoCodable {
    public static var protoMinSize: Int { 4 }
    public func encode(to w: inout ProtoWriter) { w.putLE(self) }
    public init(from r: inout ProtoReader) throws { self = try r.readLE(UInt32.self) }
}

extension UInt64: ProtoCodable {
    public static var protoMinSize: Int { 8 }
    public func encode(to w: inout ProtoWriter) { w.putLE(self) }
    public init(from r: inout ProtoReader) throws { self = try r.readLE(UInt64.self) }
}

extension Int32: ProtoCodable {
    public static var protoMinSize: Int { 4 }
    public func encode(to w: inout ProtoWriter) { w.putLE(UInt32(bitPattern: self)) }
    public init(from r: inout ProtoReader) throws { self = Int32(bitPattern: try r.readLE(UInt32.self)) }
}

extension Int64: ProtoCodable {
    public static var protoMinSize: Int { 8 }
    public func encode(to w: inout ProtoWriter) { w.putLE(UInt64(bitPattern: self)) }
    public init(from r: inout ProtoReader) throws { self = Int64(bitPattern: try r.readLE(UInt64.self)) }
}

extension Float: ProtoCodable {
    public static var protoMinSize: Int { 4 }
    public func encode(to w: inout ProtoWriter) { w.putLE(bitPattern) }
    public init(from r: inout ProtoReader) throws { self = Float(bitPattern: try r.readLE(UInt32.self)) }
}

extension String: ProtoCodable {
    public static var protoMinSize: Int { 4 }
    public func encode(to w: inout ProtoWriter) {
        let u = utf8
        w.putLE(UInt32(u.count))
        w.putRaw(u)
    }
    public init(from r: inout ProtoReader) throws {
        let n = try r.readCount(minSize: 1)
        let raw = try r.take(n)
        guard let s = String(validating: raw, as: UTF8.self) else { throw ProtoError.invalidUtf8 }
        self = s
    }
}

extension Array: ProtoCodable where Element: ProtoCodable {
    public static var protoMinSize: Int { 4 }
    public func encode(to w: inout ProtoWriter) {
        w.putLE(UInt32(count))
        for e in self {
            e.encode(to: &w)
        }
    }
    public init(from r: inout ProtoReader) throws {
        let n = try r.readCount(minSize: Element.protoMinSize)
        var out: [Element] = []
        out.reserveCapacity(Swift.min(n, 4096))
        for _ in 0..<n {
            out.append(try Element(from: &r))
        }
        self = out
    }
}

extension Optional: ProtoCodable where Wrapped: ProtoCodable {
    public static var protoMinSize: Int { 1 }
    public func encode(to w: inout ProtoWriter) {
        switch self {
        case .none:
            w.putU8(0)
        case .some(let v):
            w.putU8(1)
            v.encode(to: &w)
        }
    }
    public init(from r: inout ProtoReader) throws {
        let b = try r.readU8()
        switch b {
        case 0: self = .none
        case 1: self = .some(try Wrapped(from: &r))
        default: throw ProtoError.invalidOption(b)
        }
    }
}
"#;

/// 快照帧（与 schema 无关的部分）。
const FRAME: &str = r#"
/// 快照帧魔数（字节 "HSNP"）。
public let SNAPSHOT_MAGIC: UInt32 = 0x504E_5348
/// 帧头定长部分：magic u32 + schema_hash u64 + version u64 + panel_count u16。
public let SNAPSHOT_HEADER_SIZE = 22
/// 目录项：panel_id u16 + generation u64 + offset u32 + len u32。
public let SNAPSHOT_ENTRY_SIZE = 18

/// 帧头目录的一项。
public struct SnapshotEntry: Sendable, Equatable {
    public let panelId: PanelId
    public let generation: UInt64
    public let offset: Int
    public let length: Int
}

/// 已校验的帧头：magic、schema_hash、每个面板切片都在缓冲区内、面板 id 不重复。
public struct SnapshotHeader: Sendable, Equatable {
    public let version: UInt64
    public let entries: [SnapshotEntry]

    public static func parse(_ bytes: [UInt8]) throws -> SnapshotHeader {
        var r = ProtoReader(bytes)
        guard try r.readLE(UInt32.self) == SNAPSHOT_MAGIC else { throw ProtoError.badMagic }
        let hash = try r.readLE(UInt64.self)
        guard hash == SCHEMA_HASH else { throw ProtoError.schemaMismatch(expected: SCHEMA_HASH, found: hash) }
        let version = try r.readLE(UInt64.self)
        let count = Int(try r.readLE(UInt16.self))
        guard count <= r.remaining / SNAPSHOT_ENTRY_SIZE else { throw ProtoError.truncated }
        let payloadStart = SNAPSHOT_HEADER_SIZE + count * SNAPSHOT_ENTRY_SIZE
        var seen = Set<UInt16>()
        var entries: [SnapshotEntry] = []
        entries.reserveCapacity(count)
        for _ in 0..<count {
            let rawId = try r.readLE(UInt16.self)
            let generation = try r.readLE(UInt64.self)
            let offset = Int(try r.readLE(UInt32.self))
            let length = Int(try r.readLE(UInt32.self))
            guard let id = PanelId(rawValue: rawId) else { throw ProtoError.unknownPanel(rawId) }
            guard seen.insert(rawId).inserted else { throw ProtoError.duplicatePanel(rawId) }
            guard offset >= payloadStart, length <= bytes.count, offset <= bytes.count - length else {
                throw ProtoError.panelOutOfBounds
            }
            entries.append(SnapshotEntry(panelId: id, generation: generation, offset: offset, length: length))
        }
        return SnapshotHeader(version: version, entries: entries)
    }
}

/// 前端持有的快照状态：只解码 generation 变了的面板。
public struct SnapshotDecoder: Sendable {
    public private(set) var panels = SnapshotPanels()
    public private(set) var generations: [PanelId: UInt64] = [:]
    public private(set) var version: UInt64 = 0

    public init() {}

    /// 应用一帧，返回本帧实际解码的面板。任何一个面板解码失败则整帧不生效。
    @discardableResult
    public mutating func apply(_ bytes: [UInt8]) throws -> [PanelId] {
        let header = try SnapshotHeader.parse(bytes)
        var next = panels
        var nextGenerations = generations
        var changed: [PanelId] = []
        for e in header.entries where generations[e.panelId] != e.generation {
            var r = ProtoReader(bytes, from: e.offset, to: e.offset + e.length)
            try next.decodePanel(e.panelId, from: &r)
            guard r.remaining == 0 else { throw ProtoError.trailingBytes }
            nextGenerations[e.panelId] = e.generation
            changed.append(e.panelId)
        }
        panels = next
        generations = nextGenerations
        version = header.version
        return changed
    }
}

/// 按规范布局编码一帧（面板按 id 升序、载荷紧接目录依次排列），与 Rust `SnapshotBuilder` 产出逐字节相同。
/// 往返测试用；全部面板都必须有值。
public func encodeSnapshotFrame(version: UInt64, generations: [PanelId: UInt64], panels: SnapshotPanels) throws -> [UInt8] {
    let ids = PanelId.allCases.sorted { $0.rawValue < $1.rawValue }
    var w = ProtoWriter()
    w.putLE(SNAPSHOT_MAGIC)
    w.putLE(SCHEMA_HASH)
    w.putLE(version)
    w.putLE(UInt16(ids.count))
    let dirStart = w.bytes.count
    for _ in ids {
        w.putRaw(repeatElement(UInt8(0), count: SNAPSHOT_ENTRY_SIZE))
    }
    for (i, id) in ids.enumerated() {
        guard let generation = generations[id] else { throw ProtoError.missingPanel(id.rawValue) }
        let start = w.bytes.count
        guard panels.encodePanel(id, to: &w) else { throw ProtoError.missingPanel(id.rawValue) }
        let at = dirStart + i * SNAPSHOT_ENTRY_SIZE
        w.patchLE(id.rawValue, at: at)
        w.patchLE(generation, at: at + 2)
        w.patchLE(UInt32(start), at: at + 10)
        w.patchLE(UInt32(w.bytes.count - start), at: at + 14)
    }
    return w.bytes
}
"#;

fn init_params(fields: &[Field]) -> String {
    fields
        .iter()
        .map(|f| format!("{}: {}", camel(&f.name), swift_ty(&f.ty)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// 生成完整的 `Proto.swift`。
pub(crate) fn generate(schema: &Schema, hash: u64, source_fingerprint: u64) -> String {
    let mut o = String::new();
    o.push_str(HEADER);
    o.push_str("// 源：proto/schema.def。改协议请改 schema.def 再跑 `scripts/build-rust.sh xtask gen-proto`。\n");
    let _ = writeln!(
        o,
        "// schema.def 原文指纹（FNV-1a 64，含注释与空白，供 `gen-proto --check` 发现任何改动）：0x{source_fingerprint:016x}"
    );
    o.push_str("// swiftlint:disable all\n\n");
    let _ = writeln!(
        o,
        "/// 规范化 schema 的 FNV-1a 64，与 Rust 侧 `SCHEMA_HASH` 相同。\npublic let SCHEMA_HASH: UInt64 = 0x{hash:016x}"
    );
    o.push_str(RUNTIME);

    for item in &schema.items {
        o.push('\n');
        match item {
            Item::Struct(s) => {
                let _ = writeln!(o, "public struct {}: ProtoCodable {{", s.name);
                for f in &s.fields {
                    let _ = writeln!(o, "    public var {}: {}", camel(&f.name), swift_ty(&f.ty));
                }
                if !s.fields.is_empty() {
                    o.push('\n');
                }
                let _ = writeln!(o, "    public init({}) {{", init_params(&s.fields));
                for f in &s.fields {
                    let n = camel(&f.name);
                    let _ = writeln!(o, "        self.{n} = {n}");
                }
                o.push_str("    }\n\n");
                let _ = writeln!(
                    o,
                    "    public static var protoMinSize: Int {{ {} }}\n",
                    schema.item_min_size(&s.name)
                );
                if s.fields.is_empty() {
                    o.push_str("    public func encode(to w: inout ProtoWriter) {}\n\n");
                    o.push_str("    public init(from r: inout ProtoReader) throws {}\n");
                } else {
                    o.push_str("    public func encode(to w: inout ProtoWriter) {\n");
                    for f in &s.fields {
                        let _ = writeln!(o, "        {}.encode(to: &w)", camel(&f.name));
                    }
                    o.push_str("    }\n\n    public init(from r: inout ProtoReader) throws {\n");
                    for f in &s.fields {
                        let _ = writeln!(o, "        {} = try .init(from: &r)", camel(&f.name));
                    }
                    o.push_str("    }\n");
                }
                o.push_str("}\n");
            }
            Item::Enum(e) => {
                let _ = writeln!(o, "public enum {}: ProtoCodable {{", e.name);
                for v in &e.variants {
                    if v.fields.is_empty() {
                        let _ = writeln!(o, "    case {}", lower_first(&v.name));
                    } else {
                        let _ = writeln!(
                            o,
                            "    case {}({})",
                            lower_first(&v.name),
                            init_params(&v.fields)
                        );
                    }
                }
                let _ = writeln!(
                    o,
                    "\n    public static var protoMinSize: Int {{ {} }}\n",
                    schema.item_min_size(&e.name)
                );
                o.push_str(
                    "    public func encode(to w: inout ProtoWriter) {\n        switch self {\n",
                );
                for v in &e.variants {
                    let case = lower_first(&v.name);
                    if v.fields.is_empty() {
                        let _ =
                            writeln!(o, "        case .{case}:\n            w.putU8({})", v.tag);
                    } else {
                        let names: Vec<_> = v.fields.iter().map(|f| camel(&f.name)).collect();
                        let binds: Vec<_> = names.iter().map(|n| format!("let {n}")).collect();
                        let _ = writeln!(
                            o,
                            "        case .{case}({}):\n            w.putU8({})",
                            binds.join(", "),
                            v.tag
                        );
                        for n in &names {
                            let _ = writeln!(o, "            {n}.encode(to: &w)");
                        }
                    }
                }
                o.push_str(
                    "        }\n    }\n\n    public init(from r: inout ProtoReader) throws {\n",
                );
                o.push_str("        let tag = try r.readU8()\n        switch tag {\n");
                for v in &e.variants {
                    let case = lower_first(&v.name);
                    let _ = writeln!(o, "        case {}:", v.tag);
                    if v.fields.is_empty() {
                        let _ = writeln!(o, "            self = .{case}");
                    } else {
                        for f in &v.fields {
                            let _ = writeln!(
                                o,
                                "            let {}: {} = try .init(from: &r)",
                                camel(&f.name),
                                swift_ty(&f.ty)
                            );
                        }
                        let args: Vec<_> = v
                            .fields
                            .iter()
                            .map(|f| {
                                let n = camel(&f.name);
                                format!("{n}: {n}")
                            })
                            .collect();
                        let _ = writeln!(o, "            self = .{case}({})", args.join(", "));
                    }
                }
                let _ = writeln!(
                    o,
                    "        default:\n            throw ProtoError.invalidTag(type: \"{}\", tag: tag)\n        }}\n    }}\n}}",
                    e.name
                );
            }
        }
    }

    // 面板目录
    let mut panels = schema.panels.clone();
    panels.sort_by_key(|p| p.id);
    o.push_str("\n/// 热快照面板 id（帧头目录里的 `panel_id`）。\npublic enum PanelId: UInt16, Sendable, CaseIterable {\n");
    for p in &panels {
        let _ = writeln!(o, "    case {} = {}", camel(&p.name), p.id);
    }
    o.push_str("}\n\n/// 各面板当前内容；还没收到过的面板为 nil。\npublic struct SnapshotPanels: Sendable, Equatable {\n");
    for p in &panels {
        let _ = writeln!(o, "    public var {}: {}?", camel(&p.name), p.ty);
    }
    o.push_str("\n    public init() {}\n\n");
    o.push_str("    mutating func decodePanel(_ id: PanelId, from r: inout ProtoReader) throws {\n        switch id {\n");
    for p in &panels {
        let n = camel(&p.name);
        let _ = writeln!(
            o,
            "        case .{n}:\n            {n} = try {}(from: &r)",
            p.ty
        );
    }
    o.push_str("        }\n    }\n\n");
    o.push_str("    /// 编码一个面板；该面板为 nil 时返回 false。\n");
    o.push_str("    func encodePanel(_ id: PanelId, to w: inout ProtoWriter) -> Bool {\n        switch id {\n");
    for p in &panels {
        let n = camel(&p.name);
        let _ = writeln!(
            o,
            "        case .{n}:\n            guard let v = {n} else {{ return false }}\n            v.encode(to: &w)"
        );
    }
    o.push_str("        }\n        return true\n    }\n}\n");
    o.push_str(FRAME);
    o
}
