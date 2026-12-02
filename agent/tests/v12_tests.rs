//! 1.2: status.d, alerts, «почему», calls and games, calendars, feeds, covers, settings.

use serde_json::{json, Value};
use std::collections::HashSet;
use ven4docking_agent::alerts::{Engine, Inputs};
use ven4docking_agent::config::{random_bytes, Config};
use ven4docking_agent::feeds::{calendar_value, parse_release, parse_runs, parse_youtube};
use ven4docking_agent::https::{is_local_ip, parse_url, redirect_target};
use ven4docking_agent::ics::{civil, days_from_civil, events, weekday, DAY};
use ven4docking_agent::layout::{valid_channel, valid_repo, Layout, LayoutError};
use ven4docking_agent::metrics::cover::{accent, blur, fit};
use ven4docking_agent::metrics::media::{CoverTrack, MediaInfo};
use ven4docking_agent::metrics::procs::top_memory;
use ven4docking_agent::presence::{call_state, game_name, mic_name, Games, MicUse};
use ven4docking_agent::reboot::{parse_event, reason, SysEvent};
use ven4docking_agent::settings::{in_hours, parse_hhmm, AlertsCfg, CallCfg, GamesCfg, Hours};
use ven4docking_agent::status_d::{clean, parse, StatusDir, MAX_FILES};

struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let id: String = random_bytes::<4>().iter().map(|b| format!("{b:02x}")).collect();
        let d = std::env::temp_dir().join(format!("v4d-12-{name}-{id}"));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn file(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const NOW: f64 = 1_780_000_000.0;

// ------------------------------------------------------------------------------ status.d

#[test]
fn status_fields_and_limits() {
    let i = parse(r#"{"id":"router","title":"Роутер","state":"ok","value":"12 мс","text":"в норме","ts":1779999990,"ttl":60}"#, 1.0, NOW).unwrap();
    assert_eq!((i.id.as_str(), i.title.as_str(), i.state.as_str(), i.ttl), ("router", "Роутер", "ok", 60));
    assert_eq!(i.view(NOW), json!({"id":"router","title":"Роутер","state":"ok","value":"12 мс","text":"в норме","ts":1779999990.0,"ttl":60}));
    // expired: grey, no value and text
    assert_eq!(i.view(NOW + 100.0), json!({"id":"router","title":"Роутер","state":"stale","ts":1779999990.0,"ttl":60}));

    // defaults: the title is the id, the time is the file's, an hour to live; BOM, numbers as values
    let i = parse("\u{feff}{\"id\":\"a\",\"state\":\"bad\",\"value\":12}", NOW - 5.0, NOW).unwrap();
    assert_eq!((i.title.as_str(), i.ts, i.ttl, i.value.as_str()), ("a", NOW - 5.0, 3600, "12"));
    // a time in the future is not believed, RFC 3339 is
    assert_eq!(parse(r#"{"id":"a","state":"ok","ts":9999999999}"#, NOW - 7.0, NOW).unwrap().ts, NOW - 7.0);
    assert_eq!(parse(r#"{"id":"a","state":"ok","ts":"2026-05-28T20:26:40Z"}"#, 1.0, NOW).unwrap().ts, NOW);
    // long and dirty texts are cut and cleaned
    let long = parse(&json!({"id":"a","state":"ok","title":"т".repeat(500),"text":"a\u{0007}\n\u{202e}b  c"}).to_string(), 1.0, NOW).unwrap();
    assert_eq!(long.title.chars().count(), 64);
    assert_eq!(long.text, "a b c");
    assert_eq!(clean("  x \u{feff} y ", 10), "x y");

    for bad in [
        "[]", "{", "{}", r#"{"id":"a"}"#, r#"{"id":"a","state":"fine"}"#, r#"{"id":"../x","state":"ok"}"#, r#"{"id":"a","state":"ok","ttl":5}"#,
        r#"{"id":"a","state":"ok","ttl":9999999}"#, r#"{"id":"a","state":"ok","ts":"вчера"}"#, r#"{"id":"a","state":"ok","ts":-1}"#, r#"{"id":1,"state":"ok"}"#,
    ] {
        assert!(parse(bad, 1.0, NOW).is_err(), "{bad}");
    }
}

#[test]
fn status_folder_is_read_carefully() {
    let d = Dir::new("status");
    let mut s = StatusDir::default();
    assert!(s.scan(&d.0.join("missing"), NOW).items.is_empty());

    d.file("a.json", r#"{"id":"one","state":"ok"}"#);
    d.file("b.JSON", r#"{"id":"two","state":"warn"}"#);
    d.file("c.json", r#"{"id":"one","state":"bad"}"#);
    d.file("d.json", "не json");
    d.file("e.json", &format!(r#"{{"id":"big","state":"ok","text":"{}"}}"#, "x".repeat(9000)));
    d.file("f.txt", r#"{"id":"txt","state":"ok"}"#);
    std::fs::write(d.0.join("g.json"), b"{\"id\":\"\xff\"}").unwrap();
    std::fs::create_dir(d.0.join("h.json")).unwrap();
    let r = s.scan(&d.0, NOW);
    let ids: Vec<&str> = r.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["one", "two"]);
    assert_eq!(r.items[0].state, "ok", "the first file by name wins");
    let bad: Vec<&str> = r.errors.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(bad, ["c.json", "d.json", "e.json", "g.json", "h.json"]);

    // a changed file is seen, an unchanged one is answered from memory
    d.file("a.json", r#"{"id":"one","state":"bad","value":"1"}"#);
    let r = s.scan(&d.0, NOW);
    assert_eq!(r.items[0].state, "bad");
    assert_eq!(s.scan(&d.0, NOW).items, r.items);
    std::fs::remove_file(d.0.join("a.json")).unwrap();
    assert_eq!(s.scan(&d.0, NOW).items[0].id, "two");
}

#[test]
fn status_folder_takes_32_files() {
    let d = Dir::new("many");
    for n in 0..40 {
        d.file(&format!("{n:02}.json"), &format!(r#"{{"id":"s{n}","state":"ok"}}"#));
    }
    let r = StatusDir::default().scan(&d.0, NOW);
    assert_eq!((r.items.len(), r.errors.len()), (MAX_FILES, 8));
}

#[cfg(windows)]
#[test]
fn status_links_are_not_followed() {
    let (d, target) = (Dir::new("links"), Dir::new("target"));
    target.file("x.json", r#"{"id":"secret","state":"ok"}"#);
    // a junction needs no rights: the folder itself and a folder named *.json inside it
    let junction = |at: &std::path::Path| {
        let ok = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(&target.0).output().is_ok_and(|o| o.status.success());
        assert!(ok, "mklink /J");
    };
    let linked = d.0.join("status.d");
    junction(&linked);
    assert!(StatusDir::default().scan(&linked, NOW).items.is_empty(), "a linked folder is not read");
    junction(&d.0.join("j.json"));
    // a file symlink works only in developer mode or elevated: checked when Windows allows it
    let _ = std::os::windows::fs::symlink_file(target.0.join("x.json"), d.0.join("s.json"));
    assert!(StatusDir::default().scan(&d.0, NOW).items.is_empty());
    let _ = std::fs::remove_dir(&linked);
    let _ = std::fs::remove_dir(d.0.join("j.json"));
    assert!(target.0.join("x.json").exists());
}

// ------------------------------------------------------------------------------ alerts

fn rules(v: Value) -> AlertsCfg {
    serde_json::from_value(json!({"rules": v})).unwrap()
}

#[test]
fn alert_waits_holds_and_clears() {
    let c = rules(json!([{"id":"gpu","kind":"temp","target":"gpu","above":85,"hyst":5,"forSec":30}]));
    let t = |v: f64| Inputs { temps: vec![("gpu".into(), "RTX".into(), v)], ..Default::default() };
    let mut e = Engine::default();
    assert!(e.eval(&c, &t(86.0), 100.0).is_empty(), "must hold 30 s");
    assert!(e.eval(&c, &t(80.0), 110.0).is_empty());
    assert!(e.eval(&c, &t(86.0), 120.0).is_empty(), "the countdown starts again");
    assert!(e.eval(&c, &t(86.0), 149.0).is_empty());
    let a = e.eval(&c, &t(87.04), 150.0);
    assert_eq!(a, [json!({"id":"gpu:gpu","kind":"temp","target":"gpu","name":"RTX","level":"warn","since":120.0,"acked":false,"value":87.0,"limit":85.0})]);
    assert_eq!(e.eval(&c, &t(90.0), 160.0)[0]["level"], "bad");
    // hysteresis: 81 is below the limit, but not below 85 - 5
    assert_eq!(e.eval(&c, &t(81.0), 170.0).len(), 1);
    assert!(e.eval(&c, &t(79.9), 180.0).is_empty());
}

#[test]
fn acknowledged_until_it_passes() {
    let c = rules(json!([{"id":"disk","kind":"disk","target":"*","above":95,"hyst":1,"forSec":0}]));
    let d = |v: f64| Inputs { disks: vec![("C:".into(), v), ("D:".into(), 10.0)], ..Default::default() };
    let mut e = Engine::default();
    assert_eq!(e.eval(&c, &d(96.0), 1.0).len(), 1);
    assert!(!e.ack("disk:D:") && !e.ack("nothing"));
    assert!(e.ack("disk:C:"));
    assert_eq!(e.eval(&c, &d(97.0), 2.0)[0]["acked"], true);
    assert_eq!(e.eval(&c, &d(99.0), 2.0)[0]["level"], "bad");
    assert!(e.eval(&c, &d(90.0), 3.0).is_empty());
    assert_eq!(e.eval(&c, &d(96.0), 4.0)[0]["acked"], false, "a new alert is not acknowledged");
}

#[test]
fn servers_status_and_order() {
    let c = rules(json!([
        {"id":"ram","kind":"ram","above":90},
        {"id":"srv","kind":"server","target":"site","forSec":60},
        {"id":"st","kind":"status"},
        {"id":"off","kind":"disk","above":1,"enabled":false}
    ]));
    let i = Inputs {
        servers: vec![("site".into(), "Сайт".into(), false), ("cdn".into(), "CDN".into(), false)],
        ram: Some(95.0),
        disks: vec![("C:".into(), 50.0)],
        status: vec![("ups".into(), "ИБП".into(), "bad".into(), "батарея".into()), ("r".into(), "R".into(), "warn".into(), "".into())],
        ..Default::default()
    };
    let mut e = Engine::default();
    e.eval(&c, &i, 0.0);
    let ids: Vec<String> = e.eval(&c, &i, 60.0).iter().map(|a| a["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, ["srv:site", "st:ups", "ram:"], "bad first; cdn is not the target, warn is not an alert");
    // switched off: everything goes away
    let off = AlertsCfg { enabled: false, ..c };
    assert!(e.eval(&off, &i, 61.0).is_empty());
}

#[test]
fn hours_over_midnight() {
    let h = |a: &str, b: &str| Hours { from: a.into(), to: b.into() };
    assert!(in_hours(&h("23:00", "07:00"), 30) && in_hours(&h("23:00", "07:00"), 23 * 60) && !in_hours(&h("23:00", "07:00"), 7 * 60));
    assert!(in_hours(&h("9:00", "18:00"), 600) && !in_hours(&h("9:00", "9:00"), 540));
    for bad in ["", "24:00", "7", "07:5", "a:00", "-1:00", "07:60"] {
        assert_eq!(parse_hhmm(bad), None, "{bad}");
    }
}

// ------------------------------------------------------------------------------ why

const XML_1074: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='User32' Guid='{b0aa8734-56f7-41cc-b2f4-de228e98b946}' EventSourceName='User32'/><EventID Qualifiers='32768'>1074</EventID><Version>0</Version><TimeCreated SystemTime='2026-11-30T20:15:31.7714690Z'/><Computer>PC</Computer></System><EventData><Data Name='param1'>C:\WINDOWS\servicing\TrustedInstaller.exe (PC)</Data><Data Name='param2'>PC</Data><Data Name='param3'>Операционная система: обновление &amp; перезагрузка</Data><Data Name='param4'>0x80020003</Data><Data Name='param5'>перезапустить</Data><Data Name='param6'/><Data Name='param7'>NT AUTHORITY\СИСТЕМА</Data></EventData></Event>"#;

#[test]
fn event_xml_is_parsed() {
    let e = parse_event(XML_1074).unwrap();
    assert_eq!((e.id, e.provider.as_str()), (1074, "User32"));
    assert!((e.time - 1_796_069_731.0).abs() < 1.0, "{}", e.time);
    assert_eq!(e.data[2].1, "Операционная система: обновление & перезагрузка");
    assert_eq!(e.data[5], ("param6".to_string(), String::new()));
    assert!(parse_event("<Event></Event>").is_none());
}

#[test]
fn why_it_restarted() {
    let boot = 1_796_070_000.0;
    let planned = parse_event(XML_1074).unwrap();
    let r = reason(std::slice::from_ref(&planned), boot);
    assert_eq!((r["kind"].as_str(), r["process"].as_str()), (Some("planned"), Some("TrustedInstaller.exe")));
    let power = |code: &str| SysEvent { id: 41, provider: "Microsoft-Windows-Kernel-Power".into(), time: boot + 5.0, data: vec![("BugcheckCode".into(), code.into())] };
    assert_eq!(reason(&[planned.clone(), power("0")], boot)["kind"], "power");
    let crash = reason(&[planned.clone(), power("59")], boot);
    assert_eq!((crash["kind"].as_str(), crash["code"].as_str()), (Some("crash"), Some("0x3B")));
    let e6008 = SysEvent { id: 6008, provider: "EventLog".into(), time: boot + 8.0, ..Default::default() };
    assert_eq!(reason(&[planned.clone(), e6008.clone()], boot)["kind"], "unexpected");
    // records of an earlier start say nothing about this one
    let old = SysEvent { time: boot - 90_000.0, ..power("59") };
    assert_eq!(reason(&[old, planned], boot)["kind"], "planned");
    assert_eq!(reason(&[], boot), json!({"kind": "unknown"}));
    // a cancelled shutdown of last week does not explain a clean stop today
    let log = |id: u32, time: f64| SysEvent { id, provider: "EventLog".into(), time, ..Default::default() };
    let old = SysEvent { time: boot - 800_000.0, ..parse_event(XML_1074).unwrap() };
    let clean = [old, log(6005, boot - 900_000.0), log(6006, boot - 30_000.0), log(6005, boot + 8.0)];
    assert_eq!(reason(&clean, boot), json!({"kind": "planned", "time": boot - 30_000.0}));
    let fresh = SysEvent { time: boot - 30_010.0, ..parse_event(XML_1074).unwrap() };
    assert_eq!(reason(&[fresh, log(6006, boot - 30_000.0)], boot)["process"], "TrustedInstaller.exe");
}

// ------------------------------------------------------------------------------ call and game

#[test]
fn call_by_the_microphone() {
    let u = |key: &str, exe: bool, stop: i64| MicUse { key: key.into(), exe, start: 134_000_000_000_000_000, stop };
    let uses = [
        u("C:#Program Files#Zoom#bin#Zoom.exe", true, 0),
        u("C:#Games#crashed.exe", true, 0),
        u("MSTeams_8wekyb3d8bbwe", false, 0),
        u("C:#Discord#Discord.exe", true, 134_000_000_000_000_001),
        u("C:#Windows#SndVol.exe", true, 0),
    ];
    assert_eq!(mic_name(&uses[0]), "Zoom.exe");
    let running: HashSet<String> = ["zoom.exe", "sndvol.exe", "discord.exe"].iter().map(|s| s.to_string()).collect();
    let cfg = CallCfg { ignore: vec!["SNDVOL.EXE".into()], ..Default::default() };
    let v = call_state(&uses, &running, &cfg);
    let names: Vec<&str> = v["apps"].as_array().unwrap().iter().map(|a| a["name"].as_str().unwrap()).collect();
    assert_eq!((v["active"].as_bool(), names), (Some(true), vec!["Zoom", "MSTeams"]));
    assert_eq!(call_state(&uses[3..4], &running, &cfg), json!({"active": false, "apps": []}));
}

#[test]
fn games_are_recognised() {
    let g = GamesCfg::default();
    assert_eq!(game_name(r"D:\SteamLibrary\steamapps\common\Half Moon\bin\game.exe", true, &g).as_deref(), Some("Half Moon"));
    assert_eq!(game_name(r"D:\SteamLibrary\steamapps\common\Half Moon\bin\game.exe", false, &g), None, "a window is not a game session");
    assert_eq!(game_name(r"C:\Program Files\Epic Games\Launcher\EpicGamesLauncher.exe", true, &g), None);
    assert_eq!(game_name(r"C:\Windows\explorer.exe", true, &g), None);
    let listed = GamesCfg { exes: vec!["MyGame.exe".into()], auto: false, ..Default::default() };
    assert_eq!(game_name(r"C:\x\mygame.EXE", false, &listed).as_deref(), Some("mygame"));
    assert_eq!(game_name(r"D:\steamapps\common\A\a.exe", true, &listed), None);

    let mut s = Games::default();
    let fg = Some((7, r"C:\x\MyGame.exe".to_string(), true));
    let alive = |_: u32, _: &str| true;
    assert_eq!(s.step(fg.clone(), &alive, &listed, 100.0), json!({"active": true, "name": "MyGame", "exe": "MyGame.exe", "since": 100.0}));
    // another window in front: the session goes on
    assert_eq!(s.step(Some((9, r"C:\Windows\explorer.exe".into(), false)), &alive, &listed, 200.0)["since"], 100.0);
    assert_eq!(s.step(fg, &alive, &listed, 300.0)["since"], 100.0);
    assert_eq!(s.step(None, &|_, _| false, &listed, 400.0), json!({"active": false}));
}

#[test]
fn memory_is_summed_by_program() {
    let list = [("chrome.exe", 300u64), ("chrome.exe", 400), ("game.exe", 600), ("a.exe", 5), ("b.exe", 4), ("Memory Compression", 9000)];
    let v = top_memory(list.iter().map(|(n, b)| (n.to_string(), *b)));
    assert_eq!(v, json!([{"name":"chrome","bytes":700},{"name":"game","bytes":600},{"name":"a","bytes":5}]));
}

// ------------------------------------------------------------------------------ calendar

fn utc(y: i64, m: i64, d: i64, h: i64, mi: i64) -> i64 {
    days_from_civil(y, m, d) * DAY + h * 3600 + mi * 60
}

/// The PC of the tests lives at UTC+5.
fn local(naive: i64) -> i64 {
    naive - 5 * 3600
}

fn cal(body: &str) -> String {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}\r\nEND:VCALENDAR\r\n", body.trim().replace('\n', "\r\n"))
}

fn starts(body: &str, from: i64, to: i64) -> Vec<i64> {
    events(&cal(body), from, to, &local).unwrap().iter().map(|e| e.start).collect()
}

#[test]
fn civil_dates() {
    for d in [-400_000, -1, 0, 1, 59, 60, 20_000, 100_000] {
        let (y, m, dd) = civil(d);
        assert_eq!(days_from_civil(y, m, dd), d);
    }
    assert_eq!(weekday(days_from_civil(2026, 12, 2)), 2, "Wednesday");
}

#[test]
fn simple_events() {
    let text = cal(
        "BEGIN:VEVENT\nUID:1\nDTSTART:20261202T090000Z\nDTEND:20261202T100000Z\nSUMMARY:Созвон\\, важный\\nвторая строка\n  и продолжение\nLOCATION:Дом\nEND:VEVENT\nBEGIN:VEVENT\nUID:2\nDTSTART;VALUE=DATE:20261203\nSUMMARY:День рождения\nEND:VEVENT\nBEGIN:VEVENT\nUID:3\nDTSTART:20261202T120000\nDURATION:PT1H30M\nEND:VEVENT\nBEGIN:VEVENT\nUID:4\nDTSTART:20261202T120000Z\nSTATUS:CANCELLED\nEND:VEVENT\nBEGIN:VEVENT\nUID:5\nDTSTART:broken\nEND:VEVENT\nBEGIN:VEVENT\nUID:6\nDTSTART:20251202T120000Z\nEND:VEVENT",
    );
    let v = events(&text, utc(2026, 12, 1, 0, 0), utc(2026, 12, 10, 0, 0), &local).unwrap();
    assert_eq!(v.len(), 3);
    assert_eq!((v[0].start, v[0].end), (utc(2026, 12, 2, 7, 0), utc(2026, 12, 2, 8, 30)), "wall clock of the PC");
    assert_eq!((v[1].title.as_str(), v[1].location.as_str(), v[1].end - v[1].start), ("Созвон, важный вторая строка и продолжение", "Дом", 3600));
    assert_eq!((v[2].all_day, v[2].start, v[2].end), (true, local(utc(2026, 12, 3, 0, 0)), local(utc(2026, 12, 4, 0, 0))));
    assert!(events("<html>", 0, 1, &local).is_err());
    assert!(events("", 0, 1, &local).is_err());
}

#[test]
fn time_zone_of_the_file() {
    let zone = "BEGIN:VTIMEZONE\nTZID:Europe/Berlin\nBEGIN:DAYLIGHT\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nDTSTART:19700329T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\nEND:DAYLIGHT\nBEGIN:STANDARD\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nDTSTART:19701025T030000\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\nEND:STANDARD\nEND:VTIMEZONE\n";
    let ev = |d: &str| format!("{zone}BEGIN:VEVENT\nUID:1\nDTSTART;TZID=Europe/Berlin:{d}\nEND:VEVENT");
    assert_eq!(starts(&ev("20261202T120000"), 0, i64::MAX), [utc(2026, 12, 2, 11, 0)], "winter");
    assert_eq!(starts(&ev("20260702T120000"), 0, i64::MAX), [utc(2026, 7, 2, 10, 0)], "summer");
    assert_eq!(starts(&ev("20260115T120000"), 0, i64::MAX), [utc(2026, 1, 15, 11, 0)], "winter before the first change of the year");
    // an unknown zone: the wall clock of the PC
    assert_eq!(starts("BEGIN:VEVENT\nUID:1\nDTSTART;TZID=\"Моя зона\":20261202T120000\nEND:VEVENT", 0, i64::MAX), [utc(2026, 12, 2, 7, 0)]);
    // a weekly event keeps its wall-clock time over the change (25.10.2026)
    let weekly = format!("{zone}BEGIN:VEVENT\nUID:1\nDTSTART;TZID=Europe/Berlin:20261021T100000\nRRULE:FREQ=WEEKLY;COUNT=2\nEND:VEVENT");
    assert_eq!(starts(&weekly, 0, i64::MAX), [utc(2026, 10, 21, 8, 0), utc(2026, 10, 28, 9, 0)]);
}

#[test]
fn repeated_events() {
    let (from, to) = (utc(2026, 12, 1, 0, 0), utc(2026, 12, 16, 0, 0));
    let ev = |rest: &str| format!("BEGIN:VEVENT\nUID:r\nDTSTART:20261102T090000Z\n{rest}\nEND:VEVENT");
    // Mon, Wed every second week from 02.11 (Mon)
    assert_eq!(starts(&ev("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE"), from, to), [utc(2026, 12, 2, 9, 0), utc(2026, 12, 14, 9, 0)]);
    assert_eq!(starts(&ev("RRULE:FREQ=DAILY;UNTIL=20261203T090000Z"), from, to), [1, 2, 3].map(|d| utc(2026, 12, d, 9, 0)));
    assert_eq!(starts(&ev("RRULE:FREQ=DAILY;UNTIL=20261202"), from, to), [1, 2].map(|d| utc(2026, 12, d, 9, 0)));
    assert_eq!(starts(&ev("RRULE:FREQ=DAILY;COUNT=30"), from, to), [utc(2026, 12, 1, 9, 0)], "30 days from 02.11 end on 01.12");
    assert_eq!(starts(&ev("RRULE:FREQ=MONTHLY;BYDAY=2TU"), from, to), [utc(2026, 12, 8, 9, 0)]);
    assert_eq!(starts(&ev("RRULE:FREQ=MONTHLY;BYMONTHDAY=-31,5"), from, to), [utc(2026, 12, 1, 9, 0), utc(2026, 12, 5, 9, 0)]);
    assert_eq!(starts(&ev("RRULE:FREQ=MONTHLY"), from, to), [utc(2026, 12, 2, 9, 0)]);
    assert_eq!(starts("BEGIN:VEVENT\nUID:y\nDTSTART:20101203T090000Z\nRRULE:FREQ=YEARLY\nEND:VEVENT", from, to), [utc(2026, 12, 3, 9, 0)]);
    // an exception, a moved and a cancelled day
    let moved = format!(
        "{}\nBEGIN:VEVENT\nUID:r\nRECURRENCE-ID:20261202T090000Z\nDTSTART:20261202T150000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:r\nRECURRENCE-ID:20261204T090000Z\nSTATUS:CANCELLED\nDTSTART:20261204T090000Z\nEND:VEVENT",
        ev("RRULE:FREQ=DAILY;UNTIL=20261205T090000Z\nEXDATE:20261201T090000Z")
    );
    assert_eq!(starts(&moved, from, to), [utc(2026, 12, 2, 15, 0), utc(2026, 12, 3, 9, 0), utc(2026, 12, 5, 9, 0)]);
    // a rule with unknown parts shows only the event itself; an endless loop is not possible
    assert_eq!(starts(&ev("RRULE:FREQ=DAILY;BYSETPOS=1"), from, to), [] as [i64; 0]);
    assert_eq!(starts(&ev("RRULE:FREQ=MONTHLY;BYMONTHDAY=77"), from, to), [] as [i64; 0]);
}

#[test]
fn calendar_hides_titles_when_asked() {
    let now = utc(2026, 12, 2, 0, 0);
    let text = cal("BEGIN:VEVENT\nUID:1\nDTSTART:20261202T090000Z\nSUMMARY:Секрет\nLOCATION:Тут\nEND:VEVENT");
    let parts = [("Личный".to_string(), Ok(text)), ("Второй".to_string(), Err("нет связи".to_string()))];
    let v = calendar_value(&parts, true, now);
    assert_eq!(v["items"][0]["title"], "");
    assert!(v["items"][0].get("location").is_none());
    assert_eq!(v["err"], "Второй: нет связи");
    assert_eq!(calendar_value(&parts, false, now)["items"][0]["title"], "Секрет");
}

// ------------------------------------------------------------------------------ addresses

#[test]
fn only_https_addresses() {
    let u = parse_url("https://calendar.example.com/ical/abc%40x/basic.ics?x=1#frag").unwrap();
    assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("calendar.example.com", 443, "/ical/abc%40x/basic.ics?x=1"));
    assert_eq!(parse_url("webcal://h.example/c.ics").unwrap().host, "h.example");
    assert_eq!(parse_url("https://[2001:db8::1]:8443").unwrap().port, 8443);
    assert_eq!(parse_url("https://h?x").unwrap().path, "/?x");
    for bad in ["", "http://h/", "ftp://h", "file:///c:/x", "https://", "https://u:p@h/", "https://h\r\nX: 1/", "https://h /", "https://h:0/", "https://h:99999/", r"https://h\x"] {
        assert_eq!(parse_url(bad), None, "{bad}");
    }
}

#[test]
fn redirects_stay_safe() {
    let from = parse_url("https://a.example/x").unwrap();
    assert_eq!(redirect_target(&from, "/y").unwrap().host, "a.example");
    assert_eq!(redirect_target(&from, "https://b.example/z").unwrap().path, "/z");
    assert_eq!(redirect_target(&from, "//c.example/z").unwrap().host, "c.example");
    for bad in ["http://b.example/", "file:///c", "", "javascript:1", "relative"] {
        assert_eq!(redirect_target(&from, bad), None, "{bad}");
    }
    for ip in ["127.0.0.1", "10.0.0.1", "192.168.1.1", "169.254.1.1", "0.0.0.0", "100.64.0.1", "::1", "fe80::1", "fd12::1", "::ffff:192.168.0.1"] {
        assert!(is_local_ip(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["8.8.8.8", "198.18.0.5", "2606:4700::1111"] {
        assert!(!is_local_ip(ip.parse().unwrap()), "{ip}");
    }
}

#[test]
fn github_and_youtube_answers() {
    let runs = json!({"total_count": 9, "workflow_runs": [{"name": "build", "head_branch": "main", "status": "completed", "conclusion": "failure", "updated_at": "2026-12-01T10:00:00Z"}]});
    let ci = parse_runs(runs.to_string().as_bytes()).unwrap();
    assert_eq!((ci["conclusion"].as_str(), ci["branch"].as_str()), (Some("failure"), Some("main")));
    assert!(ci["time"].as_f64().is_some());
    assert_eq!(parse_runs(br#"{"workflow_runs":[]}"#), None);
    assert_eq!(parse_release(br#"{"tag_name":"v1.2.0","published_at":"2026-12-02T00:00:00Z"}"#).unwrap()["tag"], "v1.2.0");
    assert_eq!(parse_release(b"oops"), None);
    let xml = r#"<?xml version="1.0"?><feed><title>Канал &amp; Ко</title><entry><yt:videoId>x</yt:videoId><title>Ролик &quot;1&quot;</title><published>2026-12-01T09:00:00+00:00</published><media:group><media:community><media:statistics views="1234"/></media:community></media:group></entry><entry><title>Старый</title></entry></feed>"#;
    let y = parse_youtube(xml).unwrap();
    assert_eq!((y["author"].as_str(), y["title"].as_str(), y["views"].as_u64()), (Some("Канал & Ко"), Some("Ролик \"1\""), Some(1234)));
    assert_eq!(parse_youtube("<feed><title>x</title></feed>"), None);
    assert!(valid_repo("Ven4ru/Ven4Docking") && !valid_repo("a/b/c") && !valid_repo("../x") && !valid_repo("a/..") && !valid_repo("a b/c") && !valid_repo("a"));
    assert!(valid_channel("UCabcdefghijklmnopqrstuv") && !valid_channel("UCshort") && !valid_channel("XXabcdefghijklmnopqrstuv"));
}

// ------------------------------------------------------------------------------ cover

#[test]
fn cover_maths() {
    assert_eq!((fit(1000, 500, 480), fit(300, 200, 480), fit(1, 5000, 480)), ((480, 240), (300, 200), (1, 480)));
    let red: Vec<u8> = [10u8, 20, 230, 255].repeat(64);
    assert_eq!(accent(&red).as_deref(), Some("#e6140a"));
    assert_eq!(accent(&[90u8, 90, 90, 255].repeat(64)), None);
    assert_eq!(accent(&[]), None);
    let mut px = vec![0u8; 16 * 16 * 4];
    px[(8 * 16 + 8) * 4] = 255;
    blur(&mut px, 16, 16, 2);
    assert!(px[(8 * 16 + 8) * 4] < 60 && px[(8 * 16 + 10) * 4] > 0);
    blur(&mut [], 0, 0, 3);
}

#[test]
fn cover_is_read_once_per_track() {
    let m = |t: &str| MediaInfo { title: t.into(), ..Default::default() };
    let t0 = std::time::Instant::now();
    let s = |n: u64| t0 + std::time::Duration::from_secs(n);
    let mut c = CoverTrack::default();
    assert!(c.due(&m("a"), s(0)) && !c.due(&m("a"), s(1)) && c.due(&m("a"), s(3)) && !c.due(&m("a"), s(4)) && c.due(&m("a"), s(6)) && !c.due(&m("a"), s(60)));
    c.set(Some(Default::default()));
    assert!(c.get().is_some());
    assert!(c.due(&m("b"), s(61)));
    assert!(c.get().is_none(), "the old picture is not shown for a new track");
}

// ------------------------------------------------------------------------------ settings and layout

#[test]
fn settings_are_checked() {
    let cfg = |v: Value| {
        let mut o = json!({"version": 1});
        o.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        Config::parse(&o.to_string())
    };
    assert_eq!(cfg(json!({})).unwrap().alerts_cfg().rules.len(), 6);
    assert!(cfg(json!({"alerts": {"quiet": {"from": "23:00", "to": "7:00"}, "rules": []}})).is_ok());
    for bad in [
        json!({"alerts": {"quiet": {"from": "25:00", "to": "7:00"}}}),
        json!({"alerts": {"rules": [{"id": "a", "kind": "shell"}]}}),
        json!({"alerts": {"rules": [{"id": "a", "kind": "temp", "target": "cpu"}]}}),
        json!({"alerts": {"rules": [{"id": "a", "kind": "server"}, {"id": "a", "kind": "server"}]}}),
        json!({"games": {"exes": ["C:\\x.exe"]}}),
        json!({"call": {"ignore": [""]}}),
        json!({"calendar": {"sources": [{"id": "c", "urlDpapi": "не base64"}]}}),
        json!({"calendar": {"sources": (0..6).map(|i| json!({"id": format!("c{i}")})).collect::<Vec<_>>()}}),
        json!({"phones": [{"id": "p1", "theme": "glass"}]}),
        json!({"phones": [{"id": "p1", "saver": {"afterMin": 0}}]}),
    ] {
        assert!(cfg(bad.clone()).is_err(), "{bad}");
    }
    // the error never repeats the link
    let e = cfg(json!({"calendar": {"sources": [{"id": "c", "urlDpapi": "https://secret.example/key"}]}})).unwrap_err().to_string();
    assert!(!e.contains("secret"), "{e}");
}

#[test]
fn empty_calendar_link_keeps_the_stored_one() {
    let old = Config::parse(&json!({"version": 1, "calendar": {"sources": [{"id": "a", "urlDpapi": "QUJD"}, {"id": "b", "urlDpapi": "REVG"}]}}).to_string()).unwrap();
    let mut new = Config::parse(&json!({"version": 1, "calendar": {"sources": [{"id": "a", "name": "x"}, {"id": "b", "urlDpapi": "R0hJ"}, {"id": "c"}]}}).to_string()).unwrap();
    new.merge_secrets_from(&old);
    let links: Vec<String> = new.calendar.unwrap().sources.into_iter().map(|s| s.url_dpapi).collect();
    assert_eq!(links, ["QUJD", "R0hJ", ""]);
}

#[test]
fn automation_only_shows_screens() {
    let l = |auto: Value| -> Layout {
        serde_json::from_value(json!({"grid": {"cols": 8, "rows": 4}, "screens": [{"id": "s1"}, {"id": "s2", "forApp": "obs64.exe"}], "auto": auto})).unwrap()
    };
    let ok = l(json!([
        {"id": "a", "screen": "s2", "when": {"kind": "process", "exe": "Game.exe"}},
        {"id": "b", "screen": "s1", "when": {"kind": "time", "from": "09:00", "to": "18:00", "days": [1, 5]}},
        {"id": "c", "screen": "s1", "when": {"kind": "alert", "level": "bad"}},
        {"id": "d", "screen": "s1", "enabled": false, "when": {"kind": "call"}},
        {"id": "e", "screen": "s1", "when": {"kind": "game"}}
    ]));
    assert_eq!(ok.validate(), Ok(()));
    assert_eq!(ok.watched_exes(), ["obs64.exe", "Game.exe"]);
    assert!(ok.has_auto("game") && !ok.has_auto("call"), "a switched-off rule does not count");
    // unknown fields (a command, for example) do not survive
    let v = serde_json::to_value(l(json!([{"id": "a", "screen": "s1", "run": "cmd", "when": {"kind": "call", "cmd": "x"}}]))).unwrap();
    assert!(!v.to_string().contains("cmd"));
    for bad in [
        json!([{"id": "a", "screen": "s9", "when": {"kind": "call"}}]),
        json!([{"id": "a", "screen": "s1", "when": {"kind": "shell"}}]),
        json!([{"id": "a", "screen": "s1", "when": {"kind": "process"}}]),
        json!([{"id": "a", "screen": "s1", "when": {"kind": "process", "exe": "C:\\a.exe"}}]),
        json!([{"id": "a", "screen": "s1", "when": {"kind": "time", "from": "9", "to": "18:00"}}]),
        json!([{"id": "a", "screen": "s1", "when": {"kind": "time", "from": "09:00", "to": "18:00", "days": [0]}}]),
        json!([{"id": "a", "screen": "s1", "when": {"kind": "alert", "level": "info"}}]),
    ] {
        assert_eq!(l(bad.clone()).validate(), Err(LayoutError::Auto("a".into())), "{bad}");
    }
    let many: Vec<Value> = (0..21).map(|i| json!({"id": format!("r{i}"), "screen": "s1", "when": {"kind": "call"}})).collect();
    assert!(l(Value::Array(many)).validate().is_err());
}

/// A real picture through Windows' decoder and encoder: size, format, accent.
#[cfg(windows)]
#[test]
fn cover_from_a_picture() {
    use windows::core::Interface;
    use windows::Storage::Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};
    let _com = ven4docking_agent::platform::Com::mta();
    let png = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/icon/ven4docking-256.png")).unwrap();
    let mem = InMemoryRandomAccessStream::new().unwrap();
    let w = DataWriter::CreateDataWriter(&mem).unwrap();
    w.WriteBytes(&png).unwrap();
    w.StoreAsync().unwrap().join().unwrap();
    w.DetachStream().unwrap();
    let s: IRandomAccessStream = mem.cast().unwrap();
    s.Seek(0).unwrap();
    let c = ven4docking_agent::metrics::cover::from_stream(&s).unwrap().unwrap();
    assert!(c.jpeg.starts_with(&[0xff, 0xd8]) && c.blur.starts_with(&[0xff, 0xd8]));
    assert!(c.blur.len() < c.jpeg.len() && c.jpeg.len() < 200_000, "{} {}", c.jpeg.len(), c.blur.len());
    assert_eq!(c.k.len(), 8);
    assert!(c.accent.starts_with('#'), "{}", c.accent);
}
