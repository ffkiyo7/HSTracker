//! 跨语言往返的 Rust 一侧（由 `xtask proto-roundtrip` 调用，T2-08 §3.3）。
//!
//! - `write <dir>`：把 [`cases::rust_cases`] 写成 `<kind>__<name>.bin`；
//! - `verify <dir>`：核对 Swift 复编的 `<kind>__<name>.swift.bin` 与原字节逐字节一致；
//!   解码 Swift 构造的 `swift__<kind>__<name>.bin`，与 Rust 期望值相等，且 Rust 复编后逐字节一致。

mod cases;

use std::path::Path;
use std::process::ExitCode;

use hs_proto::wire::{ColdRequest, EngineConfig, InputEvent};
use hs_proto::{Decode, Encode, SCHEMA_HASH};

fn write(dir: &Path) -> Result<(), String> {
    for c in cases::rust_cases() {
        let p = dir.join(format!("{}__{}.bin", c.kind, c.name));
        std::fs::write(&p, &c.bytes).map_err(|e| format!("写 {} 失败：{e}", p.display()))?;
    }
    println!(
        "proto_golden：已写 {} 个 Rust 用例",
        cases::rust_cases().len()
    );
    Ok(())
}

fn read(p: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("读 {} 失败：{e}", p.display()))
}

fn check_swift<T: Decode + Encode + PartialEq + std::fmt::Debug>(
    dir: &Path,
    kind: &str,
    cases: Vec<(&str, T)>,
) -> Result<usize, String> {
    let n = cases.len();
    for (name, want) in cases {
        let p = dir.join(format!("swift__{kind}__{name}.bin"));
        let bytes = read(&p)?;
        let got =
            T::from_bytes(&bytes).map_err(|e| format!("{}：Rust 解码失败：{e}", p.display()))?;
        if got != want {
            return Err(format!(
                "{}：值不一致\n  Swift: {got:?}\n  期望:  {want:?}",
                p.display()
            ));
        }
        if got.to_bytes() != bytes {
            return Err(format!("{}：Rust 复编后字节不一致", p.display()));
        }
        if want.to_bytes() != bytes {
            return Err(format!(
                "{}：Rust 直接编码期望值与 Swift 字节不一致",
                p.display()
            ));
        }
    }
    Ok(n)
}

fn verify(dir: &Path) -> Result<(), String> {
    let rust = cases::rust_cases();
    for c in &rust {
        let p = dir.join(format!("{}__{}.swift.bin", c.kind, c.name));
        let swift = read(&p)?;
        if swift != c.bytes {
            let at = swift
                .iter()
                .zip(&c.bytes)
                .position(|(a, b)| a != b)
                .unwrap_or(swift.len().min(c.bytes.len()));
            return Err(format!(
                "{}：Swift 复编与 Rust 原字节不一致（Rust {} 字节，Swift {} 字节，首个差异在第 {at} 字节）",
                p.display(),
                c.bytes.len(),
                swift.len()
            ));
        }
    }
    let hash = u64::from_bytes(&read(&dir.join("swift__meta__schema_hash.bin"))?)
        .map_err(|e| format!("Swift SCHEMA_HASH 解码失败：{e}"))?;
    if hash != SCHEMA_HASH {
        return Err(format!(
            "SCHEMA_HASH 不一致：Rust 0x{SCHEMA_HASH:016x}，Swift 0x{hash:016x}"
        ));
    }
    let n = check_swift::<InputEvent>(dir, "input", cases::swift_input_events())?
        + check_swift::<ColdRequest>(dir, "coldreq", cases::swift_cold_requests())?
        + check_swift::<EngineConfig>(dir, "config", cases::swift_engine_configs())?;
    println!(
        "proto_golden：Rust → Swift → Rust {} 个用例逐字节一致；Swift → Rust → Swift {n} 个用例值与字节一致；SCHEMA_HASH 0x{SCHEMA_HASH:016x}",
        rust.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.as_slice() {
        [mode, dir] if mode == "write" => write(Path::new(dir)),
        [mode, dir] if mode == "verify" => verify(Path::new(dir)),
        _ => Err("用法：proto_golden write|verify <目录>".into()),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("proto_golden：{e}");
            ExitCode::FAILURE
        }
    }
}
