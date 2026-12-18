//! `xtask sync-cards`：本机卡牌数据 → `CardDefs.bin` + `carddb.lock.toml` + `hs-carddb/src/generated/`
//! + `hs-model/src/generated/log_enums.rs`（日志 `value=` 按名解析用的枚举，T2-03）。
//!
//! 规格见 `docs/rewrite/stage2/T2-02.md`。默认完全离线：
//! - build 号取 GM7 上炉石 `Info.plist` 的 `CFBundleVersion` 末段；
//! - `CardDefs.xml` 先找 GM7 `hstracker-corpus/carddefs/<build>/`，找不到再回退查本仓库或主仓库
//!   根目录（`git --git-common-dir` 的上级）的 `downloaded-frameworks/cards/<build>/`；
//! - 词条取 GM7 上 `Strings/zhCN/GLOBAL.txt`；枚举取仓库 `HSTracker/Logging/Enums/*.swift`。
//! - L1 静态卡池取仓库 `rules/static_pools.toml`（T3-02），烘焙前过第一级护栏 ①②与盘点一致性检查
//!   （`rules/inventory.toml` 的 L1 卡集合），任何一条不过就不写文件。
//!
//! `--fetch` 是唯一联网路径：本地候选路径都找不到时，从 `HearthSim/hsdata` 拉对应 build 的
//! `CardDefs.xml`（只连 github.com，本机代理在线时经代理），**落盘到 GM7**
//! （`/Volumes/GM7/hstracker-corpus/carddefs/<build>/CardDefs.xml`）。
//! `--check` 只在内存里重算一遍，与磁盘上的 lock、`.bin`、生成物逐字节比对，不写文件。

mod bin;
mod cards;
mod codegen;
mod swift;
mod xml;

#[allow(dead_code, unreachable_pub)]
#[path = "../../../hs-carddb/src/format.rs"]
mod format;
#[allow(dead_code, unreachable_pub)]
#[path = "../../../hs-rules/src/rules_toml.rs"]
mod rules_toml;
#[allow(dead_code, unreachable_pub)]
#[path = "../../../hs-carddb-data/build_support/sha256.rs"]
mod sha256;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

use unicode_normalization::is_nfc;

/// 用法错误 / 缺输入：退出 2；数据错误（NFC 等）或 `--check` 发现过期：退出 1。
#[derive(Debug)]
pub(crate) enum Failure {
    Usage(String),
    Data(String),
}

impl From<String> for Failure {
    fn from(s: String) -> Self {
        Failure::Data(s)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    check: bool,
    fetch: bool,
    xml: Option<PathBuf>,
    out_dir: Option<PathBuf>,
}

fn parse_options(args: &[String]) -> Result<Options, Failure> {
    let mut o = Options::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--check" => o.check = true,
            "--fetch" => o.fetch = true,
            "--xml" => {
                let v = it
                    .next()
                    .ok_or_else(|| Failure::Usage("--xml 需要路径".into()))?;
                o.xml = Some(PathBuf::from(v));
            }
            "--out-dir" => {
                let v = it
                    .next()
                    .ok_or_else(|| Failure::Usage("--out-dir 需要目录".into()))?;
                o.out_dir = Some(PathBuf::from(v));
            }
            other => return Err(Failure::Usage(format!("sync-cards 不认识的参数：{other}"))),
        }
    }
    if o.check && o.fetch {
        return Err(Failure::Usage("--check 不联网，不能和 --fetch 同用".into()));
    }
    Ok(o)
}

/// 仓库根目录（`core/xtask` 的上两级）。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn gm7_root() -> PathBuf {
    std::env::var_os("HSTRACKER_GM7_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Volumes/GM7"))
}

fn read(path: &Path) -> Result<Vec<u8>, Failure> {
    std::fs::read(path).map_err(|e| Failure::Usage(format!("读不到 {}：{e}", path.display())))
}

fn read_text(path: &Path) -> Result<String, Failure> {
    String::from_utf8(read(path)?)
        .map_err(|_| Failure::Data(format!("{} 不是合法 UTF-8", path.display())))
}

/// `Info.plist` 的 `CFBundleVersion`（如 `37.2.258741`）取最后一段。
fn parse_build(plist: &str) -> Result<u32, String> {
    let key = plist
        .find("<key>CFBundleVersion</key>")
        .ok_or("Info.plist 里没有 CFBundleVersion")?;
    let rest = &plist[key..];
    let open = rest
        .find("<string>")
        .ok_or("CFBundleVersion 后面没有 <string>")?
        + 8;
    let close = rest[open..]
        .find("</string>")
        .ok_or("CFBundleVersion 的 <string> 没闭合")?;
    let version = rest[open..open + close].trim();
    version
        .rsplit('.')
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or_else(|| format!("CFBundleVersion `{version}` 末段不是数字"))
}

/// `GLOBAL.txt`（`TAG\tTEXT\tCOMMENT`，CRLF）里阶段 4/5 要用的游戏词条，按 key 排序。
fn parse_terms(text: &str) -> Result<Vec<(String, String)>, String> {
    const PREFIXES: &[&str] = &["GLOBAL_CARD_SET_", "GLOBAL_CLASS_", "GLOBAL_KEYWORD_"];
    let mut out = std::collections::BTreeMap::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let mut cols = line.split('\t');
        let (Some(key), Some(value)) = (cols.next(), cols.next()) else {
            continue;
        };
        if PREFIXES.iter().any(|p| key.starts_with(p))
            && out.insert(key.to_owned(), value.to_owned()).is_some()
        {
            return Err(format!("GLOBAL.txt 词条 {key} 重复"));
        }
    }
    if out.is_empty() {
        return Err(
            "GLOBAL.txt 里没有任何 GLOBAL_CARD_SET_ / GLOBAL_CLASS_ / GLOBAL_KEYWORD_ 词条".into(),
        );
    }
    Ok(out.into_iter().collect())
}

/// 主仓库根目录（worktree 时为 `git --git-common-dir` 的上级）。
fn main_repo_root(repo: &Path) -> Option<PathBuf> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let dir = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    dir.parent().map(Path::to_path_buf)
}

fn xml_candidates(repo: &Path, gm7: &Path, build: u32) -> Vec<PathBuf> {
    let gm7_path = gm7.join(format!("hstracker-corpus/carddefs/{build}/CardDefs.xml"));
    let rel = format!("downloaded-frameworks/cards/{build}/CardDefs.xml");
    let mut out = vec![gm7_path, repo.join(&rel)];
    if let Some(main) = main_repo_root(repo) {
        let p = main.join(&rel);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// 唯一联网路径：从 hsdata 拉 `CardDefs.xml`（只连 github.com）。
fn fetch_xml(build: u32, dest: &Path) -> Result<(), Failure> {
    let url = format!("https://github.com/HearthSim/hsdata/raw/{build}/CardDefs.xml");
    let dir = dest
        .parent()
        .ok_or_else(|| Failure::Usage(format!("{} 没有上级目录", dest.display())))?;
    std::fs::create_dir_all(dir)
        .map_err(|e| Failure::Usage(format!("建不了 {}：{e}", dir.display())))?;
    let partial = dest.with_extension("xml.partial");
    let mut cmd = Command::new("curl");
    cmd.args([
        "-fL",
        "--retry",
        "3",
        "--retry-delay",
        "2",
        "--connect-timeout",
        "20",
    ]);
    // github.com 是唯一要走代理的主机；只在本机代理确实在线时使用（同旧版 Xcode 下载阶段）。
    let proxy_up = std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], 7890)),
        std::time::Duration::from_millis(300),
    )
    .is_ok();
    if proxy_up {
        cmd.args(["--proxy", "http://127.0.0.1:7890"]);
    }
    cmd.arg("-o").arg(&partial).arg(&url);
    eprintln!(
        "sync-cards --fetch：下载 {url}{}",
        if proxy_up {
            "（经 127.0.0.1:7890）"
        } else {
            ""
        }
    );
    let status = cmd
        .status()
        .map_err(|e| Failure::Usage(format!("运行 curl 失败：{e}")))?;
    if !status.success() {
        let _ = std::fs::remove_file(&partial);
        return Err(Failure::Usage(format!("下载失败（curl {status}）：{url}")));
    }
    std::fs::rename(&partial, dest)
        .map_err(|e| Failure::Usage(format!("重命名 {} 失败：{e}", partial.display())))?;
    Ok(())
}

/// 第一级硬门：全部 zhCN / enUS 卡名必须已是 NFC（运行期直接 `str::cmp` 排序）。
fn check_nfc(entities: &[xml::RawEntity], cardname_tag: i32) -> Result<(usize, usize), String> {
    let mut bad = Vec::new();
    let mut zh = std::collections::HashSet::new();
    let mut en = std::collections::HashSet::new();
    for e in entities {
        for slot in e.locs.iter().filter(|s| s.tag_id == cardname_tag) {
            for (lang, v, set) in [("zhCN", &slot.zh, &mut zh), ("enUS", &slot.en, &mut en)] {
                if let Some(v) = v {
                    if !is_nfc(v) {
                        bad.push(format!("{} {lang} {v:?}", e.card_id));
                    }
                    set.insert(v.as_str());
                }
            }
        }
    }
    if bad.is_empty() {
        Ok((zh.len(), en.len()))
    } else {
        let shown: Vec<_> = bad.iter().take(20).cloned().collect();
        Err(format!(
            "卡名 NFC 硬门失败：{} 个卡名不是 NFC（运行期按 str::cmp 排序要求 NFC）：\n  {}",
            bad.len(),
            shown.join("\n  ")
        ))
    }
}

struct Outputs {
    files: Vec<(PathBuf, Vec<u8>)>,
    build: u32,
    card_count: usize,
    collectible: usize,
    bin_size: usize,
    bin_sha256: String,
    names: (usize, usize),
    pools: rules_toml::PoolCheck,
}

/// 仓库里 L1 静态卡池与盘点的相对路径。
const STATIC_POOLS_TOML: &str = "rules/static_pools.toml";
const INVENTORY_TOML: &str = "rules/inventory.toml";

/// 解析、校验并烘焙 L1 静态卡池：源卡 / 关联卡 id 按旧版 `cardsById`（同 id 后者覆盖）换成 `CardIdx`。
fn bake_static_pools(
    pools_text: &str,
    inventory_text: &str,
    cards: &[cards::Card],
) -> Result<(Vec<bin::BakedPool>, rules_toml::PoolCheck), String> {
    let mut last_by_id: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    for (i, c) in cards.iter().enumerate() {
        last_by_id.insert(&c.card_id, i as u32);
    }
    let l1 = rules_toml::inventory_layer_cards(inventory_text, "L1")
        .map_err(|e| format!("{INVENTORY_TOML}：{e}"))?;
    let list = |errs: Vec<String>| {
        format!(
            "{STATIC_POOLS_TOML} 校验失败（{} 条）：\n  {}",
            errs.len(),
            errs.join("\n  ")
        )
    };
    let decls = rules_toml::parse_static_pools(pools_text).map_err(list)?;
    let check = rules_toml::check_static_pools(&decls, &l1, &|id| last_by_id.contains_key(id))
        .map_err(list)?;
    let baked = decls
        .iter()
        .map(|d| bin::BakedPool {
            source: last_by_id[d.source.as_str()],
            flags: match d.lookup {
                rules_toml::Lookup::Any => 0,
                rules_toml::Lookup::By => format::POOL_LOOKUP_BY,
            },
            targets: d.targets.iter().map(|t| last_by_id[t.as_str()]).collect(),
        })
        .collect();
    Ok((baked, check))
}

fn lock_toml(
    build: u32,
    card_count: usize,
    bin: &[u8],
    bin_sha256: &str,
    inputs: &[(&str, &str, String)],
) -> String {
    let mut s = String::from(
        "# 由 `scripts/build-rust.sh xtask sync-cards` 生成，勿手改。\n\
         # hs-carddb-data/build.rs 用 bin_sha256 校验 data/CardDefs.bin（gitignored）；\n\
         # `xtask sync-cards --check` 校验本文件、.bin 与 hs-carddb/src/generated/ 是否新鲜。\n",
    );
    s.push_str(&format!(
        "build = {build}\ncard_count = {card_count}\nbin_size = {}\nbin_sha256 = \"{bin_sha256}\"\n\n[inputs]\n",
        bin.len()
    ));
    for (key, desc, sha) in inputs {
        s.push_str(&format!("# {desc}\n{key} = \"{sha}\"\n"));
    }
    s
}

fn generate(opts: &Options) -> Result<Outputs, Failure> {
    let repo = repo_root();
    let gm7 = gm7_root();
    let plist_path = gm7.join("Applications/Hearthstone/Hearthstone.app/Contents/Info.plist");
    let global_path = gm7.join("Applications/Hearthstone/Strings/zhCN/GLOBAL.txt");

    let plist = read(&plist_path)?;
    let build = parse_build(&String::from_utf8_lossy(&plist)).map_err(Failure::Usage)?;

    let xml_path = match &opts.xml {
        Some(p) => p.clone(),
        None => {
            let candidates = xml_candidates(&repo, &gm7, build);
            match candidates.iter().find(|p| p.is_file()) {
                Some(p) => p.clone(),
                None if opts.fetch => {
                    fetch_xml(build, &candidates[0])?;
                    candidates[0].clone()
                }
                None => {
                    let list: Vec<String> =
                        candidates.iter().map(|p| p.display().to_string()).collect();
                    return Err(Failure::Usage(format!(
                        "找不到 build {build} 的 CardDefs.xml（查过：{}）。\n联网下载请加 --fetch：scripts/build-rust.sh xtask sync-cards --fetch",
                        list.join("、")
                    )));
                }
            }
        }
    };
    if opts.fetch && opts.xml.is_none() {
        eprintln!("sync-cards：使用 {}", xml_path.display());
    }

    let xml_bytes = read(&xml_path)?;
    let global_text = read_text(&global_path)?;
    let mut swift_sources = Vec::new();
    let mut swift_concat = Vec::new();
    for rel in swift::SOURCE_FILES {
        let bytes = read(&repo.join(rel))?;
        swift_concat.extend_from_slice(&bytes);
        swift_sources.push(
            String::from_utf8(bytes).map_err(|_| Failure::Data(format!("{rel} 不是 UTF-8")))?,
        );
    }

    let mut log_enum_sources = Vec::new();
    let mut log_enum_concat = Vec::new();
    for (rel, _) in swift::LOG_ENUM_FILES {
        let bytes = read(&repo.join(rel))?;
        log_enum_concat.extend_from_slice(&bytes);
        log_enum_sources.push(
            String::from_utf8(bytes).map_err(|_| Failure::Data(format!("{rel} 不是 UTF-8")))?,
        );
    }

    let enums = swift::SwiftEnums::parse(&swift_sources)?;
    let log_enums = swift::parse_log_enums(&log_enum_sources)?;
    let interp = cards::Interpreter::new(&enums)?;
    let xml_text = std::str::from_utf8(&xml_bytes)
        .map_err(|_| Failure::Data(format!("{} 不是合法 UTF-8", xml_path.display())))?;
    let entities = xml::parse(xml_text)?;
    let cardname = i32::try_from(enums.game_tag.value_of("cardname")?)
        .map_err(|_| Failure::Data("cardname 标签号越界".into()))?;
    let names = check_nfc(&entities, cardname)?;

    let mut cards_out = Vec::with_capacity(entities.len());
    for e in &entities {
        if let Some(c) = interp.interpret(e)? {
            cards_out.push(c);
        }
    }
    let terms = parse_terms(&global_text)?;
    let pools_text = read_text(&repo.join(STATIC_POOLS_TOML))?;
    let inventory_text = read_text(&repo.join(INVENTORY_TOML))?;
    let (baked_pools, pool_check) = bake_static_pools(&pools_text, &inventory_text, &cards_out)?;
    let bin_bytes = bin::encode(build, &cards_out, &terms, &baked_pools)?;
    let bin_sha = sha256::hex_digest(&bin_bytes);

    let xml_desc = match xml_path.strip_prefix(&repo) {
        Ok(rel) => rel.display().to_string(),
        Err(_) => format!("downloaded-frameworks/cards/{build}/CardDefs.xml"),
    };
    let inputs = [
        (
            "card_defs_xml_sha256",
            xml_desc,
            sha256::hex_digest(&xml_bytes),
        ),
        (
            "global_txt_sha256",
            "<GM7>/Applications/Hearthstone/Strings/zhCN/GLOBAL.txt".to_owned(),
            sha256::hex_digest(global_text.as_bytes()),
        ),
        (
            "info_plist_sha256",
            "<GM7>/Applications/Hearthstone/Hearthstone.app/Contents/Info.plist".to_owned(),
            sha256::hex_digest(&plist),
        ),
        (
            "swift_enums_sha256",
            "HSTracker/Logging/Enums/*.swift（8 个文件按固定顺序拼接）".to_owned(),
            sha256::hex_digest(&swift_concat),
        ),
        (
            "static_pools_sha256",
            format!("{STATIC_POOLS_TOML}（L1 静态卡池，T3-02）"),
            sha256::hex_digest(pools_text.as_bytes()),
        ),
        (
            "log_enums_sha256",
            "HSTracker/Logging/Enums/{Zone,Step,PlayState,Mulligan,State,TagClass}.swift（按此顺序拼接，生成 hs-model 日志枚举）".to_owned(),
            sha256::hex_digest(&log_enum_concat),
        ),
    ];
    let inputs: Vec<(&str, &str, String)> = inputs
        .iter()
        .map(|(k, d, s)| (*k, d.as_str(), s.clone()))
        .collect();
    let lock = lock_toml(build, cards_out.len(), &bin_bytes, &bin_sha, &inputs);

    let enums_rs = codegen::enums_rs(&enums, interp.mechanic_table())?;
    let cards_rs = codegen::cards_rs(&cards_out)?;
    let mod_rs = codegen::mod_rs(build, cards_out.len(), &bin_sha);
    let log_enums_rs = codegen::log_enums_rs(&log_enums)?;

    let (bin_path, lock_path, gen_dir, model_gen_dir) = match &opts.out_dir {
        Some(d) => (
            d.join("CardDefs.bin"),
            d.join("carddb.lock.toml"),
            d.join("generated"),
            d.join("hs-model-generated"),
        ),
        None => {
            let core = repo.join("core");
            (
                core.join("hs-carddb-data/data/CardDefs.bin"),
                core.join("hs-carddb-data/carddb.lock.toml"),
                core.join("hs-carddb/src/generated"),
                core.join("hs-model/src/generated"),
            )
        }
    };
    let collectible = cards_out.iter().filter(|c| c.collectible).count();
    let bin_size = bin_bytes.len();
    Ok(Outputs {
        files: vec![
            (bin_path, bin_bytes),
            (lock_path, lock.into_bytes()),
            (gen_dir.join("mod.rs"), mod_rs.into_bytes()),
            (gen_dir.join("enums.rs"), enums_rs.into_bytes()),
            (gen_dir.join("cards.rs"), cards_rs.into_bytes()),
            (
                model_gen_dir.join("log_enums.rs"),
                log_enums_rs.into_bytes(),
            ),
        ],
        build,
        card_count: cards_out.len(),
        collectible,
        bin_size,
        bin_sha256: bin_sha,
        names,
        pools: pool_check,
    })
}

fn run_inner(args: &[String]) -> Result<(), Failure> {
    let opts = parse_options(args)?;
    let started = Instant::now();
    let out = generate(&opts)?;
    let elapsed = started.elapsed();
    let summary = format!(
        "build {}，卡牌 {} 张（可收藏 {}），唯一卡名 zhCN {} / enUS {}（全部 NFC），\
         L1 静态卡池源卡 {} 张 = 盘点 L1 卡 {} 张（关联卡槽位 {} 个），CardDefs.bin {} 字节 sha256 {}，耗时 {:.2} s",
        out.build,
        out.card_count,
        out.collectible,
        out.names.0,
        out.names.1,
        out.pools.sources,
        out.pools.inventory_l1,
        out.pools.targets,
        out.bin_size,
        out.bin_sha256,
        elapsed.as_secs_f64()
    );
    if opts.check {
        let mut stale = Vec::new();
        for (path, bytes) in &out.files {
            match std::fs::read(path) {
                Ok(disk) if disk == *bytes => {}
                Ok(_) => stale.push(format!("{}（内容过期）", path.display())),
                Err(_) => stale.push(format!("{}（缺失）", path.display())),
            }
        }
        if stale.is_empty() {
            println!("sync-cards --check：全部新鲜。{summary}");
            return Ok(());
        }
        return Err(Failure::Data(format!(
            "sync-cards --check：以下文件与当前输入不一致，请先跑 scripts/build-rust.sh xtask sync-cards：\n  {}",
            stale.join("\n  ")
        )));
    }
    let mut written = 0;
    for (path, bytes) in &out.files {
        if std::fs::read(path).is_ok_and(|disk| disk == *bytes) {
            continue;
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| Failure::Data(format!("建不了 {}：{e}", dir.display())))?;
        }
        let tmp = path.with_extension("tmp-sync-cards");
        std::fs::write(&tmp, bytes)
            .and_then(|()| std::fs::rename(&tmp, path))
            .map_err(|e| Failure::Data(format!("写不了 {}：{e}", path.display())))?;
        written += 1;
    }
    println!("sync-cards：{summary}；写入 {written} 个文件（其余内容未变）。");
    Ok(())
}

/// 子命令入口。
pub(crate) fn run(args: &[String]) -> ExitCode {
    match run_inner(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(msg)) => {
            eprintln!("xtask sync-cards：{msg}");
            ExitCode::from(2)
        }
        Err(Failure::Data(msg)) => {
            eprintln!("xtask sync-cards：{msg}");
            ExitCode::FAILURE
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
    fn options() {
        assert_eq!(parse_options(&[]).unwrap(), Options::default());
        let o = parse_options(&args(&["--check", "--xml", "a.xml", "--out-dir", "d"])).unwrap();
        assert!(o.check && !o.fetch);
        assert_eq!(o.xml.as_deref(), Some(Path::new("a.xml")));
        assert_eq!(o.out_dir.as_deref(), Some(Path::new("d")));
        assert!(matches!(
            parse_options(&args(&["--check", "--fetch"])),
            Err(Failure::Usage(_))
        ));
        assert!(matches!(
            parse_options(&args(&["--bogus"])),
            Err(Failure::Usage(_))
        ));
        assert!(matches!(
            parse_options(&args(&["--xml"])),
            Err(Failure::Usage(_))
        ));
    }

    #[test]
    fn build_and_terms() {
        let plist = "<dict>\n\t<key>CFBundleVersion</key>\n\t<string>37.2.258741</string>\n</dict>";
        assert_eq!(parse_build(plist).unwrap(), 258741);
        assert!(parse_build("<dict/>").is_err());
        let terms = parse_terms(
            "TAG\tTEXT\tCOMMENT\r\nGLOBAL_CLASS_MAGE\t法师\t\r\nGLOBAL_AADC_X\t隐私\t\r\nGLOBAL_CARD_SET_BE\t黑暗帝国的统治\t\r\n",
        )
        .unwrap();
        assert_eq!(
            terms,
            vec![
                ("GLOBAL_CARD_SET_BE".to_owned(), "黑暗帝国的统治".to_owned()),
                ("GLOBAL_CLASS_MAGE".to_owned(), "法师".to_owned()),
            ]
        );
        assert!(parse_terms("GLOBAL_CLASS_A\tx\nGLOBAL_CLASS_A\ty\n").is_err());
    }

    /// 卡名 NFC 硬门：组合字符序列（NFD）必须被拒。
    #[test]
    fn nfc_gate_rejects_decomposed_names() {
        let ok = xml::parse(
            "<CardDefs><Entity CardID=\"A\" ID=\"1\"><Tag enumID=\"185\" type=\"LocString\"><enUS>Caf\u{e9}</enUS><zhCN>咖啡</zhCN></Tag></Entity></CardDefs>",
        )
        .unwrap();
        assert_eq!(check_nfc(&ok, 185).unwrap(), (1, 1));
        let bad = xml::parse(
            "<CardDefs><Entity CardID=\"B\" ID=\"2\"><Tag enumID=\"185\" type=\"LocString\"><enUS>Cafe\u{301}</enUS></Tag></Entity></CardDefs>",
        )
        .unwrap();
        let err = check_nfc(&bad, 185).unwrap_err();
        assert!(err.contains("NFC") && err.contains("B enUS"), "{err}");
    }

    #[test]
    fn xml_candidates_prefers_gm7_as_fetch_destination() {
        let list = xml_candidates(Path::new("/tmp/repo"), Path::new("/Volumes/GM7"), 258741);
        assert_eq!(
            list[0],
            PathBuf::from("/Volumes/GM7/hstracker-corpus/carddefs/258741/CardDefs.xml")
        );
        assert_eq!(
            list[1],
            PathBuf::from("/tmp/repo/downloaded-frameworks/cards/258741/CardDefs.xml")
        );
    }
}
