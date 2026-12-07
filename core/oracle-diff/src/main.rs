//! Golden Oracle 全量对账 CLI（独立包，经 `scripts/build-rust.sh oracle-diff ...` 调用）。
//!
//! 退出码（`T2-04.md` §3.10）：
//! - `0`：全部选中对局 0 Diff（或 `-h` / `--help`）
//! - `1`：存在差异 / 单局结构失配、默认真引擎（`hs-engine`）尚未实现，或其余校验/参数/数据错误
//! - `2`：Oracle 语料目录或 `manifest.json` 缺失

use std::collections::BTreeSet;
use std::io::Write as _;
use std::process::ExitCode;

use hs_oracle::OracleError;
use hs_oracle::driver::{EngineKind, RunConfig, run_reconciliation};
use hs_oracle::manifest::default_oracle_dir;
use hs_oracle::project::{DiffScope, StagePreset, VALID_SECTIONS};
use hs_oracle::report::default_summary_path;

fn usage() -> &'static str {
    "\
oracle-diff — Golden Oracle 全量对账工具

用法：scripts/build-rust.sh oracle-diff [选项]

选项：
  --engine <hs-engine|echo|null>  指定对账引擎（默认 hs-engine；T2-04 阶段未实现，报错退出 1）
  --stage <2-core|2-entities|2-full>
                                  指定阶段 2 口径预设（默认 2-full）
  --sections <a,b,c>              进一步收窄到指定面板（逗号分隔）
  --fields <x,y,z>                进一步收窄到指定字段路径（逗号分隔，如 turn,entities.zone）
  --slugs <a,b,c>                 只跑指定的对局 slug（逗号分隔）
  --all                           输出每局全部差异（默认每局只报首个差异）
  --no-sha256                     跳过 SHA-256 校验（默认全量档校验）
  -h, --help                      显示本帮助

环境变量：
  HSTRACKER_ORACLE_DIR            Oracle 语料根目录（默认 /Volumes/GM7/hstracker-corpus/oracle）
  HSTRACKER_GM7_ROOT              GM7 挂载点（默认 /Volumes/GM7）

退出码：
  0  全部 0 Diff
  1  存在差异 / 结构失配、真引擎尚未实现，或其他校验/数据错误
  2  Oracle 语料目录或 manifest.json 缺失
"
}

fn parse_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

enum ParseOutcome {
    Help,
    Run(RunConfig),
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut engine = EngineKind::Real;
    let mut preset = StagePreset::Stage2Full;
    let mut sections: Option<BTreeSet<String>> = None;
    let mut fields: Option<BTreeSet<String>> = None;
    let mut slugs: Option<Vec<String>> = None;
    let mut all_diffs = false;
    let mut verify_sha256 = true;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let next_val = |flag: &str, idx: &mut usize| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("参数 {flag} 缺少值"))
        };
        match arg {
            "-h" | "--help" => return Ok(ParseOutcome::Help),
            "--all" => all_diffs = true,
            "--no-sha256" => verify_sha256 = false,
            "--engine" => {
                let v = next_val("--engine", &mut i)?;
                engine = EngineKind::parse(&v).ok_or_else(|| {
                    format!("未知 --engine 值：{v}（可选：hs-engine、echo、null）")
                })?;
            }
            "--stage" => {
                let v = next_val("--stage", &mut i)?;
                preset = StagePreset::parse(&v).ok_or_else(|| {
                    format!("未知 --stage 值：{v}（可选：2-core、2-entities、2-full）")
                })?;
            }
            "--sections" => {
                let v = next_val("--sections", &mut i)?;
                let list = parse_csv(&v);
                if list.is_empty() {
                    return Err("--sections 不能为空".to_owned());
                }
                for s in &list {
                    if !VALID_SECTIONS.contains(&s.as_str()) {
                        return Err(format!(
                            "未知面板：{s}（可选：{}）",
                            VALID_SECTIONS.join(", ")
                        ));
                    }
                }
                sections = Some(list.into_iter().collect());
            }
            "--fields" => {
                let v = next_val("--fields", &mut i)?;
                let list = parse_csv(&v);
                if list.is_empty() {
                    return Err("--fields 不能为空".to_owned());
                }
                fields = Some(list.into_iter().collect());
            }
            "--slugs" => {
                let v = next_val("--slugs", &mut i)?;
                let list = parse_csv(&v);
                if list.is_empty() {
                    return Err("--slugs 不能为空".to_owned());
                }
                slugs = Some(list);
            }
            other => {
                if let Some(v) = other.strip_prefix("--engine=") {
                    engine = EngineKind::parse(v).ok_or_else(|| {
                        format!("未知 --engine 值：{v}（可选：hs-engine、echo、null）")
                    })?;
                } else if let Some(v) = other.strip_prefix("--stage=") {
                    preset = StagePreset::parse(v).ok_or_else(|| {
                        format!("未知 --stage 值：{v}（可选：2-core、2-entities、2-full）")
                    })?;
                } else if let Some(v) = other.strip_prefix("--sections=") {
                    let list = parse_csv(v);
                    if list.is_empty() {
                        return Err("--sections 不能为空".to_owned());
                    }
                    for s in &list {
                        if !VALID_SECTIONS.contains(&s.as_str()) {
                            return Err(format!(
                                "未知面板：{s}（可选：{}）",
                                VALID_SECTIONS.join(", ")
                            ));
                        }
                    }
                    sections = Some(list.into_iter().collect());
                } else if let Some(v) = other.strip_prefix("--fields=") {
                    let list = parse_csv(v);
                    if list.is_empty() {
                        return Err("--fields 不能为空".to_owned());
                    }
                    fields = Some(list.into_iter().collect());
                } else if let Some(v) = other.strip_prefix("--slugs=") {
                    let list = parse_csv(v);
                    if list.is_empty() {
                        return Err("--slugs 不能为空".to_owned());
                    }
                    slugs = Some(list);
                } else {
                    return Err(format!("未知参数：{other}"));
                }
            }
        }
        i += 1;
    }

    Ok(ParseOutcome::Run(RunConfig {
        oracle_dir: default_oracle_dir(),
        engine,
        scope: DiffScope {
            preset,
            sections,
            fields,
        },
        slugs,
        source_type_filter: None,
        all_diffs,
        verify_sha256,
    }))
}

fn write_stdout_ignoring_pipe(text: &str) {
    let mut out = std::io::stdout().lock();
    if let Err(e) = out.write_all(text.as_bytes())
        && e.kind() != std::io::ErrorKind::BrokenPipe
    {
        eprintln!("oracle-diff: 写标准输出失败：{e}");
    }
}

/// 按 `T2-04.md` §3.10 映射错误退出码：退出 2 只留给语料目录或 `manifest.json` 缺失。
fn exit_code_for_error(err: &OracleError) -> u8 {
    match err {
        OracleError::CorpusMissing { .. } => 2,
        OracleError::EngineNotImplemented
        | OracleError::Sha256Mismatch { .. }
        | OracleError::InvalidData(_)
        | OracleError::Io { .. }
        | OracleError::Json { .. } => 1,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = match parse_args(&args) {
        Ok(ParseOutcome::Help) => {
            write_stdout_ignoring_pipe(usage());
            return ExitCode::SUCCESS;
        }
        Ok(ParseOutcome::Run(cfg)) => cfg,
        Err(msg) => {
            eprintln!("oracle-diff: {msg}\n\n{}", usage());
            return ExitCode::from(1);
        }
    };

    match run_reconciliation(&config) {
        Ok(report) => {
            let summary_path = default_summary_path();
            if let Err(e) = report.write_json_summary(&summary_path) {
                eprintln!(
                    "oracle-diff: 写入机读摘要 {} 失败：{e}",
                    summary_path.display()
                );
            }
            write_stdout_ignoring_pipe(&report.format_human());
            if report.all_passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(err) => {
            eprintln!("oracle-diff: {err}");
            ExitCode::from(exit_code_for_error(&err))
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
    fn defaults_to_real_engine_and_stage_2_full() {
        let ParseOutcome::Run(cfg) = parse_args(&args(&[])).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cfg.engine, EngineKind::Real);
        assert_eq!(cfg.scope.preset, StagePreset::Stage2Full);
        assert!(cfg.scope.is_full_phase2());
        assert!(cfg.verify_sha256);
        assert!(!cfg.all_diffs);
    }

    #[test]
    fn parses_all_flags() {
        let ParseOutcome::Run(cfg) = parse_args(&args(&[
            "--engine",
            "null",
            "--stage",
            "2-core",
            "--sections",
            "turn,entities",
            "--fields",
            "entities.zone",
            "--slugs",
            "a,b",
            "--all",
            "--no-sha256",
        ]))
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cfg.engine, EngineKind::Null);
        assert_eq!(cfg.scope.preset, StagePreset::Stage2Core);
        assert!(!cfg.scope.is_full_phase2());
        assert_eq!(cfg.slugs, Some(vec!["a".to_owned(), "b".to_owned()]));
        assert!(cfg.all_diffs);
        assert!(!cfg.verify_sha256);
    }

    #[test]
    fn rejects_unknown_flag_or_engine() {
        assert!(parse_args(&args(&["--engine", "bogus"])).is_err());
        assert!(parse_args(&args(&["--stage", "3-full"])).is_err());
        assert!(parse_args(&args(&["--sections", "nope"])).is_err());
        assert!(parse_args(&args(&["--bogus"])).is_err());
    }

    #[test]
    fn exit_code_reserves_2_for_corpus_missing_only() {
        assert_eq!(
            exit_code_for_error(&OracleError::CorpusMissing {
                path: std::path::PathBuf::from("/nonexistent"),
                message: "missing".to_owned(),
            }),
            2
        );
        assert_eq!(exit_code_for_error(&OracleError::EngineNotImplemented), 1);
        assert_eq!(
            exit_code_for_error(&OracleError::InvalidData("bad split".to_owned())),
            1
        );
        assert_eq!(
            exit_code_for_error(&OracleError::Sha256Mismatch {
                path: std::path::PathBuf::from("a.jsonl"),
                expected: "aaa".to_owned(),
                actual: "bbb".to_owned(),
            }),
            1
        );
    }
}
