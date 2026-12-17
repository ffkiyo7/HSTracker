//! `xtask gen-proto`（生成 / `--check` 新鲜度校验）与 `xtask proto-roundtrip`（Rust ↔ Swift 双向往返）。
//!
//! xtask 不链接 workspace crate：往返测试里 Rust 一侧的编解码由 `hs-proto` 的 example
//! `proto_golden` 完成，这里只负责编排（cargo run → swiftc → Swift 驱动 → cargo run 校验）。

mod hash;
mod parser;
mod rust_gen;
mod swift_gen;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// 仓库根（`core/xtask/../..`）。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("仓库根目录")
}

const SCHEMA: &str = "proto/schema.def";
const RUST_OUT: &str = "core/hs-proto/src/generated.rs";
const SWIFT_OUT: &str = "app/Sources/Generated/Proto.swift";

/// 由 schema 文本生成（Rust, Swift, hash）。
fn render(src: &str) -> Result<(String, String, u64), String> {
    let schema = parser::parse(src).map_err(|e| e.to_string())?;
    let h = hash::schema_hash(&schema);
    let fp = hash::fnv1a64(src.as_bytes());
    Ok((
        rust_gen::generate(&schema, h, fp),
        swift_gen::generate(&schema, h, fp),
        h,
    ))
}

/// `gen-proto [--check]`。
pub(crate) fn run(args: &[String]) -> ExitCode {
    let check = match args {
        [] => false,
        [a] if a == "--check" => true,
        _ => {
            eprintln!("用法：xtask gen-proto [--check]");
            return ExitCode::from(2);
        }
    };
    let root = repo_root();
    let src = match std::fs::read_to_string(root.join(SCHEMA)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("gen-proto：读不到 {SCHEMA}：{e}");
            return ExitCode::from(2);
        }
    };
    let (rust, swift, h) = match render(&src) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("gen-proto：{e}");
            return ExitCode::FAILURE;
        }
    };
    let outputs = [(RUST_OUT, rust), (SWIFT_OUT, swift)];
    if check {
        let mut stale = Vec::new();
        for (rel, want) in &outputs {
            match std::fs::read(root.join(rel)) {
                Ok(have) if have == want.as_bytes() => {}
                Ok(_) => stale.push(format!("{rel}（与 schema.def 生成结果不一致）")),
                Err(_) => stale.push(format!("{rel}（不存在）")),
            }
        }
        if stale.is_empty() {
            println!("gen-proto --check：生成物与 {SCHEMA} 一致（SCHEMA_HASH = 0x{h:016x}）");
            ExitCode::SUCCESS
        } else {
            for s in &stale {
                eprintln!("gen-proto --check：{s}");
            }
            eprintln!("请运行 scripts/build-rust.sh xtask gen-proto 并提交生成物。");
            ExitCode::FAILURE
        }
    } else {
        for (rel, content) in &outputs {
            let path = root.join(rel);
            if let Some(dir) = path.parent()
                && let Err(e) = std::fs::create_dir_all(dir)
            {
                eprintln!("gen-proto：建目录 {} 失败：{e}", dir.display());
                return ExitCode::FAILURE;
            }
            if std::fs::read(&path).is_ok_and(|b| b == content.as_bytes()) {
                println!("gen-proto：{rel} 未变");
                continue;
            }
            if let Err(e) = std::fs::write(&path, content) {
                eprintln!("gen-proto：写 {rel} 失败：{e}");
                return ExitCode::FAILURE;
            }
            println!("gen-proto：已写 {rel}");
        }
        println!("SCHEMA_HASH = 0x{h:016x}");
        ExitCode::SUCCESS
    }
}

/// 往返测试的工作目录（GM7 上）。
fn golden_dir() -> PathBuf {
    let gm7 = std::env::var("HSTRACKER_GM7_ROOT").unwrap_or_else(|_| "/Volumes/GM7".into());
    PathBuf::from(gm7).join("rust/tmp")
}

fn step(name: &str, cmd: &mut Command) -> Result<(), ExitCode> {
    println!("proto-roundtrip：{name}");
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => {
            eprintln!("proto-roundtrip：「{name}」失败（{s}）");
            Err(ExitCode::FAILURE)
        }
        Err(e) => {
            eprintln!("proto-roundtrip：「{name}」启动失败：{e}");
            Err(ExitCode::FAILURE)
        }
    }
}

/// `proto-roundtrip`：Rust 写 Golden → Swift 解码、断言、复编并写出自己构造的事件 → Rust 逐字节核对。
pub(crate) fn roundtrip(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("用法：xtask proto-roundtrip");
        return ExitCode::from(2);
    }
    match roundtrip_inner() {
        Ok(()) => {
            println!("proto-roundtrip：Rust ↔ Swift 双向逐字节一致");
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

fn roundtrip_inner() -> Result<(), ExitCode> {
    let root = repo_root();
    let tmp = golden_dir();
    let golden = tmp.join("proto-golden");
    let modcache = tmp.join("swift-modcache");
    let bin = tmp.join("proto-roundtrip");
    if golden.exists() {
        std::fs::remove_dir_all(&golden).map_err(|e| {
            eprintln!("proto-roundtrip：清理 {} 失败：{e}", golden.display());
            ExitCode::FAILURE
        })?;
    }
    for d in [&golden, &modcache] {
        std::fs::create_dir_all(d).map_err(|e| {
            eprintln!("proto-roundtrip：建目录 {} 失败：{e}", d.display());
            ExitCode::FAILURE
        })?;
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let core = root.join("core");
    let golden_cmd = |mode: &str| {
        let mut c = Command::new(&cargo);
        c.current_dir(&core).args([
            "run",
            "--offline",
            "--locked",
            "--quiet",
            "-p",
            "hs-proto",
            "--example",
            "proto_golden",
            "--",
            mode,
        ]);
        c.arg(&golden);
        c
    };
    step("Rust 编码 Golden", &mut golden_cmd("write"))?;
    step(
        "swiftc 编译 Proto.swift + 往返驱动（-swift-version 6 -warnings-as-errors）",
        Command::new("/usr/bin/swiftc")
            .current_dir(&root)
            .args([
                "-swift-version",
                "6",
                "-warnings-as-errors",
                "-parse-as-library",
            ])
            .arg("-module-cache-path")
            .arg(&modcache)
            .arg(SWIFT_OUT)
            .arg("core/hs-proto/tests/swift/roundtrip.swift")
            .arg("-o")
            .arg(&bin),
    )?;
    step("Swift 解码 / 断言 / 复编", Command::new(&bin).arg(&golden))?;
    step("Rust 逐字节核对", &mut golden_cmd("verify"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 入库的 schema 能解析，且生成结果确定（同输入两次生成逐字节一致）。
    #[test]
    fn repo_schema_renders_deterministically() {
        let src = std::fs::read_to_string(repo_root().join(SCHEMA)).unwrap();
        let a = render(&src).unwrap();
        let b = render(&src).unwrap();
        assert_eq!(a, b);
        assert!(a.0.starts_with(rust_gen::HEADER));
        assert!(a.1.starts_with(rust_gen::HEADER));
        assert!(a.0.contains(&format!("0x{:016x}", a.2)));
        assert!(a.1.contains(&format!("0x{:016x}", a.2)));
    }

    /// 只改注释：SCHEMA_HASH 不变，但生成物里的原文指纹变了，`--check` 照样能发现。
    #[test]
    fn comment_edit_changes_outputs_but_not_hash() {
        let src = std::fs::read_to_string(repo_root().join(SCHEMA)).unwrap();
        let edited = format!("{src}# 新注释\n");
        let (r1, s1, h1) = render(&src).unwrap();
        let (r2, s2, h2) = render(&edited).unwrap();
        assert_eq!(h1, h2);
        assert_ne!(r1, r2);
        assert_ne!(s1, s2);
    }

    /// 改 schema 的任意一个字节（这里改一个字段名）都会改变生成物与哈希。
    #[test]
    fn schema_edit_changes_outputs() {
        let src = std::fs::read_to_string(repo_root().join(SCHEMA)).unwrap();
        let edited = src.replacen("has_coin", "has_coins", 1);
        let (r1, s1, h1) = render(&src).unwrap();
        let (r2, s2, h2) = render(&edited).unwrap();
        assert_ne!(h1, h2);
        assert_ne!(r1, r2);
        assert_ne!(s1, s2);
    }
}
