//! `hs-proto` Rust 侧验收（T2-08 §5 通过标准 4、5）：Golden 用例往返、面板 generation 不变量、
//! 畸形输入零 panic，以及真引擎视图 → 快照帧 → 解码的整链路。

#[path = "../examples/proto_golden/cases.rs"]
mod cases;

use hs_proto::wire::*;
use hs_proto::{
    Decode, Encode, FrameView, PANEL_COUNT, PanelId, ProtoError, SCHEMA_HASH, SnapshotBuilder,
};

fn assert_round_trip<T: Decode + Encode + PartialEq + std::fmt::Debug>(v: &T) {
    let b = v.to_bytes();
    assert_eq!(&T::from_bytes(&b).unwrap(), v);
    assert_eq!(T::from_bytes(&b).unwrap().to_bytes(), b);
}

#[test]
fn golden_values_round_trip_in_rust() {
    assert_round_trip(&cases::rich_panels().player_tracker);
    assert_round_trip(&cases::rich_panels().opponent_hand);
    for (_, v) in cases::swift_input_events() {
        assert_round_trip(&v);
    }
    for (_, v) in cases::swift_cold_requests() {
        assert_round_trip(&v);
    }
    for (_, v) in cases::swift_engine_configs() {
        assert_round_trip(&v);
    }
    for c in cases::rust_cases() {
        if c.kind == "frame" {
            let f = FrameView::parse(&c.bytes).unwrap();
            assert_eq!(f.entries.len(), PANEL_COUNT);
            let panels = f.decode_all().unwrap();
            let mut b = SnapshotBuilder::new();
            // 单独发布一次只会得到 generation 全为 1 的帧；面板内容必须一致。
            let again = b.publish(&panels).to_vec();
            assert_eq!(
                FrameView::parse(&again).unwrap().decode_all().unwrap(),
                panels
            );
        }
    }
}

fn generations(frame: &[u8]) -> Vec<(PanelId, u64)> {
    FrameView::parse(frame)
        .unwrap()
        .entries
        .iter()
        .map(|e| (e.id, e.generation))
        .collect()
}

/// 通过标准 4：只改 opponentHand 时只有它的 generation 与帧 version `+1`；无变化帧什么都不涨。
#[test]
fn generation_only_moves_for_changed_panels() {
    let mut b = SnapshotBuilder::new();
    assert_eq!(b.version(), 0);
    let f1 = b.publish(&cases::rich_panels()).to_vec();
    assert_eq!(b.version(), 1);
    assert!(generations(&f1).iter().all(|(_, g)| *g == 1));

    let f2 = b.publish(&cases::rich_panels_v2()).to_vec();
    assert_eq!(b.version(), 2);
    assert_eq!(FrameView::parse(&f2).unwrap().version, 2);
    for (id, g) in generations(&f2) {
        let want = if id == PanelId::OpponentHand { 2 } else { 1 };
        assert_eq!(g, want, "{id:?}");
    }

    // 完全无变化：帧字节、version、generation 都不动。
    let f3 = b.publish(&cases::rich_panels_v2()).to_vec();
    assert_eq!(f3, f2);
    assert_eq!(b.version(), 2);

    // 改回 v1：opponentHand 再 +1（generation 只增不回退），其余仍为 1。
    let f4 = b.publish(&cases::rich_panels()).to_vec();
    assert_eq!(b.version(), 3);
    assert_eq!(b.generation(PanelId::OpponentHand), 3);
    assert_eq!(b.generation(PanelId::PlayerTracker), 1);
    assert_ne!(f4, f1, "版本号不同，帧字节不同");

    // 前端按 generation 跳过：只解码 opponentHand。
    let mut panels = SnapshotPanels::default();
    let mut seen = [0u64; PANEL_COUNT];
    let all = FrameView::parse(&f1)
        .unwrap()
        .apply_changed(&mut panels, &mut seen)
        .unwrap();
    assert_eq!(all.len(), PANEL_COUNT);
    let changed = FrameView::parse(&f2)
        .unwrap()
        .apply_changed(&mut panels, &mut seen)
        .unwrap();
    assert_eq!(changed, vec![PanelId::OpponentHand]);
    assert_eq!(panels, cases::rich_panels_v2());
    let none = FrameView::parse(&f3)
        .unwrap()
        .apply_changed(&mut panels, &mut seen)
        .unwrap();
    assert!(none.is_empty());
}

/// 帧头字节布局（与 blueprint §3.4、Swift `encodeSnapshotFrame` 对齐）。
#[test]
fn frame_header_layout() {
    let mut b = SnapshotBuilder::new();
    let f = b.publish(&SnapshotPanels::default()).to_vec();
    assert_eq!(&f[0..4], b"HSNP");
    assert_eq!(
        u64::from_le_bytes(f[4..12].try_into().unwrap()),
        SCHEMA_HASH
    );
    assert_eq!(u64::from_le_bytes(f[12..20].try_into().unwrap()), 1);
    assert_eq!(
        usize::from(u16::from_le_bytes(f[20..22].try_into().unwrap())),
        PANEL_COUNT
    );
    let view = FrameView::parse(&f).unwrap();
    let mut expect_offset = 22 + 18 * PANEL_COUNT;
    for (e, id) in view.entries.iter().zip(PanelId::ALL) {
        assert_eq!(e.id, id);
        assert_eq!(e.offset, expect_offset);
        expect_offset += e.len;
    }
    assert_eq!(expect_offset, f.len());
}

fn rich_frame() -> Vec<u8> {
    SnapshotBuilder::new()
        .publish(&cases::rich_panels())
        .to_vec()
}

fn put_u32(f: &mut [u8], at: usize, v: u32) {
    f[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// 通过标准 5：各类畸形输入只返回 `Err(ProtoError)`。
#[test]
fn malformed_frames_are_rejected() {
    let good = rich_frame();
    let entry = |i: usize| 22 + 18 * i;

    // 截断到任意长度：要么帧头就失败，要么目录里有面板越界。
    for cut in 0..good.len() {
        assert!(
            FrameView::parse(&good[..cut]).is_err(),
            "截断到 {cut} 字节应失败"
        );
    }

    let mut f = good.clone();
    f[0] = b'X';
    assert!(matches!(FrameView::parse(&f), Err(ProtoError::BadMagic(_))));

    let mut f = good.clone();
    f[4] ^= 1;
    assert!(matches!(
        FrameView::parse(&f),
        Err(ProtoError::SchemaMismatch { .. })
    ));

    // 面板 offset 越界 / 落进目录里 / len 越界 / offset+len 溢出。
    for (field_at, v) in [
        (10, u32::MAX),
        (10, 0),
        (14, u32::MAX),
        (14, good.len() as u32),
    ] {
        let mut f = good.clone();
        put_u32(&mut f, entry(1) + field_at, v);
        assert!(
            matches!(
                FrameView::parse(&f),
                Err(ProtoError::PanelOutOfBounds { panel_id: 2 })
            ),
            "字段偏移 {field_at} = {v}"
        );
    }

    // 未知 / 重复面板 id。
    let mut f = good.clone();
    f[entry(0)..entry(0) + 2].copy_from_slice(&999u16.to_le_bytes());
    assert_eq!(
        FrameView::parse(&f).unwrap_err(),
        ProtoError::UnknownPanel(999)
    );
    let mut f = good.clone();
    f[entry(1)..entry(1) + 2].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(
        FrameView::parse(&f).unwrap_err(),
        ProtoError::DuplicatePanel(1)
    );

    // panel_count 远大于实际目录。
    let mut f = good.clone();
    f[20..22].copy_from_slice(&u16::MAX.to_le_bytes());
    assert!(matches!(
        FrameView::parse(&f),
        Err(ProtoError::Truncated { .. })
    ));

    // 载荷被截短：帧头合法（缩小 len），但面板解码失败；panels 不被部分改写。
    let mut f = good.clone();
    let view = FrameView::parse(&good).unwrap();
    let pt = view.entries[0];
    put_u32(&mut f, entry(0) + 14, (pt.len - 1) as u32);
    let mut panels = SnapshotPanels::default();
    let mut seen = [0; PANEL_COUNT];
    assert!(
        FrameView::parse(&f)
            .unwrap()
            .apply_changed(&mut panels, &mut seen)
            .is_err()
    );
    assert_eq!(panels, SnapshotPanels::default());
    assert_eq!(seen, [0; PANEL_COUNT]);
}

#[test]
fn malformed_values_are_rejected() {
    // 非法 enum tag。
    assert_eq!(
        CardRef::from_bytes(&[9]),
        Err(ProtoError::InvalidTag {
            ty: "CardRef",
            tag: 9
        })
    );
    assert!(matches!(
        InputEvent::from_bytes(&[200]),
        Err(ProtoError::InvalidTag { .. })
    ));
    // 非法 bool：TrackerCounts 的 has_coin。
    let mut b = TrackerCounts::default().to_bytes();
    b[16] = 2;
    assert_eq!(
        TrackerCounts::from_bytes(&b),
        Err(ProtoError::InvalidBool(2))
    );
    // 超大 Vec 长度前缀（OpponentHandPanel.cards）。
    assert!(matches!(
        OpponentHandPanel::from_bytes(&[0xff, 0xff, 0xff, 0x7f]),
        Err(ProtoError::LengthTooLarge { .. })
    ));
    // 非法 UTF-8。
    assert_eq!(
        CardRef::from_bytes(&[3, 1, 0, 0, 0, 0xc0]),
        Err(ProtoError::InvalidUtf8)
    );
    // 多余字节。
    assert_eq!(
        CardRef::from_bytes(&[0, 0]),
        Err(ProtoError::TrailingBytes(1))
    );
}

/// 确定性伪随机字节扰动：只要不 panic 就行（结果是 Ok 还是 Err 都可以）。
#[test]
fn byte_flips_never_panic() {
    let good = rich_frame();
    let inputs: Vec<Vec<u8>> = cases::swift_input_events()
        .iter()
        .map(|(_, v)| v.to_bytes())
        .collect();
    let mut x: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for _ in 0..20_000 {
        let mut f = good.clone();
        for _ in 0..1 + next() % 4 {
            let i = (next() as usize) % f.len();
            f[i] = next() as u8;
        }
        if let Ok(view) = FrameView::parse(&f) {
            let _ = view.decode_all();
        }
        let src = &inputs[(next() as usize) % inputs.len()];
        let mut b = src.clone();
        let i = (next() as usize) % b.len();
        b[i] = next() as u8;
        let _ = InputEvent::from_bytes(&b);
        let _ = InputEvent::from_bytes(&b[..(next() as usize) % (b.len() + 1)]);
    }
}

mod engine {
    //! 真引擎视图 → 快照帧 → 解码。

    use super::*;
    use hs_engine::{Engine, InputEvent as EngineInput, views};
    use hs_log::{SessionClock, TimelineLine, lex_power};

    fn panels(st: &hs_engine::GameState) -> SnapshotPanels {
        SnapshotPanels {
            player_tracker: (&views::player_tracker(st)).into(),
            opponent_tracker: (&views::opponent_tracker(st)).into(),
            opponent_hand: views::opponent_hand(st).as_slice().into(),
            session_state: (&views::session(st)).into(),
            ..SnapshotPanels::default()
        }
    }

    /// 仓库 fixture 整局：每个块外采样点建帧、解码，内容与引擎视图一致；面板没变的帧不涨 version。
    #[test]
    fn fixture_game_frames_decode_to_engine_views() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../HSTrackerTests/Fixtures/ZoneReplay/2026-09-14-standard.log"
        );
        let text = std::fs::read(path).expect("fixture");
        let clock = SessionClock::without_start();
        let lines: Vec<_> = lex_power(&text, &clock)
            .map(|r| TimelineLine::Power(r.expect("词法")))
            .collect();
        let mut engine = Engine::new();
        engine.step(EngineInput::Reset);
        let mut builder = SnapshotBuilder::new();
        let mut decoded = SnapshotPanels::default();
        let mut seen = [0; PANEL_COUNT];
        let (mut frames, mut unchanged, mut non_empty_hand) = (0, 0, 0);
        let mut started = false;
        for l in &lines {
            // 无 LoadingScreen.log：首条块外 BLOCK_START 前合成开局（同对账驱动的生命周期时序）。
            if !started && matches!(l, TimelineLine::Power(p) if p.content.contains("BLOCK_START"))
            {
                started = true;
                engine.step(EngineInput::SyntheticGameStart {
                    baseline: hs_model::Mode::Tournament,
                    time: l.time(),
                });
            }
            let out = engine.step(EngineInput::Line(l));
            if out.in_block_after {
                continue;
            }
            engine.step(EngineInput::DrainDeferred);
            let p = panels(engine.state());
            let before = builder.version();
            let frame = builder.publish(&p).to_vec();
            frames += 1;
            if builder.version() == before {
                unchanged += 1;
            }
            FrameView::parse(&frame)
                .unwrap()
                .apply_changed(&mut decoded, &mut seen)
                .unwrap();
            assert_eq!(decoded, p);
            if !p.opponent_hand.cards.is_empty() {
                non_empty_hand += 1;
            }
        }
        assert!(frames > 100, "采样点太少：{frames}");
        assert!(unchanged > 0, "应有内容不变、version 不涨的帧");
        assert!(unchanged < frames);
        assert!(non_empty_hand > 0, "对手手牌面板一直为空");
    }
}
