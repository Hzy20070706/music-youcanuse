//! 键盘媒体键、耳机按键和系统的“正在播放”面板。

use souvlaki::{
    MediaControlEvent as E, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection,
};
use std::{
    path::PathBuf,
    sync::{mpsc::Sender, Arc, Mutex},
    time::Duration,
};
use taoyin_core::{Cmd, Event, Track};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

#[derive(Default)]
struct Inner {
    controls: Option<MediaControls>,
    shown: (Option<u32>, String),
    /// 送去系统面板的歌名、艺人、专辑、封面；改了标签也要重送
    sent: [String; 4],
    /// 换歌时要不要发系统通知
    notify: bool,
}

pub struct Media {
    inner: Arc<Mutex<Inner>>,
    covers: PathBuf,
}

impl Media {
    /// 在主线程调用。系统不支持时安静地跳过，不影响播放。
    pub fn new(tx: Sender<Cmd>, covers: PathBuf, hwnd: Option<*mut std::ffi::c_void>) -> Media {
        let config = PlatformConfig { dbus_name: "taoyin", display_name: "陶音", hwnd };
        let controls = MediaControls::new(config).ok().and_then(|mut c| {
            c.attach(move |e| {
                let cmd = match e {
                    E::Play => Cmd::Resume,
                    E::Pause | E::Stop => Cmd::Pause,
                    E::Toggle => Cmd::Toggle,
                    E::Next => Cmd::Next,
                    E::Previous => Cmd::Previous,
                    E::SetPosition(MediaPosition(p)) => Cmd::Seek { to: p.as_secs_f64() },
                    E::SeekBy(SeekDirection::Forward, d) => Cmd::SeekBy { by: d.as_secs_f64() },
                    E::SeekBy(SeekDirection::Backward, d) => Cmd::SeekBy { by: -d.as_secs_f64() },
                    E::Seek(SeekDirection::Forward) => Cmd::SeekBy { by: 10.0 },
                    E::Seek(SeekDirection::Backward) => Cmd::SeekBy { by: -10.0 },
                    _ => return,
                };
                let _ = tx.send(cmd);
            })
            .ok()?;
            Some(c)
        });
        Media { inner: Arc::new(Mutex::new(Inner { controls, ..Default::default() })), covers }
    }

    pub fn on_event(&self, app: &AppHandle, event: &Event) {
        let event = match event {
            Event::State(_) | Event::Prefs(_) => event.clone(),
            _ => return,
        };
        let (inner, covers) = (self.inner.clone(), self.covers.clone());
        // macOS 要求在主线程更新
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let Ok(mut guard) = inner.lock() else { return };
            let inner = &mut *guard;
            let state = match event {
                Event::Prefs(p) => {
                    #[cfg(windows)]
                    if p.notify && !inner.notify {
                        crate::sign_in_for_notes();
                    }
                    inner.notify = p.notify;
                    return;
                }
                Event::State(s) => s,
                _ => return,
            };
            let on = state.radio.as_ref();
            // 电台换了歌名也算换歌
            let now = (state.current.filter(|_| on.is_none()), on.map(|r| format!("{}\n{}", r.name, r.song)).unwrap_or_default());
            let new = now != inner.shown;
            let air = on.map(|r| Track { title: if r.song.is_empty() { r.name.clone() } else { r.song.clone() }, artist: r.name.clone(), ..Track::default() });
            let track = air.as_ref().or(state.track.as_deref());
            // 正看着窗口就不用通知了
            let looking = handle.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
            if inner.notify && new && state.playing && !looking {
                if let Some(t) = track {
                    let _ = handle.notification().builder().title(&t.title).body(&t.artist).show();
                }
            }
            inner.shown = now;
            let Some(controls) = &mut inner.controls else { return };
            let words = track.map_or_else(Default::default, |t| [t.title.clone(), t.artist.clone(), t.album.clone(), t.cover.clone().unwrap_or_default()]);
            if new || words != inner.sent {
                inner.sent = words;
                let cover = track
                    .and_then(|t| t.cover.as_ref())
                    .map(|c| covers.join(format!("{c}.jpg")).display().to_string())
                    // Windows 要原样的路径，另外两个要转义过的网址
                    .map(|p| format!("file://{}", if cfg!(windows) { p } else { address(&p) }));
                let _ = controls.set_metadata(MediaMetadata {
                    title: track.map(|t| t.title.as_str()),
                    artist: track.map(|t| t.artist.as_str()),
                    album: track.map(|t| t.album.as_str()),
                    cover_url: cover.as_deref(),
                    duration: track.filter(|_| on.is_none()).map(|t| Duration::from_secs_f64(t.secs)),
                });
            }
            let progress = Some(MediaPosition(Duration::from_secs_f64(state.pos.max(0.0))));
            let _ = controls.set_playback(match (state.current.or(on.map(|r| r.id)), state.playing) {
                (None, _) => MediaPlayback::Stopped,
                (_, true) => MediaPlayback::Playing { progress },
                (_, false) => MediaPlayback::Paused { progress },
            });
        });
    }
}

/// 路径写成网址：汉字、空格这些都要换成 %XX，不然 Mac 认不出，封面出不来
fn address(path: &str) -> String {
    path.bytes().fold(String::with_capacity(path.len() + 16), |mut s, b| {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
        s
    })
}
