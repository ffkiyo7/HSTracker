//! 仓库内开发工具入口：`scripts/build-rust.sh xtask <子命令> [参数]`。
//!
//! T2-01 只搭骨架：子命令清单与分发就位，具体实现由后续 task 填。

use std::process::ExitCode;

// 骨架期先占位链接依赖，后续 task 真正用上后删掉对应行。
use hs_carddb as _;
use hs_carddb_data as _;
use hs_engine as _;
use hs_io as _;
use hs_log as _;
use hs_model as _;
use hs_oracle as _;
use hs_proto as _;
use quick_xml as _;
use serde_json as _;
use unicode_normalization as _;

/// 子命令：名称、说明、由哪个 task 落地。
const COMMANDS: &[(&str, &str, &str)] = &[
    (
        "sync-cards",
        "从 hsdata 生成 CardDefs.bin（--fetch 联网拉取，--check 校验新鲜度）",
        "T2-02",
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
        // 依赖链：xtask 链到全部 workspace crate 与 xtask 专用第三方依赖。
        let crates = [
            hs_carddb_data::CRATE_NAME,
            hs_carddb::CRATE_NAME,
            hs_model::CRATE_NAME,
            hs_log::CRATE_NAME,
            hs_engine::CRATE_NAME,
            hs_proto::CRATE_NAME,
            hs_io::CRATE_NAME,
            hs_oracle::CRATE_NAME,
        ];
        assert_eq!(crates.len(), 8);
        assert!(crates.iter().all(|c| c.starts_with("hs-")));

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
            Outcome::NotImplemented("sync-cards", "T2-02")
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
