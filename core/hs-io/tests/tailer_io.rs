//! T2-09 §5 通过标准 1、2：临时目录集成测试（半行、截断、inode 替换、目录轮转、log.config、
//! 通知延迟、仅轮询路径），以及分批续读与整文件词法 / 归并逐行一致。
//!
//! 临时文件一律放 `CARGO_TARGET_TMPDIR`（GM7 上的 target 目录），不写内置盘。

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hs_io::{
    FileTailer, LogsWatcher, Notifications, SessionLine, SessionTailer, WatchConfig, WatchEvent,
    check_log_config, game_net_log_present, suggested_log_config,
};
use hs_log::{SessionClock, TimelineLine, lex_loading_screen, lex_power, merge_timeline};
use hs_model::SourceFile;

/// 每个测试一个独立目录，Drop 时删除。
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let p = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("hs-io-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn append(path: &Path, bytes: &[u8]) {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    f.write_all(bytes).unwrap();
}

fn lines_of(r: &hs_io::TailRead) -> Vec<(u32, String)> {
    r.lines()
        .map(|(n, l)| (n, String::from_utf8(l.to_vec()).unwrap()))
        .collect()
}

const L1: &str = "D 10:00:00.0000001 GameState.DebugPrintPower() - CREATE_GAME";
const L2: &str = "D 10:00:00.0000002 GameState.DebugPrintPower() -     GameEntity EntityID=1";

#[test]
fn half_line_written_in_three_pieces_yields_one_line_only_at_newline() {
    let t = TempDir::new("half");
    let p = t.0.join("Power.log");
    let mut tail = FileTailer::new(&p);
    // 文件还不存在：空批，不报错
    let r = tail.poll().unwrap();
    assert!(r.bytes.is_empty() && !r.reset && r.first_line_no == 1);

    let (a, rest) = L1.split_at(10);
    let (b, c) = rest.split_at(20);
    append(&p, a.as_bytes());
    assert!(tail.poll().unwrap().bytes.is_empty());
    append(&p, b.as_bytes());
    assert!(tail.poll().unwrap().bytes.is_empty());
    assert_eq!(tail.partial_len(), 30);
    append(&p, format!("{c}\r\n").as_bytes());
    let r = tail.poll().unwrap();
    assert_eq!(lines_of(&r), vec![(1, L1.to_owned())]);
    assert_eq!(tail.partial_len(), 0);
    // 两行一次到达，第二行只写一半
    append(&p, format!("{L2}\n{}", &L1[..5]).as_bytes());
    let r = tail.poll().unwrap();
    assert_eq!(lines_of(&r), vec![(2, L2.to_owned())]);
    assert_eq!(tail.line_no(), 2);
    assert_eq!(tail.partial_len(), 5);
    // 没有新字节：空批
    let r = tail.poll().unwrap();
    assert!(r.bytes.is_empty() && r.first_line_no == 3);
}

#[test]
fn truncation_resets_offset_and_rereads() {
    let t = TempDir::new("trunc");
    let p = t.0.join("LoadingScreen.log");
    append(&p, format!("{L1}\n{L2}\n").as_bytes());
    let mut tail = FileTailer::new(&p);
    assert_eq!(tail.poll().unwrap().line_count(), 2);
    let ino = tail.inode();
    // 同一 inode 截断为 0 再写一行半
    let f = OpenOptions::new().write(true).open(&p).unwrap();
    f.set_len(0).unwrap();
    drop(f);
    append(&p, format!("{L2}\nxx").as_bytes());
    let r = tail.poll().unwrap();
    assert!(r.reset);
    assert_eq!(tail.inode(), ino);
    assert_eq!(lines_of(&r), vec![(1, L2.to_owned())]);
    assert_eq!(tail.partial_len(), 2);
    // 截断时半行缓冲也清掉
    let f = OpenOptions::new().write(true).open(&p).unwrap();
    f.set_len(1).unwrap();
    drop(f);
    let r = tail.poll().unwrap();
    assert!(r.reset && r.bytes.is_empty());
    assert_eq!(tail.partial_len(), 1);
    assert_eq!(tail.line_no(), 0);
}

#[test]
fn atomic_replace_switches_to_new_inode_and_restarts_line_numbers() {
    let t = TempDir::new("replace");
    let p = t.0.join("Decks.log");
    append(&p, format!("{L1}\n{L2}\n{L1}\n").as_bytes());
    let mut tail = FileTailer::new(&p);
    assert_eq!(tail.poll().unwrap().line_count(), 3);
    let old_ino = tail.inode().unwrap();
    // 写临时文件再 rename 过去（比原文件更长，长度判断看不出来，只能靠 inode）
    let tmp = t.0.join("Decks.log.tmp");
    let mut body = String::new();
    for _ in 0..5 {
        body.push_str(L2);
        body.push('\n');
    }
    fs::write(&tmp, &body).unwrap();
    fs::rename(&tmp, &p).unwrap();
    let r = tail.poll().unwrap();
    assert!(r.reset);
    assert_ne!(tail.inode().unwrap(), old_ino);
    assert_eq!(r.first_line_no, 1);
    assert_eq!(r.line_count(), 5);
    // 删掉：保持原状、不报错；重建后按新 inode 从头读
    fs::remove_file(&p).unwrap();
    let r = tail.poll().unwrap();
    assert!(!r.reset && r.bytes.is_empty());
    append(&p, format!("{L1}\n").as_bytes());
    let r = tail.poll().unwrap();
    assert!(r.reset);
    assert_eq!(lines_of(&r), vec![(1, L1.to_owned())]);
}

fn session_name(day: u32, hms: &str) -> String {
    format!("Hearthstone_2026_12_{day:02}_{hms}")
}

fn collect_events(w: &mut LogsWatcher) -> Vec<WatchEvent> {
    w.poll().unwrap()
}

fn line_texts(ev: &[WatchEvent]) -> Vec<(SourceFile, u32)> {
    let mut out = Vec::new();
    for e in ev {
        if let WatchEvent::Lines(b) = e {
            let (lines, errs) = b.merged();
            assert!(errs.is_empty());
            out.extend(lines.iter().map(|l| (l.at().source, l.at().line_no)));
        }
    }
    out
}

#[test]
fn newer_session_dir_rotates_all_trackers() {
    let t = TempDir::new("rotate");
    let logs = t.0.join("Logs");
    fs::create_dir_all(&logs).unwrap();
    // 旧会话（早于启动时刻 - 5 秒）不选；合法的较新会话被选中
    let stale = logs.join(session_name(5, "19_00_00"));
    fs::create_dir_all(&stale).unwrap();
    append(&stale.join("Power.log"), format!("{L1}\n").as_bytes());
    let launch = hs_io::LocalStamp::from_session_dir_name(&session_name(5, "19_45_40"));
    let mut w = LogsWatcher::new(WatchConfig {
        logs_dir: logs.clone(),
        launch,
        notifications: Notifications::PollingOnly,
    });
    assert!(collect_events(&mut w).is_empty());
    assert!(w.current_session().is_none());

    // 启动前 1 秒建的目录在 5 秒容差内
    let s1 = logs.join(session_name(5, "19_45_39"));
    fs::create_dir_all(&s1).unwrap();
    append(&s1.join("Power.log"), format!("{L1}\n{L2}\n").as_bytes());
    append(&s1.join("GameNetLogger.log"), b"I 10:00:00.0000003 GameMgr.ChangeFindGameState() - state: CLIENT_STARTED, previous state: INVALID\n");
    // 不是目录、名字不合法的都忽略
    fs::write(logs.join(session_name(9, "00_00_00")), b"").unwrap();
    fs::create_dir_all(logs.join("Hearthstone_9999")).unwrap();
    let ev = collect_events(&mut w);
    assert!(
        matches!(&ev[0], WatchEvent::SessionStarted { name, .. } if *name == session_name(5, "19_45_39"))
    );
    assert_eq!(
        line_texts(&ev),
        vec![
            (SourceFile::Power, 1),
            (SourceFile::Power, 2),
            (SourceFile::GameNet, 1)
        ]
    );

    // 旧会话还有尾巴没读，新会话出现：先读完旧的，再切到新的，行号从头开始
    append(&s1.join("Power.log"), format!("{L1}\n").as_bytes());
    let s2 = logs.join(session_name(6, "01_02_03"));
    fs::create_dir_all(&s2).unwrap();
    append(&s2.join("Power.log"), format!("{L2}\n").as_bytes());
    let ev = collect_events(&mut w);
    assert_eq!(ev.len(), 3, "{ev:?}");
    assert!(matches!(&ev[0], WatchEvent::Lines(_)));
    assert!(
        matches!(&ev[1], WatchEvent::SessionStarted { name, .. } if *name == session_name(6, "01_02_03"))
    );
    let ls = line_texts(&ev);
    assert_eq!(ls, vec![(SourceFile::Power, 3), (SourceFile::Power, 1)]);
    assert_eq!(w.current_session().unwrap().dir(), s2.as_path());
    let clock = w.current_session().unwrap().clock();
    assert_eq!(clock.session_start_secs, Some(3600 + 2 * 60 + 3));
    assert!(collect_events(&mut w).is_empty());
}

#[test]
fn log_config_three_diagnoses() {
    let t = TempDir::new("logcfg");
    let p = t.0.join("log.config");
    // 正常
    fs::write(&p, suggested_log_config(None)).unwrap();
    let s = check_log_config(&p).unwrap();
    assert!(s.is_ok() && s.file_exists, "{s:?}");
    // Verbose=false
    let text = fs::read_to_string(&p)
        .unwrap()
        .replace("Verbose=true", "Verbose=false");
    fs::write(&p, &text).unwrap();
    let s = check_log_config(&p).unwrap();
    assert!(!s.is_ok() && s.power_not_verbose());
    // 缺节
    fs::write(&p, "[Power]\nVerbose=true\n[Decks]\n").unwrap();
    let s = check_log_config(&p).unwrap();
    assert!(!s.is_ok() && !s.power_not_verbose());
    assert_eq!(s.sections[1].name, "LoadingScreen");
    assert_eq!(s.sections[1].issues, vec![hs_io::SectionIssue::Missing]);
    // 文件不存在
    fs::remove_file(&p).unwrap();
    let s = check_log_config(&p).unwrap();
    assert!(!s.file_exists && !s.is_ok());
    // GameNetLogger.log 只查存在
    assert!(!game_net_log_present(&t.0));
    File::create(t.0.join("GameNetLogger.log")).unwrap();
    assert!(game_net_log_present(&t.0));
}

/// 在 `w` 上循环 `wait_and_poll()` 直到读到 `want` 行或超时，返回耗时。
fn time_until_lines(w: &mut LogsWatcher, want: usize, limit: Duration) -> Option<Duration> {
    let t0 = Instant::now();
    let mut got = 0;
    while t0.elapsed() < limit {
        let ev = w.wait_and_poll().unwrap();
        got += line_texts(&ev).len();
        if got >= want {
            return Some(t0.elapsed());
        }
    }
    None
}

fn started_session(name: &str, notifications: Notifications) -> (TempDir, PathBuf, LogsWatcher) {
    let t = TempDir::new(name);
    let logs = t.0.join("Logs");
    let s = logs.join(session_name(5, "19_45_39"));
    fs::create_dir_all(&s).unwrap();
    let power = s.join("Power.log");
    append(&power, format!("{L1}\n").as_bytes());
    let mut w = LogsWatcher::new(WatchConfig {
        logs_dir: logs,
        launch: None,
        notifications,
    });
    assert_eq!(line_texts(&w.poll().unwrap()).len(), 1);
    (t, power, w)
}

/// 标准 1：仅轮询路径也能在 300 ms 内收齐新行（快档 1 次，全量档 10 次）。
#[test]
fn polling_only_path_collects_new_lines_within_300ms() {
    polling_only_rounds(1);
}

#[test]
#[ignore = "全量档：仅轮询路径 10 次"]
fn polling_only_path_ten_rounds() {
    polling_only_rounds(10);
}

fn polling_only_rounds(rounds: usize) {
    let (_t, power, mut w) = started_session("pollonly", Notifications::PollingOnly);
    assert!(!w.notifications_active());
    let mut worst = Duration::ZERO;
    for _ in 0..rounds {
        append(&power, format!("{L2}\n").as_bytes());
        let d = time_until_lines(&mut w, 1, Duration::from_secs(2)).expect("2 秒内没读到");
        worst = worst.max(d);
    }
    eprintln!("仅轮询：{rounds} 次最坏 {worst:?}");
    assert!(worst <= Duration::from_millis(300), "最坏 {worst:?}");
}

/// 标准 1：kqueue 通知延迟（追加 → 读到新行）p99 ≤ 50 ms；同时覆盖文件被替换后重挂监听、
/// 会话开始后才创建的文件也能被通知到。
#[test]
fn kqueue_notification_latency_p99_within_50ms() {
    let (t, power, mut w) = started_session("kqueue", Notifications::Kqueue);
    assert!(w.notifications_active(), "{:?}", w.notify_error());
    let mut lat = Vec::new();
    for i in 0..40 {
        if i == 20 {
            // 换 inode：重挂监听后通知照常
            let tmp = power.with_extension("tmp");
            fs::write(&tmp, format!("{L1}\n")).unwrap();
            fs::rename(&tmp, &power).unwrap();
            assert!(time_until_lines(&mut w, 1, Duration::from_secs(2)).is_some());
        }
        std::thread::sleep(Duration::from_millis(3));
        let t0 = Instant::now();
        append(&power, format!("{L2}\n").as_bytes());
        let ev = loop {
            w.wait(Duration::from_secs(1));
            let ev = w.poll().unwrap();
            if !line_texts(&ev).is_empty() || t0.elapsed() > Duration::from_secs(1) {
                break ev;
            }
        };
        assert_eq!(line_texts(&ev).len(), 1);
        lat.push(t0.elapsed());
    }
    // 会话开始后才出现的文件
    let decks = power.with_file_name("Decks.log");
    let t0 = Instant::now();
    append(&decks, b"I 10:00:00.0000003 Finding Game With Deck:\n");
    let d = time_until_lines(&mut w, 1, Duration::from_secs(2)).unwrap();
    assert!(
        d < Duration::from_millis(300),
        "新文件 {d:?}（{:?}）",
        t0.elapsed()
    );
    lat.sort();
    let p99 = lat[(lat.len() * 99).div_ceil(100) - 1];
    eprintln!(
        "kqueue：n={} p50={:?} p99={p99:?} max={:?}",
        lat.len(),
        lat[lat.len() / 2],
        lat[lat.len() - 1]
    );
    assert!(p99 <= Duration::from_millis(50), "p99 {p99:?}");
    drop(t);
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../HSTrackerTests/Fixtures/LoadingScreenEquivalence")
        .join(name)
}

/// 确定性的「随机」切块：把文件按变长块（含切在行中间）追加，每块后轮询一次。
fn feed_in_chunks(
    src: &[u8],
    dst: &Path,
    tail: &mut SessionTailer,
    max_chunk: usize,
) -> Vec<hs_io::SessionBatch> {
    let mut batches = Vec::new();
    let mut pos = 0usize;
    let mut seed = 0x9e37_79b9_u32;
    while pos < src.len() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let n = 1 + (seed as usize % max_chunk);
        let end = (pos + n).min(src.len());
        append(dst, &src[pos..end]);
        pos = end;
        batches.push(tail.poll().unwrap());
    }
    batches
}

/// 分批续读（含切在行中间、`\r\n`）与整文件词法逐行一致：行号、时间、内容、事件全等；
/// 整份一次读完的批内归并与 `hs_log::merge_timeline` 一致。
#[test]
fn chunked_tailing_matches_whole_file_lexing_and_merge() {
    let power_src = fs::read(fixture("2026-12-05-practice-Power.log")).unwrap();
    let ls_src = fs::read(fixture("2026-12-05-practice-LoadingScreen.log")).unwrap();
    let clock = SessionClock::without_start();

    let t = TempDir::new("chunked");
    // 目录名不合法 → 与 fixture 一样没有会话开始时刻
    let dir = t.0.join("fixture-session");
    fs::create_dir_all(&dir).unwrap();
    let mut tail = SessionTailer::new(&dir);
    assert_eq!(tail.clock(), clock);
    let batches = feed_in_chunks(&power_src, &dir.join("Power.log"), &mut tail, 9000);
    let mut got = Vec::new();
    for b in &batches {
        let (lines, errs) = b.merged();
        assert!(errs.is_empty());
        for l in lines {
            let SessionLine::Power(p) = l else {
                panic!("只有 Power")
            };
            got.push((p.at, p.time, p.content.to_owned(), format!("{:?}", p.event)));
        }
    }
    // 整文件词法：去掉末尾没有 `\n` 的残行（跟踪器不产出它）
    let complete = &power_src[..power_src
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1)];
    let want: Vec<_> = lex_power(complete, &clock)
        .map(Result::unwrap)
        .map(|p| (p.at, p.time, p.content.to_owned(), format!("{:?}", p.event)))
        .collect();
    assert!(want.len() > 1000);
    assert_eq!(got.len(), want.len());
    assert!(got == want, "分批续读与整文件词法不一致");

    // 一次读完两份：批内归并 = merge_timeline
    let dir2 = t.0.join("fixture-session-2");
    fs::create_dir_all(&dir2).unwrap();
    fs::write(dir2.join("Power.log"), &power_src).unwrap();
    fs::write(dir2.join("LoadingScreen.log"), &ls_src).unwrap();
    let mut tail2 = SessionTailer::new(&dir2);
    let batch = tail2.poll().unwrap();
    let (merged, errs) = batch.merged();
    assert!(errs.is_empty());
    let complete_ls = &ls_src[..ls_src
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1)];
    let p: Vec<_> = lex_power(complete, &clock).map(Result::unwrap).collect();
    let l: Vec<_> = lex_loading_screen(complete_ls, &clock)
        .map(Result::unwrap)
        .collect();
    let want: Vec<TimelineLine<'_>> = merge_timeline(p, l).collect();
    let got: Vec<TimelineLine<'_>> = merged.iter().filter_map(SessionLine::as_timeline).collect();
    assert!(
        want.iter()
            .any(|l| matches!(l, TimelineLine::LoadingScreen(_)))
    );
    assert_eq!(got, want);
}

fn gm7_raw_sessions() -> Vec<PathBuf> {
    let root = std::env::var_os("HSTRACKER_GM7_ROOT")
        .map_or_else(|| PathBuf::from("/Volumes/GM7"), PathBuf::from);
    let raw = root.join("hstracker-corpus/raw");
    let mut dirs: Vec<PathBuf> = fs::read_dir(&raw)
        .unwrap_or_else(|e| panic!("全量档要求 GM7 在线：读不到 {}：{e}", raw.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty());
    dirs
}

/// 全量档：GM7 全部会话的 4 份日志按变长块（切在行中间）追加进同名临时会话目录，分批续读的
/// 每行（行号、跨日时间、内容）与整文件词法完全一致；两个跨午夜会话的跨日计数也在其中。
#[test]
#[ignore = "全量档：读 GM7 全部会话"]
fn gm7_sessions_chunked_tailing_matches_whole_file_lexing() {
    use hs_log::{lex_decks, lex_game_net};
    let t = TempDir::new("gm7-chunked");
    let mut total = 0usize;
    for src_dir in gm7_raw_sessions() {
        let name = src_dir.file_name().unwrap().to_owned();
        let dir = t.0.join(&name);
        fs::create_dir_all(&dir).unwrap();
        let (_, clock) = SessionClock::from_session_dir(name.to_str().unwrap()).unwrap();
        let mut tail = SessionTailer::new(&dir);
        assert_eq!(tail.clock(), clock);
        for source in hs_io::TRACKED_FILES {
            let Ok(src) = fs::read(src_dir.join(source.file_name())) else {
                continue;
            };
            let batches = feed_in_chunks(&src, &dir.join(source.file_name()), &mut tail, 400_000);
            let merged: Vec<_> = batches.iter().map(hs_io::SessionBatch::merged).collect();
            let mut got: Vec<SessionLine<'_>> = Vec::new();
            for (lines, errs) in &merged {
                assert!(errs.is_empty());
                got.extend(lines.iter().copied());
            }
            assert!(got.iter().all(|l| l.at().source == source));
            let complete = &src[..src.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1)];
            let want: Vec<SessionLine<'_>> = match source {
                SourceFile::Power => lex_power(complete, &clock)
                    .map(|l| SessionLine::Power(l.unwrap()))
                    .collect(),
                SourceFile::LoadingScreen => lex_loading_screen(complete, &clock)
                    .map(|l| SessionLine::LoadingScreen(l.unwrap()))
                    .collect(),
                SourceFile::Decks => lex_decks(complete, &clock)
                    .map(|l| SessionLine::Decks(l.unwrap()))
                    .collect(),
                SourceFile::GameNet => lex_game_net(complete, &clock)
                    .map(|l| SessionLine::GameNet(l.unwrap()))
                    .collect(),
            };
            assert_eq!(got.len(), want.len(), "{name:?} {source:?}");
            assert!(
                got == want,
                "{name:?} {source:?} 分批续读与整文件词法不一致"
            );
            total += got.len();
        }
    }
    eprintln!("GM7 分批续读：{total} 行一致");
}
