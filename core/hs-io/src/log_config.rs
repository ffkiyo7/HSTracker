//! `log.config` 启动校验（blueprint §3.2，T2-09 §1）。
//!
//! 只检测、只生成建议内容，**不写**用户真实的 `log.config`（写不写由阶段 4 UI 让用户点）。
//! 解析与每节的有效性照抄旧版 `CoreManager.setup()` + `LogLineZone.isValid()`：按 `[` 切节、
//! 按 `=` 切键值（取第一段作键、最后一段作值）、缺省值 `LogLevel=1` / `FilePrinting=true` /
//! `ConsolePrinting=false` / `ScreenPrinting=false` / `Verbose=false`；有效 = 前四项为缺省值且
//! `Verbose` 恰好等于本节是否要求 verbose（只有 `Power` 要求）。
//!
//! 与旧版的差别：
//! - 只查新版要读的 `Power` / `LoadingScreen` / `Decks` 三节（旧版还要 `Rachelle`、`Arena`、
//!   `FullScreenFX`，新版不读这些日志）；
//! - 修复建议保留文件里其他的节，只替换 / 追加这三节（旧版整份重写，会丢掉用户的其他节）；
//! - `GameNetLogger.log` 不往 `log.config` 写节（客户端默认就写），只检查当前会话目录里有没有。

use std::io;
use std::path::{Path, PathBuf};

/// 新版要求的三节，按写入顺序。
pub const REQUIRED_SECTIONS: [&str; 3] = ["Power", "LoadingScreen", "Decks"];

/// 默认路径 `~/Library/Preferences/Blizzard/Hearthstone/log.config`（`HOME` 未设置时为 `None`）。
pub fn default_log_config_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Preferences/Blizzard/Hearthstone/log.config"))
}

/// 一节的问题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionIssue {
    /// 没有这一节。
    Missing,
    /// 有这一节，但某个键的值不对。
    BadValue {
        /// 键名
        key: &'static str,
        /// 实际值（原文）
        found: String,
        /// 应为
        expected: &'static str,
    },
}

/// 一节的诊断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionStatus {
    /// 节名
    pub name: &'static str,
    /// 问题（空 = 有效）
    pub issues: Vec<SectionIssue>,
}

/// `log.config` 的诊断结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConfigStatus {
    /// 检查的路径。
    pub path: PathBuf,
    /// 文件是否存在（不存在时三节都记为 `Missing`）。
    pub file_exists: bool,
    /// 三节的诊断，按 [`REQUIRED_SECTIONS`] 顺序。
    pub sections: Vec<SectionStatus>,
}

impl LogConfigStatus {
    /// 三节都有效。
    pub fn is_ok(&self) -> bool {
        self.sections.iter().all(|s| s.issues.is_empty())
    }

    /// `Power` 节存在但 `Verbose` 不是 `true`。
    pub fn power_not_verbose(&self) -> bool {
        self.sections.iter().any(|s| {
            s.name == "Power"
                && s.issues
                    .iter()
                    .any(|i| matches!(i, SectionIssue::BadValue { key: "Verbose", .. }))
        })
    }
}

/// 解析出的一节（原始键值，键取 `=` 前第一段、值取最后一段，同旧版）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSection {
    name: String,
    keys: Vec<(String, String)>,
}

/// 照抄旧版切法：按 `[` 切块、去掉 `]`、按 `\n` 切行、丢空行与空白行，块首行是节名。
fn parse_sections(text: &str) -> Vec<ParsedSection> {
    let mut out = Vec::new();
    for block in text.split('[') {
        let block = block.replace(']', "");
        let mut lines = block
            .split('\n')
            .filter(|l| !l.is_empty())
            .filter(|l| !l.trim().is_empty());
        let Some(name) = lines.next() else { continue };
        let keys = lines
            .map(|l| {
                let mut parts = l.split('=');
                let key = parts.next().unwrap_or_default().to_owned();
                let value = l.rsplit('=').next().unwrap_or_default().to_owned();
                (key, value)
            })
            .collect();
        out.push(ParsedSection {
            name: name.to_owned(),
            keys,
        });
    }
    out
}

fn check_section(name: &'static str, found: Option<&ParsedSection>) -> SectionStatus {
    let Some(sec) = found else {
        return SectionStatus {
            name,
            issues: vec![SectionIssue::Missing],
        };
    };
    // 缺省值同 `LogLineZone`；后出现的同名键覆盖前面的。
    let mut log_level = "1".to_owned();
    let mut file_printing = "true".to_owned();
    let mut console_printing = "false".to_owned();
    let mut screen_printing = "false".to_owned();
    let mut verbose = "false".to_owned();
    for (k, v) in &sec.keys {
        match k.as_str() {
            // 旧版 `Int(value) ?? 1`：解析不了当 1。
            "LogLevel" => {
                log_level = match v.parse::<i64>() {
                    Ok(n) => n.to_string(),
                    Err(_) => "1".to_owned(),
                };
            }
            "FilePrinting" => file_printing.clone_from(v),
            "ConsolePrinting" => console_printing.clone_from(v),
            "ScreenPrinting" => screen_printing.clone_from(v),
            "Verbose" => verbose.clone_from(v),
            _ => {}
        }
    }
    let require_verbose = name == "Power";
    let mut issues = Vec::new();
    let mut want = |key: &'static str, found: &str, expected: &'static str| {
        if found != expected {
            issues.push(SectionIssue::BadValue {
                key,
                found: found.to_owned(),
                expected,
            });
        }
    };
    want("LogLevel", &log_level, "1");
    want("FilePrinting", &file_printing, "true");
    want("ConsolePrinting", &console_printing, "false");
    want("ScreenPrinting", &screen_printing, "false");
    // 旧版 `verbose = value == "true"`，比较的是布尔。
    let is_verbose = verbose == "true";
    if is_verbose != require_verbose {
        issues.push(SectionIssue::BadValue {
            key: "Verbose",
            found: verbose,
            expected: if require_verbose { "true" } else { "false" },
        });
    }
    SectionStatus { name, issues }
}

/// 诊断一份 `log.config` 的文本。
pub fn check_log_config_text(path: &Path, text: Option<&str>) -> LogConfigStatus {
    let parsed = text.map(parse_sections).unwrap_or_default();
    let sections = REQUIRED_SECTIONS
        .iter()
        .map(|&name| check_section(name, parsed.iter().find(|s| s.name == name)))
        .collect();
    LogConfigStatus {
        path: path.to_owned(),
        file_exists: text.is_some(),
        sections,
    }
}

/// 读取并诊断 `path`。文件不存在不算错误（三节都 `Missing`）；读失败（权限、非 UTF-8）返回错误。
pub fn check_log_config(path: &Path) -> io::Result<LogConfigStatus> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(check_log_config_text(path, Some(&text))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(check_log_config_text(path, None)),
        Err(e) => Err(e),
    }
}

/// 一节的标准内容（同 `LogLineZone.toString()`）。
fn canonical_section(name: &str) -> String {
    let mut s = format!(
        "[{name}]\nLogLevel=1\nFilePrinting=true\nConsolePrinting=false\nScreenPrinting=false\n"
    );
    if name == "Power" {
        s.push_str("Verbose=true\n");
    }
    s
}

/// 修复建议：保留原文件里其他节的原文，把三节换成标准内容（原来没有的追加到末尾）。
/// 原文已有效时原样返回。只生成文本，不写盘。
pub fn suggested_log_config(existing: Option<&str>) -> String {
    let text = existing.unwrap_or("");
    if check_log_config_text(Path::new(""), existing).is_ok() {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut written = [false; 3];
    // 按 `[` 起始的行切节，保留节外与其他节的原文。
    let mut blocks: Vec<&str> = Vec::new();
    let mut start = 0;
    for (i, _) in text.match_indices('[') {
        let at_line_start = i == 0 || text.as_bytes()[i - 1] == b'\n';
        if at_line_start && i > start {
            blocks.push(&text[start..i]);
            start = i;
        }
    }
    if start < text.len() {
        blocks.push(&text[start..]);
    }
    for block in blocks {
        let name = block
            .strip_prefix('[')
            .and_then(|b| b.split(']').next())
            .unwrap_or("");
        if let Some(k) = REQUIRED_SECTIONS.iter().position(|&r| r == name) {
            if !written[k] {
                out.push_str(&canonical_section(name));
                written[k] = true;
            }
            continue;
        }
        out.push_str(block);
        if !block.ends_with('\n') {
            out.push('\n');
        }
    }
    for (k, name) in REQUIRED_SECTIONS.iter().enumerate() {
        if !written[k] {
            out.push_str(&canonical_section(name));
        }
    }
    out
}

/// `GameNetLogger.log` 是否在会话目录里（不存在时由上层提示；不改 `log.config`）。
pub fn game_net_log_present(session_dir: &Path) -> bool {
    session_dir.join("GameNetLogger.log").is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "[Power]\nLogLevel=1\nFilePrinting=true\nConsolePrinting=false\n\
ScreenPrinting=false\nVerbose=true\n[Rachelle]\nLogLevel=1\n[LoadingScreen]\nLogLevel=1\n\
FilePrinting=true\nConsolePrinting=false\nScreenPrinting=false\n[Decks]\nLogLevel=1\n\
FilePrinting=true\nConsolePrinting=false\nScreenPrinting=false\n";

    fn st(text: Option<&str>) -> LogConfigStatus {
        check_log_config_text(Path::new("log.config"), text)
    }

    #[test]
    fn good_config_is_ok_and_untouched() {
        let s = st(Some(GOOD));
        assert!(s.is_ok(), "{s:?}");
        assert_eq!(suggested_log_config(Some(GOOD)), GOOD);
    }

    #[test]
    fn missing_section() {
        let text = GOOD.replace("[Decks]", "[Deckz]");
        let s = st(Some(&text));
        assert!(!s.is_ok());
        assert_eq!(s.sections[2].issues, vec![SectionIssue::Missing]);
        assert!(s.sections[0].issues.is_empty() && s.sections[1].issues.is_empty());
        let fixed = suggested_log_config(Some(&text));
        assert!(st(Some(&fixed)).is_ok());
        assert!(fixed.contains("[Deckz]") && fixed.contains("[Rachelle]"));
    }

    #[test]
    fn power_not_verbose() {
        let text = GOOD.replace("Verbose=true", "Verbose=false");
        let s = st(Some(&text));
        assert!(s.power_not_verbose());
        assert_eq!(
            s.sections[0].issues,
            vec![SectionIssue::BadValue {
                key: "Verbose",
                found: "false".into(),
                expected: "true"
            }]
        );
        // 缺 Verbose 行同样不合格（缺省 false）
        let text = GOOD.replace("Verbose=true\n", "");
        assert!(st(Some(&text)).power_not_verbose());
        let fixed = suggested_log_config(Some(&text));
        assert!(st(Some(&fixed)).is_ok(), "{fixed}");
        assert_eq!(fixed.matches("[Power]").count(), 1);
    }

    #[test]
    fn missing_file_and_bad_values() {
        let s = st(None);
        assert!(!s.file_exists);
        assert!(
            s.sections
                .iter()
                .all(|x| x.issues == vec![SectionIssue::Missing])
        );
        assert!(st(Some(&suggested_log_config(None))).is_ok());
        // 只写节名：缺省值都合格，但 Power 缺 Verbose
        let s = st(Some("[Power]\n[LoadingScreen]\n[Decks]\n"));
        assert!(s.sections[1].issues.is_empty() && s.sections[2].issues.is_empty());
        assert!(s.power_not_verbose());
        // 关掉文件输出、非 Power 开 Verbose（旧版判无效）
        let text = GOOD.replace(
            "[Decks]\nLogLevel=1\nFilePrinting=true",
            "[Decks]\nLogLevel=1\nVerbose=true\nFilePrinting=false",
        );
        let s = st(Some(&text));
        assert_eq!(s.sections[2].issues.len(), 2, "{s:?}");
        // LogLevel 解析不了按 1
        let s = st(Some(
            &GOOD.replace("[Power]\nLogLevel=1", "[Power]\nLogLevel=abc"),
        ));
        assert!(s.is_ok());
    }
}
