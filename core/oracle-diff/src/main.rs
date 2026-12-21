//! Golden Oracle 全量对账 CLI（独立包，经 `scripts/build-rust.sh oracle-diff ...` 调用）。
//!
//! 退出码（`T2-04.md` §3.10）：
//! - `0`：全部选中对局 0 Diff（或 `-h` / `--help`）
//! - `1`：存在差异 / 单局结构失配（含身份硬断言失败），或其余校验/参数/数据错误
//! - `2`：Oracle 语料目录或 `manifest.json` 缺失

use std::collections::BTreeSet;
use std::io::Write as _;
use std::process::ExitCode;

use hs_oracle::OracleError;
use hs_oracle::driver::{EngineKind, RunConfig, run_reconciliation};
use hs_oracle::manifest::default_oracle_dir;
use hs_oracle::project::{
    DiffScope, STAGE3_SECTIONS, StagePreset, VALID_SECTIONS, parse_unexclude,
};
use hs_oracle::related::RelatedLayer;
use hs_oracle::report::default_summary_path;

fn usage() -> &'static str {
    "\
oracle-diff — Golden Oracle 全量对账工具

用法：scripts/build-rust.sh oracle-diff [选项]

选项：
  --engine <hs-engine|echo|null>  指定对账引擎（默认 hs-engine）
  --stage <2-core|2-entities|2-full|3-full>
                                  指定口径预设（默认 2-full；3-full = 2-full 再摘除 6 项阶段 3
                                  投影、只剩 queued_action_count，阶段 3 收尾前必有 Diff，不进门禁）
  --unexclude <field>             临时摘除一项阶段 3 投影纳入对账（可重复）：secrets、counters（2-full 都已含）、
                                  active_effects、highlights、related_cards、
                                  opponent_tracker.related_cards；queued_action_count 不能摘除
  --related-layer <L1|L2|L3>      摘除 related_cards 与 opponent_tracker.related_cards，且只比源卡在
                                  rules/inventory.toml 里属于该层的条目（T3-02 临时口径，T3-06 删除）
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
  1  存在差异 / 结构失配，或其他校验/数据错误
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

/// 阶段 2 面板 + 阶段 3 顶级投影面板（后者只在摘除后才参与比对）。
fn is_known_section(s: &str) -> bool {
    VALID_SECTIONS.contains(&s) || STAGE3_SECTIONS.contains(&s)
}

fn unknown_section(s: &str) -> String {
    format!(
        "未知面板：{s}（可选：{}；阶段 3 已摘除时另可选：{}）",
        VALID_SECTIONS.join(", "),
        STAGE3_SECTIONS.join(", ")
    )
}

enum ParseOutcome {
    Help,
    Run(Box<RunConfig>),
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut engine = EngineKind::Real;
    let mut preset = StagePreset::Stage2Full;
    let mut sections: Option<BTreeSet<String>> = None;
    let mut fields: Option<BTreeSet<String>> = None;
    let mut slugs: Option<Vec<String>> = None;
    let mut all_diffs = false;
    let mut verify_sha256 = true;
    let mut unexcluded: BTreeSet<String> = BTreeSet::new();
    let mut related_layer: Option<RelatedLayer> = None;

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
                    format!("未知 --stage 值：{v}（可选：2-core、2-entities、2-full、3-full）")
                })?;
            }
            "--unexclude" => {
                let v = next_val("--unexclude", &mut i)?;
                unexcluded.insert(parse_unexclude(&v)?.to_owned());
            }
            "--related-layer" => {
                let v = next_val("--related-layer", &mut i)?;
                related_layer = Some(RelatedLayer::load(v.trim())?);
            }
            "--sections" => {
                let v = next_val("--sections", &mut i)?;
                let list = parse_csv(&v);
                if list.is_empty() {
                    return Err("--sections 不能为空".to_owned());
                }
                for s in &list {
                    if !is_known_section(s) {
                        return Err(unknown_section(s));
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
                        format!("未知 --stage 值：{v}（可选：2-core、2-entities、2-full、3-full）")
                    })?;
                } else if let Some(v) = other.strip_prefix("--unexclude=") {
                    unexcluded.insert(parse_unexclude(v)?.to_owned());
                } else if let Some(v) = other.strip_prefix("--related-layer=") {
                    related_layer = Some(RelatedLayer::load(v.trim())?);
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

    Ok(ParseOutcome::Run(Box::new(RunConfig {
        oracle_dir: default_oracle_dir(),
        engine,
        scope: DiffScope {
            preset,
            sections,
            fields,
            unexcluded,
            related_layer,
        },
        slugs,
        source_type_filter: None,
        all_diffs,
        verify_sha256,
    })))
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
        OracleError::Sha256Mismatch { .. }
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
            // 按层过滤一条都没留下，对账就是空转：当失败处理。
            if report.related_kept.is_some_and(|k| k.related_cards == 0) {
                eprintln!(
                    "oracle-diff: --related-layer 过滤后 Oracle 侧一条 related_cards 都没有，对账无效"
                );
                return ExitCode::from(1);
            }
            // 同理：口径里有计数器，却没有一条有值的可比。
            if report
                .counters_compared
                .is_some_and(|c| c.entries == 0 || (c.with_value == 0 && config.slugs.is_none()))
            {
                eprintln!("oracle-diff: 计数器在对账范围内，但 Oracle 侧没有可比的条目，对账无效");
                return ExitCode::from(1);
            }
            // 奥秘只在少数局出现：只跑指定几局时可以没有，全量时没有就是空转。
            if config.slugs.is_none()
                && report
                    .secrets_compared
                    .is_some_and(|c| c.active == 0 || c.list_rows == 0)
            {
                eprintln!("oracle-diff: 奥秘在对账范围内，但 Oracle 侧没有可比的条目，对账无效");
                return ExitCode::from(1);
            }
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
    use hs_oracle::project::stage3_panels;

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
        assert!(parse_args(&args(&["--stage", "4-full"])).is_err());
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

    #[test]
    fn stage3_switches() {
        // 默认口径只带已正式摘除的 counters（T3-03）与 secrets（T3-04）。
        let ParseOutcome::Run(cfg) = parse_args(&args(&[])).unwrap() else {
            panic!("expected Run");
        };
        assert!(cfg.scope.unexcluded.is_empty());
        assert_eq!(cfg.scope.unexcluded_panels(), vec!["secrets", "counters"]);

        // --unexclude 可重复、两种写法都认。
        let ParseOutcome::Run(cfg) = parse_args(&args(&[
            "--unexclude",
            "highlights",
            "--unexclude=opponent_tracker.related_cards",
        ]))
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(
            cfg.scope.unexcluded_panels(),
            vec![
                "secrets",
                "counters",
                "highlights",
                "opponent_tracker.related_cards"
            ]
        );
        assert!(!cfg.scope.is_full_phase2());

        // queued_action_count 与未知名拒绝。
        let err = parse_args(&args(&["--unexclude", "queued_action_count"]))
            .err()
            .expect("queued_action_count 必须拒绝");
        assert!(err.contains("永久排除"), "{err}");
        assert!(parse_args(&args(&["--unexclude", "entities"])).is_err());
        assert!(parse_args(&args(&["--unexclude"])).is_err());

        // 3-full：6 项全部摘除。
        let ParseOutcome::Run(cfg) = parse_args(&args(&["--stage", "3-full"])).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cfg.scope.preset, StagePreset::Stage3Full);
        assert_eq!(
            cfg.scope.unexcluded_panels(),
            stage3_panels().collect::<Vec<_>>()
        );
        assert_eq!(cfg.scope.excluded_panels(), vec!["queued_action_count"]);

        // 阶段 3 顶级面板可作 --sections 收窄。
        assert!(parse_args(&args(&["--stage", "3-full", "--sections", "secrets"])).is_ok());
    }

    #[test]
    fn related_layer_switch() {
        for list in [&["--related-layer", "L1"][..], &["--related-layer=L1"]] {
            let ParseOutcome::Run(cfg) = parse_args(&args(list)).unwrap() else {
                panic!("expected Run");
            };
            let layer = cfg.scope.related_layer.as_ref().expect("打开了按层过滤");
            assert_eq!(layer.layer, "L1");
            assert!(layer.cards.contains("CAP_805"));
            assert_eq!(
                cfg.scope.unexcluded_panels(),
                vec![
                    "secrets",
                    "counters",
                    "related_cards",
                    "opponent_tracker.related_cards"
                ]
            );
            assert!(!cfg.scope.is_full_phase2());
            assert!(cfg.scope.describe().contains("related-layer=L1"));
        }
        assert!(parse_args(&args(&["--related-layer", "L9"])).is_err());
        assert!(parse_args(&args(&["--related-layer"])).is_err());
    }
}
