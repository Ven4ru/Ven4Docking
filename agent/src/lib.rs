//! Ven4Docking agent: PC metrics, servers over SSH, AI limits from local files, panel HTTP API.

pub mod actions;
pub mod alerts;
pub mod camera;
pub mod ai;
pub mod config;
pub mod discovery;
pub mod feeds;
pub mod firewall;
pub mod http;
pub mod https;
pub mod ics;
pub mod layout;
pub mod logging;
pub mod metrics;
pub mod monitor;
pub mod notify;
pub mod obs;
pub mod platform;
pub mod poll;
pub mod presence;
pub mod reboot;
pub mod servers;
pub mod settings;
pub mod state;
pub mod status_d;
#[cfg(windows)]
pub mod tray;
pub mod update;
pub mod util;
pub mod wol;
