//! T3-02 L1 静态卡池 `rules/static_pools.toml` 的校验。
//!
//! - 快档：真实的 `static_pools.toml` + `inventory.toml` 过第一级护栏 ①②与一致性检查（B1 打印两个数），
//!   烘焙进 `CardDefs.bin` 的表与 toml 逐条相同；在真实文件上删一张 L1 卡、重复注册、写错卡 id 都失败（B2）。
//! - 全量档：与旧版 Swift 源码逐条对照（类名、文件、取卡方式、关联卡顺序与重复），防止手抄走样。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use hs_carddb::PoolLookup;
use hs_rules::rules_toml::{self, Lookup, PoolDecl};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("core/hs-rules 的上两级是仓库根")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("读 {rel}：{e}"))
}

fn exists(id: &str) -> bool {
    hs_carddb::db().by_card_id(id).is_some()
}

fn real_l1() -> BTreeMap<String, String> {
    rules_toml::inventory_layer_cards(&read("rules/inventory.toml"), "L1").expect("盘点可解析")
}

fn check(text: &str) -> Result<rules_toml::PoolCheck, Vec<String>> {
    let pools = rules_toml::parse_static_pools(text)?;
    rules_toml::check_static_pools(&pools, &real_l1(), &exists)
}

fn expect_err(text: &str, needle: &str) {
    let errs = check(text).expect_err("应当失败");
    assert!(
        errs.iter().any(|e| e.contains(needle)),
        "错误里应有 {needle:?}：{errs:?}"
    );
}

/// B1：源卡数 = 盘点 L1 卡数；且烘焙表与 toml 一致。
#[test]
fn real_pools_match_inventory_and_baked_table() {
    let text = read("rules/static_pools.toml");
    let sum =
        check(&text).unwrap_or_else(|e| panic!("static_pools.toml 校验失败：\n{}", e.join("\n")));
    eprintln!(
        "static_pools：源卡 {} 张，盘点 L1 卡 {} 张，关联卡槽位 {} 个",
        sum.sources, sum.inventory_l1, sum.targets
    );
    assert_eq!(sum.sources, sum.inventory_l1);
    assert!(sum.sources > 0);

    let db = hs_carddb::db();
    let decls = rules_toml::parse_static_pools(&text).unwrap();
    assert_eq!(
        db.static_pools().count(),
        decls.len(),
        "烘焙表条数与 toml 不同，重跑 sync-cards"
    );
    for d in &decls {
        let src = db.by_card_id(&d.source).unwrap();
        let pool = db
            .static_pool(src)
            .unwrap_or_else(|| panic!("{} 没烘焙进 CardDefs.bin", d.source));
        let want = match d.lookup {
            Lookup::Any => PoolLookup::Any,
            Lookup::By => PoolLookup::By,
        };
        assert_eq!(pool.lookup(), want, "{}", d.source);
        let baked: Vec<&str> = pool
            .targets()
            .map(|t| db.card(t).card_id().as_str())
            .collect();
        assert_eq!(baked, d.targets, "{} 的关联卡", d.source);
    }
}

/// B2（真实文件）：删掉一张 L1 卡。
#[test]
fn deleting_a_real_l1_pool_fails() {
    let text = read("rules/static_pools.toml");
    let start = text
        .find("[[pool]]\nsource = \"CAP_805\"")
        .expect("灵质泥浆那一条");
    let end = text[start + 1..]
        .find("[[pool]]")
        .map_or(text.len(), |i| i + start + 1);
    let cut = format!("{}{}", &text[..start], &text[end..]);
    expect_err(&cut, "盘点 L1 卡 CAP_805");
}

/// B2（真实文件）：同一源卡重复注册。
#[test]
fn duplicating_a_real_pool_fails() {
    let text = read("rules/static_pools.toml");
    let dup = format!(
        "{text}\n[[pool]]\nsource = \"CAP_805\"\nclass = \"X\"\nfile = \"x.swift\"\nlookup = \"any\"\ntargets = [\"CAP_805t\"]\n"
    );
    expect_err(&dup, "源卡 CAP_805 重复注册");
}

/// B2（真实文件）：源卡 / 关联卡不存在。
#[test]
fn unknown_real_ids_fail() {
    let text = read("rules/static_pools.toml");
    expect_err(
        &text.replacen(
            "targets = [\"CAP_805t\"]",
            "targets = [\"CAP_805t_NOPE\"]",
            1,
        ),
        "关联卡 CAP_805t_NOPE 不在卡库里",
    );
    expect_err(
        &text.replacen("source = \"CAP_805\"", "source = \"CAP_805_NOPE\"", 1),
        "源卡 CAP_805_NOPE 不在卡库里",
    );
}

// ---- 全量档：与 Swift 源码对照 ----

/// `CardIds.<ext>.<struct>.<name>` → CardId。
fn swift_card_ids(repo: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let dir = repo.join("HSTracker/Logging/CardIds");
    for entry in std::fs::read_dir(&dir).expect("读 CardIds 目录") {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "swift") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let (mut ext, mut st) = (None::<String>, None::<String>);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("extension CardIds.") {
                ext = rest.split(' ').next().map(str::to_owned);
            } else if let Some(rest) = line.strip_prefix("    struct ") {
                st = rest.split(' ').next().map(str::to_owned);
            } else if let Some(rest) = line.trim_start().strip_prefix("static let ") {
                let (Some(e), Some(s)) = (&ext, &st) else {
                    continue;
                };
                let Some((name, value)) = rest.split_once('=') else {
                    continue;
                };
                let name = name.split(':').next().unwrap().trim();
                let value = value.trim().trim_end_matches(';');
                if let Some(v) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                    out.insert(format!("{e}.{s}.{name}"), v.to_owned());
                }
            }
        }
    }
    out
}

struct SwiftClass {
    file: String,
    bases: Vec<String>,
    card_id: Option<String>,
    /// `(lookup, CardIds 表达式)`
    lookups: Vec<(Lookup, String)>,
    /// `trialOptions` 这种静态数组里的 `CardIds.x.y.z`
    statics: Vec<String>,
    maps_any: bool,
}

fn ident_end(s: &str) -> usize {
    s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .unwrap_or(s.len())
}

fn parse_classes(file: &str, src: &str, out: &mut BTreeMap<String, SwiftClass>) {
    let mut at = 0;
    while let Some(i) = src[at..].find("class ") {
        let start = at + i;
        at = start + 6;
        let prev_ok = start == 0 || src[..start].ends_with(['\n', ' ']);
        let rest = &src[at..];
        let name_len = ident_end(rest);
        let Some(brace) = rest.find('{') else { break };
        if !prev_ok || name_len == 0 || rest[..brace].contains('\n') {
            continue;
        }
        let name = rest[..name_len].to_owned();
        let bases = rest[name_len..brace]
            .trim()
            .strip_prefix(':')
            .map(|b| b.split(',').map(|x| x.trim().to_owned()).collect())
            .unwrap_or_default();
        let body_start = at + brace + 1;
        let mut depth = 1;
        let mut end = body_start;
        for (k, c) in src[body_start..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                end = body_start + k;
                break;
            }
        }
        let body = &src[body_start..end];
        let card_id = body.find("func getCardId() -> String {").map(|p| {
            let s = body[p + 28..].trim_start();
            let s = s.strip_prefix("return ").unwrap_or(s);
            s[..ident_end(s)].to_owned()
        });
        let mut lookups = Vec::new();
        for (pat, l) in [
            ("Cards.any(byId: ", Lookup::Any),
            ("Cards.by(cardId: ", Lookup::By),
        ] {
            let mut p = 0;
            while let Some(k) = body[p..].find(pat) {
                let s = &body[p + k + pat.len()..];
                lookups.push((p + k, l, s[..ident_end(s)].to_owned()));
                p += k + pat.len();
            }
        }
        lookups.sort_by_key(|x| x.0);
        // 只认 `: [String] = [ … ]` 静态数组里的元素（`getCardId` 里单独成行的那个不算）
        const ARRAY: &str = ": [String] = [";
        let array = body.find(ARRAY).map_or("", |p| {
            let s = &body[p + ARRAY.len()..];
            &s[..s.find(']').unwrap_or(s.len())]
        });
        let statics = array
            .lines()
            .map(|l| l.trim().trim_end_matches(','))
            .filter(|l| l.starts_with("CardIds.") && ident_end(l) == l.len())
            .map(str::to_owned)
            .collect();
        out.insert(
            name,
            SwiftClass {
                file: file.to_owned(),
                bases,
                card_id,
                lookups: lookups
                    .into_iter()
                    .filter(|(_, _, e)| e.starts_with("CardIds."))
                    .map(|(_, l, e)| (l, e))
                    .collect(),
                statics,
                maps_any: body.contains("Cards.any(byId: $0)"),
            },
        );
        at = end;
    }
}

/// 照旧版源码推出每张 L1 卡的静态卡池。
fn derive_from_swift(repo: &Path) -> Vec<PoolDecl> {
    let ids = swift_card_ids(repo);
    let resolve = |e: &str| -> String {
        let key = e
            .strip_prefix("CardIds.")
            .unwrap_or_else(|| panic!("不是 CardIds 表达式：{e}"));
        ids.get(key)
            .unwrap_or_else(|| panic!("CardIds 里找不到 {e}"))
            .clone()
    };
    // L1 层的全部文件（含 kind = "base" 的基类，它们没有 card_ids）
    let files: Vec<String> = rules_toml::parse(&read("rules/inventory.toml"))
        .unwrap()
        .iter()
        .filter(|t| t.header == "rule" && t.str("layer") == Ok("L1"))
        .map(|t| t.str("file").unwrap().to_owned())
        .collect();
    let mut classes = BTreeMap::new();
    for f in &files {
        parse_classes(
            f,
            &std::fs::read_to_string(repo.join(f)).unwrap(),
            &mut classes,
        );
    }
    let mut out = Vec::new();
    for (name, c) in &classes {
        let Some(cid) = c.card_id.as_deref().filter(|s| s.starts_with("CardIds.")) else {
            continue; // 基类（`fatalError` 或没有 getCardId）
        };
        let mut k = c;
        while k.lookups.is_empty() && k.statics.is_empty() {
            let base = k
                .bases
                .iter()
                .find_map(|b| classes.get(b))
                .unwrap_or_else(|| panic!("{name}：自己和基类都没有关联卡"));
            k = base;
        }
        let (lookup, targets) = if k.lookups.is_empty() {
            assert!(k.maps_any, "{name}：静态数组应以 Cards.any(byId: $0) 取卡");
            (Lookup::Any, k.statics.iter().map(|e| resolve(e)).collect())
        } else {
            let lookup = k.lookups[0].0;
            assert!(
                k.lookups.iter().all(|x| x.0 == lookup),
                "{name}：取卡方式不统一"
            );
            (lookup, k.lookups.iter().map(|(_, e)| resolve(e)).collect())
        };
        out.push(PoolDecl {
            line: 0,
            source: resolve(cid),
            class: name.clone(),
            file: c.file.clone(),
            lookup,
            targets,
        });
    }
    out
}

#[test]
#[ignore = "全量档：读旧版 Swift 源码逐条对照（scripts/test.sh 第 3 步）"]
fn static_pools_match_swift_sources() {
    let repo = repo_root();
    let mut want = derive_from_swift(&repo);
    let mut have = rules_toml::parse_static_pools(&read("rules/static_pools.toml")).unwrap();
    for p in &mut have {
        p.line = 0;
    }
    want.sort_by(|a, b| a.source.cmp(&b.source));
    have.sort_by(|a, b| a.source.cmp(&b.source));
    let diff: Vec<String> = want
        .iter()
        .filter(|w| !have.contains(w))
        .map(|w| format!("Swift：{w:?}"))
        .chain(
            have.iter()
                .filter(|h| !want.contains(h))
                .map(|h| format!("toml：{h:?}")),
        )
        .collect();
    assert!(
        diff.is_empty(),
        "static_pools.toml 与 Swift 源码不符：\n{}",
        diff.join("\n")
    );
    eprintln!(
        "static_pools 与 Swift 源码逐条一致：{} 张源卡，{} 个关联卡槽位",
        have.len(),
        have.iter().map(|p| p.targets.len()).sum::<usize>()
    );
}
