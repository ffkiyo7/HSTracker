//! 卡名 NFC 硬门：往 `CardDefs.xml` 副本里塞一个非 NFC 卡名，`xtask sync-cards` 必须报错退出。
//!
//! NFC 检查要用 Unicode 规范化表，`unicode-normalization` 只许出现在 xtask，所以这里不链接它，
//! 而是用当前 cargo 跑一次真正的 `xtask sync-cards --xml <副本> --out-dir <临时目录>`。
//! 对照组：未改动的副本必须成功，且产出的 `.bin` 与内嵌卡库逐字节相同（顺带验证确定性）。
//! 找不到本地 `CardDefs.xml` 时 skip 并警告。

mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run_sync_cards(xml: &Path, out_dir: &Path) -> Output {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| env!("CARGO").into());
    Command::new(cargo)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
        .args([
            "run",
            "--offline",
            "--locked",
            "-q",
            "-p",
            "xtask",
            "--",
            "sync-cards",
        ])
        .arg("--xml")
        .arg(xml)
        .arg("--out-dir")
        .arg(out_dir)
        .output()
        .expect("启动 cargo run -p xtask")
}

/// 临时目录：放在 cargo 给集成测试的 `CARGO_TARGET_TMPDIR`（在 `CARGO_TARGET_DIR` 下，即 GM7），
/// 不用 `std::env::temp_dir()`（不经 build-rust.sh 时会落到内置盘 `/var/folders`）。
/// Drop 时删除，断言失败 panic 展开时同样会清理。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("hs-carddb-nfc-gate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("建临时目录");
        Self(d)
    }

    fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "全量档：端到端真跑两遍 sync-cards（含 70 MB XML 副本），由 scripts/test.sh 执行"]
fn sync_cards_rejects_non_nfc_card_name() {
    let build = hs_carddb::db().build();
    let Some(src) = support::find_card_defs_xml(build) else {
        support::warn_skip("找不到本地 CardDefs.xml，NFC 硬门测试未运行");
        return;
    };
    let xml = std::fs::read_to_string(&src).expect("读 CardDefs.xml");
    let dir = TempDir::new();
    eprintln!("NFC 硬门测试临时目录：{}", dir.0.display());

    // 对照组：原样副本必须通过，.bin 与内嵌卡库逐字节一致
    let good = dir.join("CardDefs.good.xml");
    std::fs::write(&good, &xml).unwrap();
    let out = run_sync_cards(&good, &dir.join("good"));
    assert!(
        out.status.success(),
        "原样副本 sync-cards 失败：{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bin = std::fs::read(dir.join("good/CardDefs.bin")).unwrap();
    assert!(
        bin == hs_carddb_data::CARD_DEFS,
        "同一输入重跑 sync-cards 产出的 .bin 不一致"
    );

    // 实验组：把第一张卡的 zhCN 卡名换成组合字符序列（e + U+0301，NFD）
    let name_tag = xml.find("enumID=\"185\"").expect("找不到 CARDNAME");
    let open = xml[name_tag..].find("<zhCN>").unwrap() + name_tag + "<zhCN>".len();
    let close = xml[open..].find("</zhCN>").unwrap() + open;
    let entity = xml[..name_tag].rfind("CardID=\"").unwrap() + "CardID=\"".len();
    let card_id = &xml[entity..entity + xml[entity..].find('"').unwrap()];
    let bad_xml = format!("{}测试Cafe\u{301}{}", &xml[..open], &xml[close..]);
    let bad = dir.join("CardDefs.bad.xml");
    std::fs::write(&bad, bad_xml).unwrap();
    let out = run_sync_cards(&bad, &dir.join("bad"));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(1),
        "非 NFC 卡名应以 1 退出，stderr：{stderr}"
    );
    assert!(
        stderr.contains("NFC 硬门失败") && stderr.contains(&format!("{card_id} zhCN")),
        "错误信息应点名 {card_id}：{stderr}"
    );
    assert!(!dir.join("bad").exists(), "硬门失败时不应写任何文件");
}
