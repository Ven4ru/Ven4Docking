//! Module «Монитор» (1.4): channel messages, touches (shares → pixels, hold frames, shortest tap) on a fake injector,
//! `adb track-devices` parsing and the cable ↔ phone probe, `vdd_settings.xml` editing, encoder helpers, and the HTTP
//! side (panel state, start/stop/probe, editor API) with fake session steps.

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tower::ServiceExt;
use ven4docking_agent::config::{new_token, Config, Paths};
use ven4docking_agent::metrics::media::RecordActions;
use ven4docking_agent::monitor::adb::{self, Dev, Devices};
use ven4docking_agent::monitor::encode::{ensure_params, is_key, nal_types, Params};
use ven4docking_agent::monitor::proto::{self, PhoneMsg, TouchKind};
use ven4docking_agent::monitor::session::{Hello, Steps, Stop};
use ven4docking_agent::monitor::touch::{to_pixel, Area, Contact, Injector, Phase, Touch, HOLD_EVERY, MIN_TAP};
use ven4docking_agent::monitor::vdisplay::{self, Rect};
use ven4docking_agent::monitor::{self, reason_for, MonitorCfg, ModuleInfo, StepsFactory};
use ven4docking_agent::state::AppState;

// ---------- channels ----------

#[test]
fn video_messages() {
    let h = proto::header(1600, 720);
    let (t, d, used) = proto::parse_message(&h).unwrap();
    assert_eq!((t, used), (proto::T_HEADER, h.len()));
    let v: Value = serde_json::from_slice(d).unwrap();
    assert_eq!(v, json!({"v": 1, "codec": "h264", "w": 1600, "h": 720}));

    let f = proto::frame(0x0102030405060708, &[0, 0, 0, 1, 0x65, 0xaa]).unwrap();
    assert_eq!(f[0], proto::T_FRAME);
    assert_eq!(&f[1..5], &14u32.to_be_bytes());
    assert_eq!(&f[5..13], &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(&f[13..], &[0, 0, 0, 1, 0x65, 0xaa]);
    let (t, d, _) = proto::parse_message(&f).unwrap();
    assert_eq!(t, proto::T_FRAME);
    assert_eq!(d.len(), 14);

    let l = proto::locked(true);
    let (t, d, _) = proto::parse_message(&l).unwrap();
    assert_eq!(t, proto::T_STATE);
    assert_eq!(serde_json::from_slice::<Value>(d).unwrap(), json!({"locked": true}));

    // over 2 MB: not sent (the channel breaks)
    assert!(proto::frame(0, &vec![0u8; proto::MAX_FRAME]).is_none());
    assert!(proto::frame(0, &vec![0u8; proto::MAX_FRAME - 8]).is_some());
    // incomplete
    assert!(proto::parse_message(&f[..10]).is_none());
}

#[test]
fn control_lines() {
    assert_eq!(proto::parse_line("hello 1600 720 320"), Some(PhoneMsg::Hello { w: 1600, h: 720, dpi: 320 }));
    assert_eq!(proto::parse_line("hello 0 720 320"), None);
    // a 3K tablet is fine; a giant size (broken or foreign line) never reaches the driver's settings
    assert_eq!(proto::parse_line("hello 3840 2400 280"), Some(PhoneMsg::Hello { w: 3840, h: 2400, dpi: 280 }));
    assert_eq!(proto::parse_line("hello 4096 4096 0"), Some(PhoneMsg::Hello { w: 4096, h: 4096, dpi: 0 }));
    assert_eq!(proto::parse_line("hello 16384 16384 320"), None);
    assert_eq!(proto::parse_line("hello 4097 720 320"), None);
    // 1.4.1: the key of the session in the 4th word; a 1.4.0 launcher has none
    let k = proto::SessionKey { phone: "0123456789abcdef0123456789abcdef".into(), agent: "fedcba9876543210fedcba9876543210".into() };
    let line = "hello 1600 720 320 0123456789abcdef0123456789abcdef";
    assert_eq!(proto::parse_line(line), Some(PhoneMsg::Hello { w: 1600, h: 720, dpi: 320 }), "an older agent still reads it");
    assert_eq!(proto::hello_proof(line), Some("0123456789abcdef0123456789abcdef"));
    assert!(k.phone_ok(proto::hello_proof(line).unwrap()));
    assert!(!k.phone_ok("ffffffffffffffffffffffffffffffff"));
    assert_eq!(proto::hello_proof("hello 1600 720 320"), None);
    assert_eq!(proto::hello_proof("hello 1600 720 320 short"), None);
    assert_eq!(proto::hello_proof("d 0 0.5 0.5 1"), None);
    assert_eq!(proto::video_proof("video 0123456789abcdef0123456789abcdef"), Some("0123456789abcdef0123456789abcdef"));
    assert_eq!(proto::video_proof("video"), None);
    assert_eq!(proto::auth(&k), "auth fedcba9876543210fedcba9876543210\n");
    assert_eq!(k.extra(), "0123456789abcdef0123456789abcdeffedcba9876543210fedcba9876543210");
    let fresh = proto::SessionKey::new();
    assert!(proto::is_hex(&fresh.extra(), 64));
    assert_ne!(fresh, proto::SessionKey::new(), "a new key every session");
    assert_eq!(
        proto::parse_line("d 3 0.25000 0.50000 1733650000123"),
        Some(PhoneMsg::Touch { kind: TouchKind::Down, id: 3, x: 0.25, y: 0.5, ms: 1733650000123 })
    );
    assert!(matches!(proto::parse_line("m 0 1 1 5"), Some(PhoneMsg::Touch { kind: TouchKind::Move, .. })));
    assert!(matches!(proto::parse_line("u 0 1 1"), Some(PhoneMsg::Touch { kind: TouchKind::Up, ms: 0, .. })));
    assert_eq!(proto::parse_line("d x 0.1 0.1 1"), None);
    assert_eq!(proto::parse_line("d 1 NaN 0.1 1"), None);
    assert_eq!(proto::parse_line("key"), Some(PhoneMsg::Key));
    assert_eq!(proto::parse_line("exit"), Some(PhoneMsg::Exit));
    assert_eq!(proto::parse_line("bogus 1"), None);
    assert_eq!(proto::bye("usb"), "bye usb\n");
    assert_eq!(proto::bye(""), "bye stop\n");
    assert_eq!(proto::debug_line(true), "debug 1\n");
    assert_eq!(proto::debug_line(false), "debug 0\n");

    let mut buf = b"hello 1600 720 320\nd 0 0.5 0.5 1\nm 0 0.6".to_vec();
    assert_eq!(proto::take_lines(&mut buf), vec!["hello 1600 720 320".to_string(), "d 0 0.5 0.5 1".to_string()]);
    assert_eq!(buf, b"m 0 0.6");
    buf.extend_from_slice(b" 0.6 2\r\n");
    assert_eq!(proto::take_lines(&mut buf), vec!["m 0 0.6 0.6 2".to_string()]);
    assert!(buf.is_empty());
}

#[test]
fn monitor_size_rounding() {
    // width down to a multiple of 8, height of 2; portrait numbers are turned to landscape
    assert_eq!(proto::monitor_size(1544, 720), (1544, 720));
    assert_eq!(proto::monitor_size(1551, 719), (1544, 718));
    assert_eq!(proto::monitor_size(720, 1600), (1600, 720));
    let (w, h) = proto::monitor_size(2399, 1079);
    assert_eq!((w % 8, h % 2), (0, 0));
}

// ---------- touches ----------

#[derive(Default, Clone)]
struct FakeInj(Arc<Mutex<Vec<Vec<Contact>>>>);

impl Injector for FakeInj {
    fn inject(&mut self, frame: &[Contact]) -> bool {
        self.0.lock().unwrap().push(frame.to_vec());
        true
    }
}

const AREA: Area = Area { x: 1920, y: 0, w: 1600, h: 720 };

#[test]
fn shares_to_pixels() {
    assert_eq!(to_pixel(AREA, 0.0, 0.0), (1920, 0));
    assert_eq!(to_pixel(AREA, 0.5, 0.5), (1920 + 800, 360));
    // the far edge stays inside the monitor; out-of-range shares are clamped
    assert_eq!(to_pixel(AREA, 1.0, 1.0), (1920 + 1599, 719));
    assert_eq!(to_pixel(AREA, -0.2, 1.7), (1920, 719));
    let a = Area { x: -1544, y: 100, w: 1544, h: 720 };
    assert_eq!(to_pixel(a, 0.25, 0.1), (-1544 + 386, 100 + 72));
}

#[test]
fn hold_frames_and_full_contact_set() {
    let inj = FakeInj::default();
    let log = inj.0.clone();
    let mut t = Touch::new(AREA, inj);
    let t0 = Instant::now();
    t.event(t0, TouchKind::Down, 0, 0.5, 0.5);
    assert_eq!(log.lock().unwrap().len(), 1);
    assert_eq!(log.lock().unwrap()[0][0].phase, Phase::Down);
    // no new frame before 16 ms
    t.tick(t0 + Duration::from_millis(5));
    assert_eq!(log.lock().unwrap().len(), 1);
    // a finger lying still: about 60 frames a second
    let mut now = t0;
    for _ in 0..60 {
        now += HOLD_EVERY;
        t.tick(now);
    }
    let n = log.lock().unwrap().len();
    assert!((55..=62).contains(&n), "{n} frames in ~1 s");
    assert!(log.lock().unwrap()[1..].iter().all(|f| f.len() == 1 && f[0].phase == Phase::Update));
    // a second finger: every frame carries both
    t.event(now, TouchKind::Down, 1, 0.1, 0.1);
    let last = log.lock().unwrap().last().unwrap().clone();
    assert_eq!(last.len(), 2);
    assert_eq!(last.iter().find(|c| c.id == 1).unwrap().phase, Phase::Down);
    assert_eq!(last.iter().find(|c| c.id == 0).unwrap().phase, Phase::Update);
    t.tick(now + HOLD_EVERY);
    assert_eq!(log.lock().unwrap().last().unwrap().len(), 2);
    // moves update the position
    t.event(now + HOLD_EVERY * 2, TouchKind::Move, 1, 0.2, 0.2);
    let c = log.lock().unwrap().last().unwrap().iter().find(|c| c.id == 1).copied().unwrap();
    assert_eq!((c.x, c.y), to_pixel(AREA, 0.2, 0.2));
    // lifting one keeps the other
    t.event(now + Duration::from_millis(200), TouchKind::Up, 1, 0.2, 0.2);
    let last = log.lock().unwrap().last().unwrap().clone();
    assert_eq!(last.iter().find(|c| c.id == 1).unwrap().phase, Phase::Up);
    assert_eq!(t.active(), 1);
    t.release_all(now + Duration::from_millis(300));
    assert_eq!(t.active(), 0);
    let n = log.lock().unwrap().len();
    t.tick(now + Duration::from_secs(1));
    assert_eq!(log.lock().unwrap().len(), n, "no frames without fingers");
}

#[test]
fn short_tap_is_stretched_to_40ms() {
    let inj = FakeInj::default();
    let log = inj.0.clone();
    let mut t = Touch::new(AREA, inj);
    let t0 = Instant::now();
    t.event(t0, TouchKind::Down, 0, 0.5, 0.5);
    t.event(t0 + Duration::from_millis(10), TouchKind::Up, 0, 0.5, 0.5);
    // not lifted yet
    assert!(log.lock().unwrap().iter().flatten().all(|c| c.phase != Phase::Up));
    assert_eq!(t.active(), 1);
    assert!(t.next_due(t0 + Duration::from_millis(10)).unwrap() <= Duration::from_millis(16));
    let mut now = t0 + Duration::from_millis(10);
    while now < t0 + MIN_TAP + Duration::from_millis(20) {
        now += Duration::from_millis(4);
        t.tick(now);
    }
    let frames = log.lock().unwrap().clone();
    let up_at = frames.iter().position(|f| f.iter().any(|c| c.phase == Phase::Up)).expect("lifted");
    assert_eq!(up_at, frames.len() - 1, "the lift is the last frame");
    assert!(frames.len() >= 3, "hold frames between down and up: {}", frames.len());
    assert_eq!(t.active(), 0);
    // a long press is lifted at once
    t.event(now, TouchKind::Down, 2, 0.1, 0.1);
    t.event(now + Duration::from_millis(500), TouchKind::Up, 2, 0.1, 0.1);
    assert_eq!(t.active(), 0);
}

#[test]
fn lost_up_and_paused() {
    let inj = FakeInj::default();
    let log = inj.0.clone();
    let mut t = Touch::new(AREA, inj);
    let t0 = Instant::now();
    t.event(t0, TouchKind::Down, 0, 0.5, 0.5);
    // the phone lost an «up»: a second «down» finishes the old contact first
    t.event(t0 + Duration::from_millis(100), TouchKind::Down, 0, 0.6, 0.6);
    let frames = log.lock().unwrap().clone();
    assert_eq!(frames[frames.len() - 2][0].phase, Phase::Up);
    assert_eq!(frames[frames.len() - 1][0].phase, Phase::Down);
    t.release_all(t0 + Duration::from_millis(200));
    // a move for an unknown finger does nothing
    let n = log.lock().unwrap().len();
    t.event(t0 + Duration::from_millis(300), TouchKind::Move, 7, 0.1, 0.1);
    assert_eq!(log.lock().unwrap().len(), n);
    // locked Windows: touches are dropped
    t.paused = true;
    t.event(t0 + Duration::from_millis(400), TouchKind::Down, 1, 0.1, 0.1);
    assert_eq!(t.active(), 0);
}

#[test]
fn a_moved_screen_lifts_fingers_and_takes_new_touches_there() {
    let inj = FakeInj::default();
    let log = inj.0.clone();
    let mut t = Touch::new(AREA, inj);
    let t0 = Instant::now();
    t.event(t0, TouchKind::Down, 0, 0.5, 0.5);
    let moved = Area { x: -1600, y: 200, ..AREA };
    // the same place: nothing happens
    t.move_to(t0 + Duration::from_millis(10), AREA);
    assert_eq!(t.active(), 1);
    t.move_to(t0 + Duration::from_millis(100), moved);
    assert_eq!(t.active(), 0, "the finger is lifted where it was");
    let up = log.lock().unwrap().last().unwrap()[0];
    assert_eq!((up.phase, up.x, up.y), (Phase::Up, 1920 + 800, 360));
    t.event(t0 + Duration::from_millis(200), TouchKind::Down, 1, 0.5, 0.5);
    let down = log.lock().unwrap().last().unwrap()[0];
    assert_eq!((down.x, down.y), to_pixel(moved, 0.5, 0.5));
}

#[test]
fn at_most_ten_fingers() {
    let mut t = Touch::new(AREA, FakeInj::default());
    let t0 = Instant::now();
    for i in 0..12 {
        t.event(t0, TouchKind::Down, i, 0.1, 0.1);
    }
    assert_eq!(t.active(), 10);
}

// ---------- adb ----------

#[test]
fn track_devices_parsing() {
    let mut buf = Vec::new();
    let body = "R58N12ABC\tdevice\nemulator-5554\tunauthorized\n";
    buf.extend_from_slice(format!("{:04x}{body}", body.len()).as_bytes());
    buf.extend_from_slice(b"0000");
    buf.extend_from_slice(b"001");
    let lists = adb::parse_track(&mut buf).unwrap();
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0], vec![Dev { serial: "R58N12ABC".into(), state: "device".into() }, Dev { serial: "emulator-5554".into(), state: "unauthorized".into() }]);
    assert!(lists[1].is_empty());
    assert_eq!(buf, b"001", "a partial length stays");
    buf.extend_from_slice(b"0X\tdevice\n");
    // "0010" + 16 bytes needed: not complete yet
    assert!(adb::parse_track(&mut buf).unwrap().is_empty());
    let mut bad = b"zzzzabc".to_vec();
    assert!(adb::parse_track(&mut bad).is_err());
    // `adb devices` output
    assert_eq!(adb::parse_list("List of devices attached\nabc\tdevice\n\n").len(), 1);
}

#[test]
fn probe_ties_cable_to_phone() {
    let d = Devices::default();
    let t0 = Instant::now();
    let due = d.update(&[Dev { serial: "S1".into(), state: "device".into() }, Dev { serial: "S2".into(), state: "unauthorized".into() }], t0);
    assert_eq!(due.len(), 1, "only a `device` gets a code");
    let (serial, nonce) = due[0].clone();
    assert_eq!(serial, "S1");
    assert!(adb::valid_nonce(&nonce));
    assert!(d.any_unauthorized());
    // the same list again: no second code while the first one lives
    assert!(d.update(&[Dev { serial: "S1".into(), state: "device".into() }], t0 + Duration::from_secs(1)).is_empty());
    // a wrong code, or the right one too late
    assert!(!d.answer("00000000000000000000000000000000", "p1", t0));
    assert!(!d.answer(&nonce, "p1", t0 + Duration::from_secs(11)));
    assert_eq!(d.serial_of("p1"), None);
    // retried after the pause, the fresh code works once
    let due = d.due_probes(t0 + adb::PROBE_RETRY + Duration::from_secs(1));
    assert_eq!(due.len(), 1);
    let n2 = due[0].1.clone();
    assert_ne!(n2, nonce);
    assert!(d.answer(&n2, "p1", t0 + adb::PROBE_RETRY + Duration::from_secs(2)));
    assert!(!d.answer(&n2, "p2", t0 + adb::PROBE_RETRY + Duration::from_secs(2)), "one use only");
    assert_eq!(d.serial_of("p1").as_deref(), Some("S1"));
    assert!(d.due_probes(t0 + Duration::from_secs(1000)).is_empty(), "a tied cable is not asked again");
    // the cable goes: the tie goes
    d.update(&[], t0 + Duration::from_secs(1001));
    assert_eq!(d.serial_of("p1"), None);
    // offline → device again: asked anew
    d.update(&[Dev { serial: "S1".into(), state: "offline".into() }], t0 + Duration::from_secs(1002));
    assert_eq!(d.update(&[Dev { serial: "S1".into(), state: "device".into() }], t0 + Duration::from_secs(1003)).len(), 1);
}

#[test]
fn a_cable_that_blinks_is_asked_again_at_once() {
    let d = Devices::default();
    let t0 = Instant::now();
    let dev = |state: &str| vec![Dev { serial: "S1".into(), state: state.into() }];
    // the first code is lost (the launcher was not up yet)
    assert_eq!(d.update(&dev("device"), t0).len(), 1);
    // the cable wobbles: device → offline → device within a few seconds, long before PROBE_RETRY
    d.update(&dev("offline"), t0 + Duration::from_secs(2));
    let due = d.update(&dev("device"), t0 + Duration::from_secs(3));
    assert_eq!(due.len(), 1, "a fresh code right away");
    assert!(d.answer(&due[0].1, "p1", t0 + Duration::from_secs(4)));
    assert_eq!(d.serial_of("p1").as_deref(), Some("S1"));
}

// ---------- vdd_settings.xml ----------

const XML: &str = r#"<?xml version='1.0' encoding='utf-8'?>
<vdd_settings>
    <monitors>
        <count>1</count>
    </monitors>
	<global>
		<!--These are global refreshrates <g_refresh_rate>999</g_refresh_rate> -->
		<g_refresh_rate>60</g_refresh_rate>
	</global>
    <resolutions>
        <resolution>
            <width>800</width>
            <height>600</height>
            <refresh_rate>60</refresh_rate>
        </resolution>
        <!-- <resolution><width>1544</width><height>720</height><refresh_rate>60</refresh_rate></resolution> -->
    </resolutions>
</vdd_settings>"#;

#[test]
fn settings_xml() {
    assert!(vdisplay::has_resolution(XML, 800, 600, 60));
    // commented out entries do not count
    assert!(!vdisplay::has_resolution(XML, 1544, 720, 60));
    assert!(vdisplay::add_resolution(XML, 800, 600, 60).unwrap().is_none());
    let new = vdisplay::add_resolution(XML, 1544, 720, 60).unwrap().unwrap();
    assert!(vdisplay::has_resolution(&new, 1544, 720, 60));
    assert!(vdisplay::has_resolution(&new, 800, 600, 60));
    assert!(vdisplay::add_resolution(&new, 1544, 720, 60).unwrap().is_none(), "added once");
    assert!(new.starts_with("<?xml") && new.trim_end().ends_with("</vdd_settings>"));
    assert_eq!(new.matches("<resolution>").count(), XML.matches("<resolution>").count() + 1);
    // a global refresh rate covers every resolution
    let g = XML.replace("<refresh_rate>60</refresh_rate>", "<refresh_rate>30</refresh_rate>");
    assert!(vdisplay::has_resolution(&g, 800, 600, 60));
    assert!(!vdisplay::has_resolution(&g.replace("<g_refresh_rate>60</g_refresh_rate>", ""), 800, 600, 60));
    assert!(vdisplay::add_resolution("<vdd_settings/>", 1, 1, 60).is_err());
}

#[test]
fn pipe_message_is_utf16() {
    assert_eq!(vdisplay::pipe_message("RELOAD_DRIVER"), "RELOAD_DRIVER".encode_utf16().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>());
    assert_eq!(vdisplay::pipe_message("AB"), vec![b'A', 0, b'B', 0]);
}

#[test]
fn display_placement_and_identity() {
    assert_eq!(vdisplay::place_right(&[Rect { x: 0, y: 0, w: 1920, h: 1080 }]), (1920, 0));
    assert_eq!(vdisplay::place_right(&[Rect { x: 0, y: 0, w: 1920, h: 1080 }, Rect { x: -1280, y: 0, w: 1280, h: 1024 }, Rect { x: 1920, y: 0, w: 2560, h: 1440 }]), (4480, 0));
    assert!(vdisplay::is_vdd("Virtual Display Driver", r"Root\MttVDD"));
    assert!(vdisplay::is_vdd("x", r"ROOT\MTTVDD\0000"));
    assert!(!vdisplay::is_vdd("Intel(R) UHD Graphics 630", r"PCI\VEN_8086"));
}

#[test]
fn what_happened_to_the_screen() {
    use vdisplay::{screen_now, ScreenNow};
    let was = Rect { x: 2560, y: 0, w: 1600, h: 720 };
    assert_eq!(screen_now(was, Some(was)), ScreenNow::Same);
    let moved = Rect { x: -1600, y: 300, ..was };
    assert_eq!(screen_now(was, Some(moved)), ScreenNow::Moved(moved));
    assert_eq!(screen_now(was, Some(Rect { w: 1280, ..was })), ScreenNow::Changed);
    assert_eq!(screen_now(was, Some(Rect { x: 0, h: 600, ..was })), ScreenNow::Changed);
    // off the desktop
    assert_eq!(screen_now(was, None), ScreenNow::Changed);
}

#[test]
fn a_changed_screen_is_told_on_the_panel() {
    let e = monitor::ended_error("display").expect("display");
    assert!(e.contains("настройках Windows"), "{e}");
    for r in ["exit", "stop", "phone", "video", "usb", "frame_too_big"] {
        assert_eq!(monitor::ended_error(r), None, "{r}");
    }
}

#[test]
fn reg_multi_sz() {
    let b = monitor::install::multi_sz(r"Root\MttVDD");
    assert_eq!(b.len(), (11 + 2) * 2);
    assert_eq!(monitor::install::parse_multi_sz(&b), vec![r"Root\MttVDD".to_string()]);
    let two: Vec<u8> = "a\0bc\0\0".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    assert_eq!(monitor::install::parse_multi_sz(&two), vec!["a".to_string(), "bc".to_string()]);
}

// ---------- encoder helpers ----------

#[test]
fn nal_units_and_params() {
    let sps = [0x67u8, 0x42, 0xc0, 0x1f];
    let pps = [0x68u8, 0xce, 0x3c, 0x80];
    let idr = [0x65u8, 0x88, 0x84, 0x00, 0x10];
    let p_frame = [0x41u8, 0x9a, 0x02];
    let mut key = Vec::new();
    for n in [&sps[..], &pps[..], &idr[..]] {
        key.extend_from_slice(&[0, 0, 0, 1]);
        key.extend_from_slice(n);
    }
    assert_eq!(nal_types(&key), vec![7, 8, 5]);
    assert!(is_key(&key));
    let mut inter = vec![0, 0, 1];
    inter.extend_from_slice(&p_frame);
    assert_eq!(nal_types(&inter), vec![1]);
    assert!(!is_key(&inter));

    let mut p = Params::default();
    assert_eq!(ensure_params(key.clone(), &mut p), key, "complete key frame untouched");
    assert_eq!(p.sps.as_deref(), Some(&sps[..]));
    assert_eq!(p.pps.as_deref(), Some(&pps[..]));
    assert_eq!(ensure_params(inter.clone(), &mut p), inter, "no SPS before an inter frame");
    // a key frame without SPS/PPS gets them in front
    let mut bare = vec![0, 0, 0, 1];
    bare.extend_from_slice(&idr);
    let fixed = ensure_params(bare.clone(), &mut p);
    assert_eq!(nal_types(&fixed), vec![7, 8, 5]);
    assert!(fixed.ends_with(&bare));
    // nothing known yet: left as it is
    assert_eq!(ensure_params(bare.clone(), &mut Params::default()), bare);
}

// ---------- module, state, HTTP ----------

#[test]
fn module_json_like_camera() {
    let dir = std::env::temp_dir().join(format!("v4d-mon-mj-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert!(ModuleInfo::read(&dir).is_none());
    // the package writes both pairs of names
    std::fs::write(dir.join("module.json"), "\u{feff}{\"id\":\"monitor\",\"module\":\"monitor\",\"version\":\"1.4.0\",\"minVen4Docking\":\"1.4.0\",\"requires\":\"1.4.0\",\"files\":{\"driver/MttVDD.inf\":\"ab\"}}").unwrap();
    let m = ModuleInfo::read(&dir).unwrap();
    assert_eq!((m.version.as_str(), m.min_ven4_docking.as_str()), ("1.4.0", "1.4.0"));
    assert_eq!(m.files.get("driver/MttVDD.inf").map(String::as_str), Some("ab"));
    std::fs::write(dir.join("module.json"), r#"{"id":"camera","version":"1.3.0"}"#).unwrap();
    assert!(ModuleInfo::read(&dir).is_none());
    // a broken hash is refused by install
    std::fs::create_dir_all(dir.join("driver")).unwrap();
    for f in monitor::install::DRIVER_FILES {
        std::fs::write(dir.join("driver").join(f), f).unwrap();
    }
    let mut files = std::collections::BTreeMap::new();
    for f in monitor::install::DRIVER_FILES {
        files.insert(format!("driver/{f}"), monitor::sha256_file(&dir.join("driver").join(f)).unwrap());
    }
    let good = ModuleInfo { id: "monitor".into(), module: String::new(), version: "1.4.0".into(), min_ven4_docking: String::new(), requires: String::new(), files: files.clone() };
    assert!(monitor::install::check_files(&dir, &good).is_ok());
    let mut bad = good.clone();
    bad.files.insert("driver/MttVDD.dll".into(), "00".into());
    assert!(monitor::install::check_files(&dir, &bad).unwrap_err().contains("MttVDD.dll"));
    let mut missing = good;
    missing.files.remove("driver/mttvdd.cat");
    assert!(monitor::install::check_files(&dir, &missing).is_err());
    // a package that matches its own module.json but is not the pinned driver: refused by the elevated step
    let e = monitor::install::check_pinned(&dir.join("driver")).unwrap_err();
    assert!(e.contains("MttVDD.inf"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_driver_in_the_repository_is_the_pinned_one() {
    // monitor/vdd is what tools/pack-monitor.ps1 packs: the agent must accept exactly these bytes
    let vdd = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("monitor").join("vdd");
    monitor::install::check_pinned(&vdd).unwrap();
    assert_eq!(monitor::install::PINNED.len(), monitor::install::DRIVER_FILES.len());
}

#[test]
fn the_publisher_stays_trusted_only_if_it_was_before_us() {
    use monitor::install::publisher_kept as kept;
    // (trusted before this install, «kept» mark, our driver installed before) → leave it on removal
    assert!(!kept(false, false, false), "a fresh install trusts it: ours to take out");
    assert!(kept(true, false, false), "trusted before Ven4Docking ever installed the driver");
    assert!(!kept(true, false, true), "trusted by our earlier install (1.4.0 left no mark)");
    assert!(kept(true, true, true), "a reinstall keeps the earlier decision");
    assert!(!kept(false, true, true), "not trusted any more: added now, ours");
}

#[test]
fn reasons() {
    assert_eq!(reason_for(false, true, false, false, true), "no_module");
    assert_eq!(reason_for(true, false, false, false, true), "no_driver");
    assert_eq!(reason_for(true, true, true, false, true), "blocked");
    assert_eq!(reason_for(true, true, false, true, true), "busy");
    assert_eq!(reason_for(true, true, false, false, false), "no_usb");
    assert_eq!(reason_for(true, true, false, false, true), "ok");
}

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct Env {
    st: Arc<AppState>,
    t1: String,
    t2: String,
    dir: std::path::PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        self.st.monitor.shutdown(Duration::from_secs(2));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn env(name: &str, module: bool, extra: Value) -> Env {
    let dir = std::env::temp_dir().join(format!("v4d-mon-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("module")).unwrap();
    if module {
        std::fs::write(dir.join("module").join("module.json"), r#"{"id":"monitor","version":"1.4.0","minVen4Docking":"1.4.0","files":{}}"#).unwrap();
    }
    let mut paths = Paths::from_home(dir.clone());
    paths.monitor_module = dir.join("module");
    let (t1, h1) = new_token();
    let (t2, h2) = new_token();
    let mut c = json!({
        "version": 1, "port": 18765,
        "phones": [{"id": "p1", "name": "A", "tokenHash": h1}, {"id": "p2", "name": "B", "tokenHash": h2}],
    });
    if let Value::Object(m) = extra {
        for (k, v) in m {
            c[k] = v;
        }
    }
    let cfg: Config = serde_json::from_value(c).unwrap();
    let st = Arc::new(AppState::new(paths, cfg, KEY.into(), Box::new(RecordActions::default())));
    st.monitor.override_driver(Some(true));
    Env { st, t1, t2, dir }
}

async fn call(st: &Arc<AppState>, from: &str, method: &str, uri: &str, headers: &[(&str, &str)], body: Option<Value>) -> (StatusCode, Value) {
    let addr: SocketAddr = format!("{from}:50000").parse().unwrap();
    let app = ven4docking_agent::http::router(st.clone()).layer(MockConnectInfo(addr));
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let req = req.body(body.map(|b| Body::from(b.to_string())).unwrap_or_else(Body::empty)).unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn auth(t: &str) -> String {
    format!("Bearer {t}")
}

const PHONE: &str = "192.168.1.50";

async fn state_of(e: &Env, token: &str) -> Value {
    let (s, v) = call(&e.st, PHONE, "GET", "/api/v1/state", &[("authorization", &auth(token))], None).await;
    assert_eq!(s, StatusCode::OK);
    v
}

/// Ties the cable "S1" to `phone` like the launcher does.
async fn plug(e: &Env, token: &str) {
    let due = e.st.monitor.devices.update(&[Dev { serial: "S1".into(), state: "device".into() }], Instant::now());
    let nonce = due.first().map(|d| d.1.clone()).expect("a code");
    // the launcher sends the code to every PC; another agent's code is 404 here
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/probe", &[("authorization", &auth(token))], Some(json!({"nonce": "ffffffffffffffffffffffffffffffff"}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/probe", &[("authorization", &auth(token))], Some(json!({"nonce": nonce}))).await;
    assert_eq!(s, StatusCode::OK);
}

/// Fake steps: record the order, run until stopped.
#[derive(Clone, Default)]
struct Rec(Arc<Mutex<Vec<String>>>);

struct FakeSteps {
    rec: Rec,
    fail: Option<&'static str>,
    /// Clean-up takes a while (the screen detaches slowly).
    slow_detach: bool,
}

impl Steps for FakeSteps {
    fn forward(&mut self, remote: u16) -> Result<u16, String> {
        self.rec.0.lock().unwrap().push(format!("forward {remote}"));
        Ok(remote + 1000)
    }
    fn start_activity(&mut self) -> Result<(), String> {
        self.rec.0.lock().unwrap().push("am start".into());
        if self.fail == Some("am") {
            return Err("экран не открылся".into());
        }
        Ok(())
    }
    fn connect_control(&mut self, _p: u16) -> Result<Hello, String> {
        Ok(Hello { w: 1600, h: 720, dpi: 320 })
    }
    fn attach_display(&mut self, w: u32, h: u32) -> Result<Rect, String> {
        self.rec.0.lock().unwrap().push(format!("attach {w}x{h}"));
        Ok(Rect { x: 1920, y: 0, w, h })
    }
    fn keep_awake(&mut self, on: bool) {
        self.rec.0.lock().unwrap().push(format!("awake {on}"));
    }
    fn create_touch(&mut self, _a: Rect) -> Result<(), String> {
        Ok(())
    }
    fn start_video(&mut self, _p: u16, _a: Rect) -> Result<(), String> {
        Ok(())
    }
    fn run(&mut self, stop: &Stop) -> String {
        if self.fail == Some("panic") {
            panic!("test: the session thread fails");
        }
        while !stop.requested() {
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.reason().unwrap_or_default()
    }
    fn stop_video(&mut self) {}
    fn close_control(&mut self, r: &str) {
        self.rec.0.lock().unwrap().push(format!("bye {r}"));
    }
    fn remove_forward(&mut self, _l: u16) {}
    fn detach_display(&mut self) {
        if self.slow_detach {
            std::thread::sleep(Duration::from_millis(400));
        }
        self.rec.0.lock().unwrap().push("detach".into());
    }
    fn remove_touch(&mut self) {}
}

fn fake_steps(e: &Env, fail: Option<&'static str>) -> Rec {
    fake_steps_with(e, fail, false)
}

fn fake_steps_with(e: &Env, fail: Option<&'static str>, slow_detach: bool) -> Rec {
    let rec = Rec::default();
    let r2 = rec.clone();
    let f: StepsFactory =
        Arc::new(move |_s: &str, _c: MonitorCfg, _st| Box::new(FakeSteps { rec: r2.clone(), fail, slow_detach }) as Box<dyn Steps>);
    e.st.monitor.set_steps(Some(f));
    rec
}

async fn wait_for(mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(3);
    while !f() {
        assert!(Instant::now() < end, "timed out");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn no_module_no_field_no_api() {
    let e = env("nomod", false, json!({}));
    let v = state_of(&e, &e.t1).await;
    assert!(v.get("monitor").is_none(), "{v}");
    let (s, v) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::PRECONDITION_FAILED);
    assert_eq!(v["reason"], "no_module");
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/probe", &[("authorization", &auth(&e.t1))], Some(json!({"nonce": "ffffffffffffffffffffffffffffffff"}))).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = call(&e.st, "127.0.0.1", "GET", "/admin/monitor", &[("x-admin-key", KEY)], None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["module"], false);
    assert_eq!(v["active"], Value::Null);
}

#[tokio::test]
async fn auth_and_reasons_in_state() {
    let e = env("reasons", true, json!({"monitor": {"blocked": ["p2"], "debugOverlay": true}}));
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[], None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/probe", &[("authorization", "Bearer nope")], Some(json!({"nonce": "ffffffffffffffffffffffffffffffff"}))).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(state_of(&e, &e.t1).await["monitor"], json!({"available": false, "active": false, "reason": "no_usb"}));
    assert_eq!(state_of(&e, &e.t2).await["monitor"]["reason"], "blocked");
    let (s, v) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!((s, v["reason"].as_str()), (StatusCode::PRECONDITION_FAILED, Some("no_usb")));
    let (s, v) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t2))], None).await;
    assert_eq!((s, v["reason"].as_str()), (StatusCode::PRECONDITION_FAILED, Some("blocked")));
    plug(&e, &e.t1).await;
    assert_eq!(state_of(&e, &e.t1).await["monitor"], json!({"available": true, "active": false, "reason": "ok"}));
    e.st.monitor.override_driver(Some(false));
    assert_eq!(state_of(&e, &e.t1).await["monitor"]["reason"], "no_driver");
    let (s, v) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!((s, v["reason"].as_str()), (StatusCode::PRECONDITION_FAILED, Some("no_driver")));
    // the editor sees the cable and the blocked phone
    e.st.monitor.override_driver(Some(true));
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/monitor", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["module"], true);
    assert_eq!(v["driver"], "installed");
    let p1 = v["phones"].as_array().unwrap().iter().find(|p| p["id"] == "p1").unwrap().clone();
    assert_eq!(p1, json!({"id": "p1", "usb": true, "reason": "ok", "fps": null, "encoder": null, "latencyMs": null}));
    assert_eq!(v["phones"][1]["reason"], "blocked");
    // the editor's API is local only
    let (s, _) = call(&e.st, PHONE, "GET", "/admin/monitor", &[("x-admin-key", KEY)], None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn start_busy_stop_and_cable_pulled() {
    let e = env("run", true, json!({}));
    let rec = fake_steps(&e, None);
    plug(&e, &e.t1).await;
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    wait_for(|| e.st.monitor.active_phone().is_some_and(|(_, r)| r)).await;
    assert_eq!(state_of(&e, &e.t1).await["monitor"], json!({"available": false, "active": true, "reason": "ok"}));
    // a second start of the same phone is fine, another phone is 409
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let (s, v) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t2))], None).await;
    assert_eq!((s, v["reason"].as_str()), (StatusCode::CONFLICT, Some("busy")));
    assert_eq!(state_of(&e, &e.t2).await["monitor"]["reason"], "busy");
    // another phone's stop does nothing
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/stop", &[("authorization", &auth(&e.t2))], None).await;
    assert_eq!(s, StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(e.st.monitor.active_phone().is_some());
    // stop from the panel
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/stop", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::OK);
    wait_for(|| e.st.monitor.active_phone().is_none()).await;
    let log = rec.0.lock().unwrap().clone();
    assert_eq!(log.iter().filter(|l| l.starts_with("attach 1600x720")).count(), 1, "{log:?}");
    assert!(log.contains(&"bye stop".to_string()) && log.contains(&"detach".to_string()) && log.contains(&"awake false".to_string()), "{log:?}");
    // again, from the editor; then the cable is pulled
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/monitor", &[("x-admin-key", KEY)], Some(json!({"op": "start", "phone": "p1"}))).await;
    assert!(s.is_success());
    wait_for(|| e.st.monitor.active_phone().is_some_and(|(_, r)| r)).await;
    let (_, v) = call(&e.st, "127.0.0.1", "GET", "/admin/monitor", &[("x-admin-key", KEY)], None).await;
    assert_eq!(v["active"], "p1");
    e.st.monitor.devices.update(&[], Instant::now());
    e.st.monitor.on_devices_changed();
    wait_for(|| e.st.monitor.active_phone().is_none()).await;
    assert!(rec.0.lock().unwrap().contains(&"bye usb".to_string()));
    assert_eq!(state_of(&e, &e.t1).await["monitor"]["reason"], "no_usb");
    // editor stop with nothing running is fine; unknown phone or op are 400
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/monitor", &[("x-admin-key", KEY)], Some(json!({"op": "stop"}))).await;
    assert!(s.is_success());
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/monitor", &[("x-admin-key", KEY)], Some(json!({"op": "start", "phone": "zz"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = call(&e.st, "127.0.0.1", "POST", "/admin/monitor", &[("x-admin-key", KEY)], Some(json!({"op": "dance"}))).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn start_while_switching_off_is_refused_not_lost() {
    let e = env("stopping", true, json!({}));
    let rec = fake_steps_with(&e, None, true);
    plug(&e, &e.t1).await;
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    wait_for(|| e.st.monitor.active_phone().is_some_and(|(_, r)| r)).await;
    // «← Панель» and straight away «Стать монитором»: the clean-up is still running
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/stop", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!((s, v["reason"].as_str()), (StatusCode::CONFLICT, Some("stopping")));
    // once it is off, the start works again
    wait_for(|| e.st.monitor.active_phone().is_none()).await;
    assert!(rec.0.lock().unwrap().contains(&"detach".to_string()));
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    wait_for(|| e.st.monitor.active_phone().is_some_and(|(_, r)| r)).await;
    e.st.monitor.stop("test");
    wait_for(|| e.st.monitor.active_phone().is_none()).await;
}

#[tokio::test]
async fn a_failing_session_thread_does_not_leave_the_mode_busy() {
    let e = env("panic", true, json!({}));
    let _ = fake_steps(&e, Some("panic"));
    plug(&e, &e.t1).await;
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    wait_for(|| e.st.monitor.active_phone().is_none()).await;
    wait_for(|| e.st.monitor.shared.errors.lock().unwrap().contains_key("p1")).await;
    let m = state_of(&e, &e.t1).await["monitor"].clone();
    assert_eq!((m["active"].as_bool(), m["available"].as_bool()), (Some(false), Some(true)), "{m}");
    assert_eq!(m["error"], "внутренняя ошибка");
    // and the next start works
    let _ = fake_steps(&e, None);
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    wait_for(|| e.st.monitor.active_phone().is_some_and(|(_, r)| r)).await;
    e.st.monitor.stop("test");
    wait_for(|| e.st.monitor.active_phone().is_none()).await;
}

#[tokio::test]
async fn failed_start_shows_error_until_next_start() {
    let e = env("fail", true, json!({}));
    let rec = fake_steps(&e, Some("am"));
    plug(&e, &e.t1).await;
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    wait_for(|| e.st.monitor.active_phone().is_none() && !rec.0.lock().unwrap().is_empty()).await;
    wait_for(|| e.st.monitor.shared.errors.lock().unwrap().contains_key("p1")).await;
    let m = state_of(&e, &e.t1).await["monitor"].clone();
    assert_eq!(m["error"], "экран не открылся");
    assert_eq!(m["active"], false);
    assert!(!rec.0.lock().unwrap().iter().any(|l| l.starts_with("attach")), "nothing after the failed step");
    // the next start clears it
    let _ = fake_steps(&e, None);
    let (s, _) = call(&e.st, PHONE, "POST", "/api/v1/monitor/start", &[("authorization", &auth(&e.t1))], None).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    assert!(state_of(&e, &e.t1).await["monitor"].get("error").is_none());
    e.st.monitor.stop("test");
    wait_for(|| e.st.monitor.active_phone().is_none()).await;
}

#[test]
fn config_round_trip() {
    let c: Config = serde_json::from_value(json!({"version": 1, "monitor": {"blocked": ["p1"], "debugOverlay": true}})).unwrap();
    assert_eq!(c.monitor, Some(MonitorCfg { blocked: vec!["p1".into()], debug_overlay: true }));
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["monitor"], json!({"blocked": ["p1"], "debugOverlay": true}));
    let none: Config = serde_json::from_value(json!({"version": 1})).unwrap();
    assert!(serde_json::to_value(&none).unwrap().get("monitor").is_none());
    assert!(Config::parse(r#"{"version":1,"monitor":{"blocked":[""]}}"#).is_err());
}
