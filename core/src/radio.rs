//! 网络电台：只连用户自己填的地址，而且只在点了播放之后。
//! 一条线程边下边解码，放进一小段缓冲；音频线程只从缓冲里取，网慢了就先静一会儿，不会卡住。

use crate::net;
use rodio::{decoder::DecoderBuilder, Source};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    io::{self, BufReader, Read, Seek, SeekFrom},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex,
    },
    thread::sleep,
    time::Duration,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Station {
    pub id: u32,
    pub name: String,
    pub url: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stations {
    pub next_id: u32,
    pub all: Vec<Station>,
}

impl Stations {
    /// `id` 是 0 就新加一个。地址不像网址的不收。
    pub fn put(&mut self, id: u32, name: &str, url: &str) -> bool {
        let url = url.trim();
        let Some(rest) = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")) else { return false };
        if rest.is_empty() || rest.contains(char::is_whitespace) {
            return false;
        }
        let name = match name.trim() {
            "" => rest.split(['/', '?', ':']).next().unwrap_or(rest).to_string(),
            n => n.to_string(),
        };
        match self.all.iter_mut().find(|s| s.id == id) {
            Some(s) => (s.name, s.url) = (name, url.to_string()),
            None => {
                self.next_id += 1;
                self.all.push(Station { id: self.next_id, name, url: url.to_string() });
            }
        }
        true
    }
}

/// 开始出声前先攒这么多秒，断断续续时也重新攒
const FIRST: f64 = 1.5;
/// 最多攒这么多秒，满了就先不下
const FULL: f64 = 20.0;

pub struct Live {
    ring: Mutex<VecDeque<[f32; 2]>>,
    pub rate: u32,
    song: Mutex<String>,
    pub format: String,
    /// 正在攒，还没声音
    waiting: AtomicBool,
    stop: AtomicBool,
    dead: AtomicBool,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Live({} Hz)", self.rate)
    }
}

impl Live {
    pub fn song(&self) -> String {
        self.song.lock().map(|s| s.clone()).unwrap_or_default()
    }
    pub fn waiting(&self) -> bool {
        self.waiting.load(Relaxed)
    }
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
    /// 断了，而且攒下的也放完了
    pub fn over(&self) -> bool {
        self.dead.load(Relaxed) && self.waiting()
    }
}

/// 音频线程这头：一次取一小把，少碰锁。
pub struct Ear {
    live: Arc<Live>,
    hand: Vec<[f32; 2]>,
    at: usize,
}

impl Ear {
    pub fn new(live: Arc<Live>) -> Ear {
        Ear { live, hand: Vec::new(), at: 0 }
    }

    #[inline]
    pub fn frame(&mut self) -> Option<[f32; 2]> {
        if self.at == self.hand.len() {
            self.fill();
        }
        self.at += 1;
        Some(self.hand[self.at - 1])
    }

    fn fill(&mut self) {
        self.at = 0;
        self.hand.clear();
        let l = &self.live;
        if let Ok(mut ring) = l.ring.try_lock() {
            let need = if l.waiting() && !l.dead.load(Relaxed) { (l.rate as f64 * FIRST) as usize } else { 1 };
            if ring.len() >= need {
                let n = ring.len().min(512);
                self.hand.extend(ring.drain(..n));
                l.waiting.store(false, Relaxed);
                return;
            }
            l.waiting.store(true, Relaxed);
        }
        self.hand.resize(256, [0.0; 2]);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// 连不上，或者对方说不行
    Unreachable,
    /// 连上了，但格式放不了
    Unplayable,
}

/// 去掉夹在声音里的歌名信息，剩下纯声音。每 `every` 个字节夹一段。
struct Icy<R> {
    inner: R,
    every: usize,
    left: usize,
    at: u64,
    live: Arc<Mutex<String>>,
}

impl<R: Read> Icy<R> {
    fn note(&mut self) -> io::Result<()> {
        let mut n = [0u8];
        self.inner.read_exact(&mut n)?;
        let mut text = vec![0; n[0] as usize * 16];
        self.inner.read_exact(&mut text)?;
        if let Some(song) = song_of(&text) {
            if let Ok(mut s) = self.live.lock() {
                *s = song;
            }
        }
        self.left = self.every;
        Ok(())
    }
}

/// `StreamTitle='艺人 - 歌名';` 里的那一段
fn song_of(b: &[u8]) -> Option<String> {
    let text = match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::GBK.decode(b).0.into_owned(),
    };
    let rest = text.split_once("StreamTitle='")?.1;
    let end = rest.find("';").or_else(|| rest.rfind('\''))?;
    Some(rest[..end].trim().chars().take(200).collect())
}

impl<R: Read> Read for Icy<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.every > 0 && self.left == 0 {
            self.note()?;
        }
        let max = if self.every > 0 { self.left.min(buf.len()) } else { buf.len() };
        let n = self.inner.read(&mut buf[..max])?;
        self.left = self.left.saturating_sub(n);
        self.at += n as u64;
        Ok(n)
    }
}

/// 解码库要求能报位置；直播倒不回去，真要倒就说不行。
impl<R: Read> Seek for Icy<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match to {
            SeekFrom::Current(0) => Ok(self.at),
            SeekFrom::Start(n) if n == self.at => Ok(n),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }
}

/// 有些地址给的是一张单子（M3U、PLS），里面才是真的地址。
fn inner_url(text: &str) -> Option<String> {
    text.lines().map(|l| l.trim()).map(|l| if l.to_ascii_lowercase().starts_with("file") { l.split_once('=').map_or(l, |x| x.1).trim() } else { l }).find(|l| l.starts_with("http://") || l.starts_with("https://")).map(String::from)
}

/// 连上一个电台。能放才返回，之后在后台一直下，直到 `stop`。
pub fn tune(url: &str) -> Result<Arc<Live>, Trouble> {
    let mut url = url.to_string();
    for _ in 0..4 {
        let got = net::stream(&url).map_err(|_| Trouble::Unreachable)?;
        let kind = got.kind.to_lowercase();
        let path = url.split(['?', '#']).next().unwrap_or_default().to_lowercase();
        let sheet = kind.contains("mpegurl") || kind.contains("scpls") || path.ends_with(".m3u") || path.ends_with(".m3u8") || path.ends_with(".pls");
        if sheet && !kind.contains("audio/mpeg") || kind.contains("mpegurl") {
            let mut text = String::new();
            got.body.take(64 << 10).read_to_string(&mut text).map_err(|_| Trouble::Unplayable)?;
            // 一小段一小段切开的那种直播（HLS）放不了
            if text.contains("#EXT-X-") {
                return Err(Trouble::Unplayable);
            }
            url = inner_url(&text).ok_or(Trouble::Unplayable)?;
            continue;
        }
        return listen(got.body, got.every, &kind);
    }
    Err(Trouble::Unplayable)
}

fn listen(body: Box<dyn Read + Send + Sync>, every: usize, kind: &str) -> Result<Arc<Live>, Trouble> {
    let hint = match kind {
        k if k.contains("aac") => "aac",
        k if k.contains("ogg") => "ogg",
        k if k.contains("flac") => "flac",
        k if k.contains("wav") => "wav",
        _ => "mp3",
    };
    let song = Arc::new(Mutex::new(String::new()));
    let data = BufReader::with_capacity(8 << 10, Icy { inner: body, every, left: every, at: 0, live: song.clone() });
    let build = || DecoderBuilder::new().with_data(data).with_seekable(false).with_hint(hint).build().ok();
    let mut raw = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build)).ok().flatten().ok_or(Trouble::Unplayable)?;
    let (rate, channels) = (raw.sample_rate().get(), raw.channels().get() as usize);
    let live = Arc::new(Live {
        ring: Mutex::default(),
        rate,
        song: Mutex::default(),
        format: format!("{} {} kHz", hint.to_uppercase(), rate as f64 / 1000.0),
        waiting: AtomicBool::new(true),
        stop: AtomicBool::new(false),
        dead: AtomicBool::new(false),
    });
    let own = live.clone();
    let work = move || {
        let mut chunk = Vec::with_capacity(1024);
        'on: while !own.stop.load(Relaxed) {
            chunk.clear();
            while chunk.len() < 1024 {
                let Some(l) = raw.next() else { break 'on };
                let r = if channels > 1 { raw.next().unwrap_or(l) } else { l };
                raw.by_ref().take(channels.saturating_sub(2)).for_each(|_| {});
                chunk.push([l, r]);
            }
            let full = {
                let Ok(mut ring) = own.ring.lock() else { break };
                ring.extend(&chunk);
                ring.len() as f64 > rate as f64 * FULL
            };
            if let (Ok(new), Ok(mut old)) = (song.lock(), own.song.lock()) {
                if *new != *old {
                    old.clone_from(&new);
                }
            }
            while full && !own.stop.load(Relaxed) && own.ring.lock().is_ok_and(|r| r.len() as f64 > rate as f64 * FULL * 0.7) {
                sleep(Duration::from_millis(200));
            }
        }
        own.dead.store(true, Relaxed);
    };
    std::thread::Builder::new()
        .name("radio".into())
        .spawn(move || {
            let live = std::panic::AssertUnwindSafe(work);
            let _ = std::panic::catch_unwind(live);
        })
        .map_err(|_| Trouble::Unplayable)?;
    Ok(live)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_song_names() {
        let mut b = vec![1, 2, 3, 4, 2];
        let mut note = "StreamTitle='林溪 - It's 晚风';".as_bytes().to_vec();
        note.resize(48, 0);
        // 说明的长度按 16 字节一格记
        b[4] = (note.len() / 16) as u8;
        b.extend(note);
        b.extend([5, 6, 7, 8, 0, 9]);
        let live = Arc::new(Mutex::new(String::new()));
        let mut out = Vec::new();
        Icy { inner: &b[..], every: 4, left: 4, at: 0, live: live.clone() }.read_to_end(&mut out).unwrap();
        assert_eq!(out, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(*live.lock().unwrap(), "林溪 - It's 晚风");
    }

    #[test]
    fn stations_and_sheets() {
        let mut s = Stations::default();
        assert!(!s.put(0, "x", "file:///etc/passwd"));
        assert!(!s.put(0, "x", "http://"));
        assert!(s.put(0, " ", "https://radio.example:8000/a") && s.all[0].name == "radio.example");
        assert!(s.put(1, "晨间", "http://b.example/live") && s.all.len() == 1 && s.all[0].name == "晨间");
        assert_eq!(inner_url("[playlist]\nFile1=http://a/b\nTitle1=x").as_deref(), Some("http://a/b"));
        assert_eq!(inner_url("#EXTM3U\n#EXTINF:-1,x\nhttps://a/c").as_deref(), Some("https://a/c"));
    }
}
