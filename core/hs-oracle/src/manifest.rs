//! 读取 `manifest.json` 与 `oracle-inputs.json`，定位日志文件，执行可选 SHA-256 校验。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{OracleError, sha256};

/// 阶段 1 `manifest.json` 已登记的 10 项基线离线时序偏差（`stage2/README.md` §4.4）。
/// 新增偏差必须先经用户核实后再加入此白名单。
pub const KNOWN_DEVIATIONS: &[&str] = &[
    "secrets_avenge_deferred_to_top_block_end",
    "secrets_reckoning_deferred_to_top_block_end",
    "turn_queue_deferred_to_top_block_end",
    "hero_assignment_deferred_to_top_block_end",
    "transformed_secret_removal_deferred_to_top_block_end",
    "remote_live_secrets_disabled",
    "mulligan_guide_disabled",
    "per_game_independent_replay",
    "synthetic_reconnect_resets",
    "match_info_from_log_player_names",
];

/// Oracle `manifest.json` 顶层结构。
#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    /// schema 版本（当前 `"1.0"`）。
    pub schema_version: String,
    /// 导出时的卡库 build。
    pub carddb_build: u32,
    /// 卡库语言（`"zhCN"`）。
    pub hearthstone_language: String,
    /// 构筑计数器总数。
    pub constructed_counter_count: u32,
    /// 网络输入（`"none"`）。
    pub network_inputs: String,
    /// 已知离线偏差列表。
    pub known_deviations: Vec<String>,
    /// 所有输入日志/卡组文件的 sha256。
    pub inputs: BTreeMap<String, String>,
    /// 全部对局条目（78 份）。
    pub games: Vec<ManifestGame>,
}

/// `manifest.json` 中的单局元数据。
#[derive(Debug, Clone, Deserialize)]
pub struct ManifestGame {
    /// 唯一 slug（如 `fixture__2026-10-05-g7-rewind`）。
    pub slug: String,
    /// 相对 `oracle_dir` 的 JSONL 路径（`games/<slug>.jsonl`）。
    pub file: String,
    /// JSONL 文件的 SHA-256。
    pub sha256: String,
    /// 来源种类：`"fixture"` 或 `"gm7"`。
    pub source_type: String,
    /// fixture 相对仓库根路径；gm7 相对语料根路径（`raw/Hearthstone_...`）。
    pub source_path: String,
    /// 源文件内的 1-based 局号。
    pub game_index: usize,
    /// 对局类型（如 `GT_RANKED`）。
    pub game_type: String,
    /// 赛制（如 `FT_WILD`）。
    pub format_type: String,
    /// 客户端 build。
    pub build_number: u32,
    /// `"loading_screen"` 或 `"synthetic"`。
    pub game_start_source: String,
    /// 是否成功绑定卡组。
    pub deck_bound: bool,
    /// 未绑定原因（如 `bug-t11`）。
    pub deck_mismatch_reason: Option<String>,
    /// 是否截断局。
    pub truncated: bool,
    /// 变体名（如 `Some("nodeck")`）。
    pub variant: Option<String>,
    /// 标签列表。
    pub tags: Vec<String>,
    /// 重连分段数。
    pub segments: usize,
    /// Rewind 次数。
    pub rewind_count: usize,
    /// 写盘快照条数。
    pub snapshot_count: usize,
    /// 去重跳过快照条数。
    pub deduped_snapshots: usize,
    /// 延迟队列告警次数。
    pub queued_action_warnings: usize,
    /// 导出警告。
    pub warnings: Vec<String>,
}

/// 仓库冻结输入清单 `HSTrackerTests/Fixtures/oracle-inputs.json`。
#[derive(Debug, Clone, Deserialize)]
pub struct OracleInputs {
    /// schema 版本。
    pub schema_version: String,
    /// 15 份 fixture。
    pub fixtures: Vec<FixtureInput>,
    /// 9 个 GM7 会话。
    pub gm7_sessions: Vec<SessionInput>,
    /// `nodeck` 变体基 slug 列表。
    pub nodeck_variants: Vec<String>,
    /// 预期计数。
    pub expected: ExpectedCounts,
}

/// `oracle-inputs.json` 的 fixture 条目。
#[derive(Debug, Clone, Deserialize)]
pub struct FixtureInput {
    /// 名称。
    pub name: String,
    /// 相对仓库根的 `Power.log` 路径。
    pub power: String,
    /// 日期（`YYYY-MM-DD`）。
    pub date: String,
    /// 相对仓库根的 `*.deck.json` 路径。
    pub deck: String,
}

/// `oracle-inputs.json` 的 GM7 会话条目。
#[derive(Debug, Clone, Deserialize)]
pub struct SessionInput {
    /// 相对语料根的目录（`raw/Hearthstone_...`）。
    pub dir: String,
    /// 目录内文件及角色。
    pub files: Vec<SessionFileInput>,
}

/// GM7 会话内的单个日志文件条目。
#[derive(Debug, Clone, Deserialize)]
pub struct SessionFileInput {
    /// 文件名。
    pub name: String,
    /// 角色：`"power"` / `"loading_screen"` / `"decks"` / `"unused"`。
    pub role: String,
}

/// 预期数量汇总。
#[derive(Debug, Clone, Deserialize)]
pub struct ExpectedCounts {
    /// fixture 局数（15）。
    pub fixture_games: usize,
    /// GM7 局数（61）。
    pub gm7_games: usize,
    /// GM7 重连额外分段数（1）。
    pub gm7_reconnect_segments: usize,
    /// nodeck 变体数（2）。
    pub nodeck_variants: usize,
}

/// 仓库 fixture 卡组 JSON（`HSTrackerTests/Fixtures/*.deck.json`）。
#[derive(Debug, Clone, Deserialize)]
pub struct OracleDeckFile {
    /// 卡组名。
    pub name: String,
    /// 职业名（小写，如 `"rogue"`）。
    pub player_class: String,
    /// 主卡表。
    pub cards: Vec<DeckFileEntry>,
    /// 备牌表。
    #[serde(default)]
    pub sideboards: Vec<DeckFileSideboard>,
}

/// fixture 卡组 JSON 单条卡。
#[derive(Debug, Clone, Deserialize)]
pub struct DeckFileEntry {
    /// `card_id`。
    pub id: String,
    /// 张数。
    pub count: i64,
}

/// fixture 卡组 JSON 单条备牌组。
#[derive(Debug, Clone, Deserialize)]
pub struct DeckFileSideboard {
    /// 主人 `card_id`（如 `ETC_080`）。
    pub owner_card_id: String,
    /// 备牌卡表。
    pub cards: Vec<DeckFileEntry>,
}

/// GM7 挂载根目录（默认 `/Volumes/GM7`，可用 `HSTRACKER_GM7_ROOT` 覆盖）。
pub fn gm7_root() -> PathBuf {
    std::env::var_os("HSTRACKER_GM7_ROOT")
        .map_or_else(|| PathBuf::from("/Volumes/GM7"), PathBuf::from)
}

/// Oracle 语料根目录（取 `HSTRACKER_ORACLE_DIR`，默认 `$GM7_ROOT/hstracker-corpus/oracle`）。
pub fn default_oracle_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("HSTRACKER_ORACLE_DIR")
        && !v.is_empty()
    {
        return PathBuf::from(v);
    }
    gm7_root().join("hstracker-corpus/oracle")
}

/// 由 `oracle_dir` 推导语料根目录（`oracle_dir` 的父目录，含 `raw/`）。
pub fn corpus_root_from_oracle_dir(oracle_dir: &Path) -> PathBuf {
    oracle_dir
        .parent()
        .map_or_else(|| gm7_root().join("hstracker-corpus"), Path::to_path_buf)
}

/// 定位仓库根目录（含 `HSTrackerTests/Fixtures/oracle-inputs.json`）。
pub fn find_repo_root() -> Result<PathBuf, OracleError> {
    let manifest_rel = Path::new("HSTrackerTests/Fixtures/oracle-inputs.json");
    let from_cargo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if from_cargo.join(manifest_rel).is_file() {
        return Ok(from_cargo);
    }
    if let Ok(mut cur) = std::env::current_dir() {
        loop {
            if cur.join(manifest_rel).is_file() {
                return Ok(cur);
            }
            if !cur.pop() {
                break;
            }
        }
    }
    Err(OracleError::InvalidData(
        "找不到仓库根目录（缺少 HSTrackerTests/Fixtures/oracle-inputs.json）".to_owned(),
    ))
}

/// 读取并校验 `oracle-inputs.json`。
pub fn load_oracle_inputs(repo_root: &Path) -> Result<OracleInputs, OracleError> {
    read_inputs(&repo_root.join("HSTrackerTests/Fixtures/oracle-inputs.json"))
}

fn read_inputs(path: &Path) -> Result<OracleInputs, OracleError> {
    let bytes = std::fs::read(path).map_err(|source| OracleError::Io {
        path: path.to_owned(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| OracleError::Json {
        context: path.display().to_string(),
        source,
    })
}

/// 某个语料目录对应的输入清单：目录里自带 `oracle-inputs.json` 就用它（盲测语料），
/// 否则用仓库里的那份（78 局门槛）。
pub fn load_inputs_for(oracle_dir: &Path, repo_root: &Path) -> Result<OracleInputs, OracleError> {
    let own = oracle_dir.join("oracle-inputs.json");
    if own.is_file() {
        read_inputs(&own)
    } else {
        load_oracle_inputs(repo_root)
    }
}

/// 读取 `manifest.json`，检查语料目录结构与 `known_deviations` 白名单。
pub fn load_manifest(oracle_dir: &Path) -> Result<Manifest, OracleError> {
    if !oracle_dir.is_dir() {
        return Err(OracleError::CorpusMissing {
            path: oracle_dir.to_path_buf(),
            message: "语料目录不存在（GM7 未挂载或 HSTRACKER_ORACLE_DIR 无效）".to_owned(),
        });
    }
    let manifest_path = oracle_dir.join("manifest.json");
    if !manifest_path.is_file() {
        return Err(OracleError::CorpusMissing {
            path: manifest_path,
            message: "找不到 manifest.json".to_owned(),
        });
    }
    let games_dir = oracle_dir.join("games");
    if !games_dir.is_dir() {
        return Err(OracleError::CorpusMissing {
            path: games_dir,
            message: "找不到 games/ 目录".to_owned(),
        });
    }
    let bytes = std::fs::read(&manifest_path).map_err(|source| OracleError::Io {
        path: manifest_path.clone(),
        source,
    })?;
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|source| OracleError::Json {
            context: manifest_path.display().to_string(),
            source,
        })?;
    for dev in &manifest.known_deviations {
        if !KNOWN_DEVIATIONS.contains(&dev.as_str()) {
            return Err(OracleError::InvalidData(format!(
                "manifest.json 包含未登记的 known_deviation：{dev}（请先核实再入白名单）"
            )));
        }
    }
    Ok(manifest)
}

fn check_sha256(
    path: &Path,
    bytes: &[u8],
    expected_sha256: Option<&str>,
) -> Result<(), OracleError> {
    let expected = expected_sha256.ok_or_else(|| {
        OracleError::InvalidData(format!(
            "已开启 SHA-256 校验，但 manifest 缺少期望哈希：{}",
            path.display()
        ))
    })?;
    if expected.is_empty() {
        return Err(OracleError::InvalidData(format!(
            "已开启 SHA-256 校验，但 manifest 中期望哈希为空：{}",
            path.display()
        )));
    }
    let actual = sha256::hex_digest(bytes);
    if actual != expected {
        return Err(OracleError::Sha256Mismatch {
            path: path.to_path_buf(),
            expected: expected.to_owned(),
            actual,
        });
    }
    Ok(())
}

/// 读取文件并按模式校验：全量档强制校验 SHA-256（缺期望哈希直接报错），快档只校验非空（文件大小 > 0）。
pub fn read_verified(
    path: &Path,
    expected_sha256: Option<&str>,
    verify_sha256: bool,
) -> Result<Vec<u8>, OracleError> {
    let bytes = std::fs::read(path).map_err(|source| OracleError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if bytes.is_empty() {
        return Err(OracleError::InvalidData(format!(
            "文件为空（0 字节）：{}",
            path.display()
        )));
    }
    if verify_sha256 {
        check_sha256(path, &bytes, expected_sha256)?;
    }
    Ok(bytes)
}

/// 读取可为空的文件（如某些 GM7 会话的 0 字节 `LoadingScreen.log`），按需校验 SHA-256（开启时缺期望哈希直接报错）。
pub fn read_verified_allow_empty(
    path: &Path,
    expected_sha256: Option<&str>,
    verify_sha256: bool,
) -> Result<Vec<u8>, OracleError> {
    let bytes = std::fs::read(path).map_err(|source| OracleError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if verify_sha256 {
        check_sha256(path, &bytes, expected_sha256)?;
    }
    Ok(bytes)
}

/// 读取 fixture 卡组 JSON。
pub fn load_fixture_deck_file(path: &Path) -> Result<OracleDeckFile, OracleError> {
    let bytes = std::fs::read(path).map_err(|source| OracleError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|source| OracleError::Json {
        context: path.display().to_string(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_sha256_errors_when_expected_hash_is_missing_or_empty() {
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("hs-oracle-manifest-sha-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.log");
        let content = b"hello oracle\n";
        std::fs::write(&file, content).unwrap();
        let good_hash = sha256::hex_digest(content);

        // 开启校验但缺期望哈希 -> 必须报错，不得静默放行
        assert!(matches!(
            read_verified(&file, None, true),
            Err(OracleError::InvalidData(_))
        ));
        assert!(matches!(
            read_verified(&file, Some(""), true),
            Err(OracleError::InvalidData(_))
        ));
        assert!(matches!(
            read_verified_allow_empty(&file, None, true),
            Err(OracleError::InvalidData(_))
        ));

        // 哈希不匹配 -> Sha256Mismatch
        assert!(matches!(
            read_verified(&file, Some("0000"), true),
            Err(OracleError::Sha256Mismatch { .. })
        ));

        // 哈希匹配 -> 通过
        assert_eq!(
            read_verified(&file, Some(&good_hash), true).unwrap(),
            content
        );
        // 快档（verify_sha256 == false）即使无期望哈希也放行（只查非空）
        assert_eq!(read_verified(&file, None, false).unwrap(), content);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
