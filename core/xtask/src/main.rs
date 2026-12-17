//! 仓库内开发工具入口：`scripts/build-rust.sh xtask <子命令> [参数]`。
//!
//! T2-01 搭骨架；`sync-cards` 由 T2-02 落地，`gen-proto` / `proto-roundtrip` 由 T2-08 落地。
//!
//! xtask **不依赖** `hs-carddb-data` 及其下游 crate：`CardDefs.bin` 不入库，新克隆没有它时
//! `hs-carddb-data` 的 build.rs 会报错，xtask 必须在这种状态下也能编出来跑 `sync-cards` 自举。

mod gen_proto;
mod sync_cards;

use std::process::ExitCode;

// 骨架期先占位链接依赖，后续 task 真正用上后删掉对应行。
use serde_json as _;

/// 子命令：名称、说明、由哪个 task 落地。
const COMMANDS: &[(&str, &str, &str)] = &[
    (
        "sync-cards",
        "本机卡牌数据 → CardDefs.bin + 生成物（--fetch 联网拉取，--check 校验新鲜度）",
        "T2-02",
    ),
    (
        "audit",
        "卡库审计门 audit --strict（T2-02 只建空壳，阶段 3 落地）",
        "阶段 3",
    ),
    (
        "oracle-diff",
        "Golden Oracle 全量对账（--stage 2-full）",
        "T2-04",
    ),
    (
        "gen-proto",
        "由 proto/schema.def 生成 Rust / Swift 编解码（--check 校验新鲜度）",
        "T2-08",
    ),
    (
        "proto-roundtrip",
        "Rust ↔ Swift 双向 Golden 字节往返",
        "T2-08",
    ),
];

fn help_text() -> String {
    let mut s = String::from(
        "xtask — HSTracker core 开发工具\n\n用法：scripts/build-rust.sh xtask <子命令> [参数]\n\n子命令：\n",
    );
    for (name, about, task) in COMMANDS {
        s.push_str(&format!("  {name:<16} {about}（{task}）\n"));
    }
    s.push_str("  help             显示本帮助（亦可用 -h / --help）\n");
    s
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    /// 打印到 stdout，退出 0。
    Help,
    /// `sync-cards`（T2-02），带其余参数。
    SyncCards(Vec<String>),
    /// `gen-proto`（T2-08），带其余参数。
    GenProto(Vec<String>),
    /// `proto-roundtrip`（T2-08），带其余参数。
    ProtoRoundtrip(Vec<String>),
    /// 已知子命令但尚未实现：子命令名与负责的 task。
    NotImplemented(&'static str, &'static str),
    /// 用法错误（缺子命令或未知子命令），退出 2。
    Usage(String),
}

fn dispatch(args: &[String]) -> Outcome {
    let Some(cmd) = args.first() else {
        return Outcome::Usage("缺少子命令".to_owned());
    };
    match cmd.as_str() {
        "-h" | "--help" | "help" => Outcome::Help,
        "sync-cards" => Outcome::SyncCards(args[1..].to_vec()),
        "gen-proto" => Outcome::GenProto(args[1..].to_vec()),
        "proto-roundtrip" => Outcome::ProtoRoundtrip(args[1..].to_vec()),
        other => match COMMANDS.iter().find(|(name, _, _)| *name == other) {
            Some((name, _, task)) => Outcome::NotImplemented(name, task),
            None => Outcome::Usage(format!("未知子命令：{other}")),
        },
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Outcome::Help => {
            print!("{}", help_text());
            ExitCode::SUCCESS
        }
        Outcome::SyncCards(rest) => sync_cards::run(&rest),
        Outcome::GenProto(rest) => gen_proto::run(&rest),
        Outcome::ProtoRoundtrip(rest) => gen_proto::roundtrip(&rest),
        Outcome::NotImplemented(name, task) => {
            eprintln!("xtask {name}：尚未实现（由 {task} 落地）");
            ExitCode::FAILURE
        }
        Outcome::Usage(msg) => {
            eprintln!("xtask：{msg}\n\n{}", help_text());
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn smoke() {
        // xtask 专用第三方依赖可用（workspace crate 的依赖链冒烟由各 crate 自己的 smoke 测试覆盖；
        // xtask 不再链接它们，理由见文件头）。
        let v: serde_json::Value = serde_json::from_str("[1,2]").unwrap();
        assert_eq!(v[1], 2);

        let mut reader = quick_xml::Reader::from_str("<CardDefs/>");
        assert!(matches!(
            reader.read_event().unwrap(),
            quick_xml::events::Event::Empty(_)
        ));

        assert!(unicode_normalization::is_nfc("炉石传说"));
        assert!(!unicode_normalization::is_nfc("e\u{301}"));
    }

    #[test]
    fn dispatch_routes_subcommands() {
        assert_eq!(dispatch(&args(&["--help"])), Outcome::Help);
        assert_eq!(dispatch(&args(&["-h"])), Outcome::Help);
        assert_eq!(dispatch(&args(&["help"])), Outcome::Help);
        assert_eq!(
            dispatch(&args(&["sync-cards", "--check"])),
            Outcome::SyncCards(args(&["--check"]))
        );
        assert_eq!(
            dispatch(&args(&["oracle-diff"])),
            Outcome::NotImplemented("oracle-diff", "T2-04")
        );
        assert_eq!(
            dispatch(&args(&["gen-proto", "--check"])),
            Outcome::GenProto(args(&["--check"]))
        );
        assert_eq!(
            dispatch(&args(&["proto-roundtrip"])),
            Outcome::ProtoRoundtrip(vec![])
        );
        assert!(matches!(dispatch(&args(&[])), Outcome::Usage(_)));
        assert!(matches!(dispatch(&args(&["bogus"])), Outcome::Usage(_)));
    }

    #[test]
    fn help_lists_every_subcommand() {
        let help = help_text();
        for (name, _, _) in COMMANDS {
            assert!(help.contains(name), "help 缺少 {name}");
        }
    }
}
