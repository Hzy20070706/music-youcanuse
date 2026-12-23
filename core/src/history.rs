//! 收听记录：一次一行，只追加，存在本机。统计和推荐都从这里来。

use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const DAY: u64 = 86_400;

/// 听了一次。存成短短的数组：[歌, 什么时候, 听了几秒, 全长, 时区差几分钟]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listen(pub u32, pub u64, pub f32, pub f32, pub i32);

impl Listen {
    pub fn id(&self) -> u32 {
        self.0
    }
    pub fn at(&self) -> u64 {
        self.1
    }
    pub fn part(&self) -> f32 {
        if self.3 > 0.0 { (self.2 / self.3).min(1.0) } else { 0.0 }
    }
    /// 听过一半，或者听够 4 分钟，算听了一遍
    pub fn full(&self) -> bool {
        self.part() >= 0.5 || self.2 >= 240.0
    }
    /// 开头听了一点就切走
    pub fn skipped(&self) -> bool {
        self.2 < 30.0 && self.part() < 0.25
    }
    fn local(&self) -> i64 {
        self.1 as i64 + self.4 as i64 * 60
    }
    pub fn hour(&self) -> usize {
        (self.local().rem_euclid(DAY as i64) / 3600) as usize
    }
    /// 1970 年以来的第几天，按当时的时区
    pub fn day(&self) -> i64 {
        self.local().div_euclid(DAY as i64)
    }
}

#[derive(Default)]
pub struct History {
    path: PathBuf,
    pub all: Vec<Listen>,
}

impl History {
    pub fn load(path: &Path) -> History {
        // 中间有一段坏了，也别把其余的丢掉
        let bytes = fs::read(path).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        // 断电可能留下半行，跳过就好
        let all = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        // 从半行后面接着写，会连新的一起弄坏，先补个换行
        if bytes.last().is_some_and(|b| *b != b'\n') {
            let _ = fs::OpenOptions::new().append(true).open(path).and_then(|mut f| f.write_all(b"\n"));
        }
        History { path: path.to_path_buf(), all }
    }

    pub fn add(&mut self, l: Listen) -> std::io::Result<()> {
        self.all.push(l);
        let mut f = fs::OpenOptions::new().create(true).append(true).open(&self.path)?;
        writeln!(f, "{}", serde_json::to_string(&l)?)
    }

    pub fn clear(&mut self) {
        self.all.clear();
        let _ = fs::remove_file(&self.path);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub secs: f64,
    pub plays: usize,
    pub songs: usize,
    pub days: usize,
    /// (歌, 听了几遍)
    pub tracks: Vec<(u32, usize)>,
    /// (歌里随便一首, 听了几遍, 几秒)，界面从这首歌取名字
    pub artists: Vec<(u32, usize, f64)>,
    pub albums: Vec<(u32, usize, f64)>,
    pub hours: Vec<f64>,
    /// 最近几格的分钟数，最新的在最后；一格是一天还是一个月看 `step`
    pub bars: Vec<f64>,
    pub step: String,
    /// 连着听了几天
    pub streak: usize,
}

/// 最近三十天还好好听过的别的歌，最多八首。先一位艺人一首，尽量不重样。
/// 听腻了一首的时候给人看：想起自己其实听过这么多，那股腻劲会消下去。
pub fn lately<'a>(all: &[Listen], but: u32, now: u64, artist: impl Fn(u32) -> Option<&'a str>) -> Vec<u32> {
    let mut seen = std::collections::HashSet::from([but]);
    let songs: Vec<(u32, &str)> = all
        .iter()
        .rev()
        .filter(|l| l.at() + 30 * DAY > now && l.full() && seen.insert(l.id()))
        .filter_map(|l| Some((l.id(), artist(l.id())?)))
        .collect();
    let mut who = std::collections::HashSet::new();
    let (mut first, rest): (Vec<_>, Vec<_>) = songs.into_iter().partition(|(_, a)| a.is_empty() || who.insert(*a));
    first.extend(rest);
    first.into_iter().take(8).map(|x| x.0).collect()
}

/// `days` 是往回看几天，0 是全部。
pub fn stats<'a>(all: &'a [Listen], days: u64, now: u64, zone: i32, name: impl Fn(u32) -> Option<(&'a str, &'a str)>) -> Stats {
    let today = (now as i64 + zone as i64 * 60).div_euclid(DAY as i64);
    let list: Vec<&Listen> = all.iter().filter(|l| (days == 0 || l.day() > today - days as i64) && name(l.id()).is_some()).collect();
    let mut s = Stats { hours: vec![0.0; 24], ..Stats::default() };
    let mut tracks: HashMap<u32, usize> = HashMap::new();
    let mut artists: HashMap<&str, (u32, usize, f64)> = HashMap::new();
    let mut albums: HashMap<&str, (u32, usize, f64)> = HashMap::new();
    let mut by_day: HashMap<i64, f64> = HashMap::new();
    for l in &list {
        let secs = l.2 as f64;
        s.secs += secs;
        s.hours[l.hour()] += secs / 60.0;
        *by_day.entry(l.day()).or_default() += secs / 60.0;
        let n = l.full() as usize;
        s.plays += n;
        let Some((artist, album)) = name(l.id()) else { continue };
        if n > 0 {
            *tracks.entry(l.id()).or_default() += 1;
        }
        for (map, key) in [(&mut artists, artist), (&mut albums, album)] {
            if !key.is_empty() {
                let e = map.entry(key).or_insert((l.id(), 0, 0.0));
                (e.1, e.2) = (e.1 + n, e.2 + secs);
            }
        }
    }
    s.songs = list.iter().map(|l| l.id()).collect::<std::collections::HashSet<_>>().len();
    s.days = by_day.len();
    s.tracks = tracks.into_iter().collect();
    s.tracks.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    s.tracks.truncate(20);
    let top = |m: HashMap<&str, (u32, usize, f64)>| {
        let mut v: Vec<_> = m.into_values().collect();
        v.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        v.truncate(10);
        v
    };
    (s.artists, s.albums) = (top(artists), top(albums));
    // 一周、一个月按天看；再长就按 30 天一格
    let (n, width) = match days {
        1..=31 => (days as i64, 1),
        _ => (12, 30),
    };
    s.step = if width == 1 { "day" } else { "month" }.into();
    s.bars = (0..n).rev().map(|i| (0..width).map(|k| by_day.get(&(today - i * width - k)).copied().unwrap_or(0.0)).sum()).collect();
    let heard: std::collections::HashSet<i64> = all.iter().map(|l| l.day()).collect();
    let from = if heard.contains(&today) { today } else { today - 1 };
    s.streak = (0..).take_while(|i| heard.contains(&(from - i))).count();
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_what_was_heard() {
        let now = 1_800_000_000;
        let l = |id, ago: u64, secs, dur| Listen(id, now - ago, secs, dur, 540);
        assert!(l(1, 0, 130.0, 240.0).full() && !l(1, 0, 100.0, 240.0).full());
        assert!(l(1, 0, 10.0, 240.0).skipped() && !l(1, 0, 40.0, 240.0).skipped());
        let all = [l(1, 40 * DAY, 200.0, 200.0), l(1, DAY, 200.0, 200.0), l(2, DAY, 200.0, 200.0), l(1, 60, 200.0, 200.0), l(2, 30, 5.0, 200.0), l(9, 30, 200.0, 200.0)];
        let name = |id| match id { 1 => Some(("甲", "A")), 2 => Some(("乙", "B")), _ => None };
        let s = stats(&all, 7, now, 540, name);
        assert_eq!((s.plays, s.songs, s.days, s.streak), (3, 2, 2, 2));
        assert_eq!(s.tracks, [(1, 2), (2, 1)]);
        assert_eq!(s.artists[0], (1, 2, 400.0));
        assert_eq!(s.bars.len(), 7);
        assert!((s.bars.iter().sum::<f64>() * 60.0 - s.secs).abs() < 1e-6);
        assert_eq!(stats(&all, 0, now, 540, name).plays, 4);
    }

    #[test]
    fn lately_shows_different_artists_first() {
        let now = 1_800_000_000;
        let l = |id, days: u64, secs| Listen(id, now - days * DAY, secs, 200.0, 0);
        let all = [l(8, 31, 200.0), l(1, 9, 200.0), l(4, 8, 200.0), l(3, 7, 200.0), l(2, 6, 200.0), l(5, 5, 9.0), l(1, 4, 200.0), l(9, 3, 200.0), l(7, 2, 200.0)];
        let artist = |id| match id { 1 | 2 => Some("甲"), 3 => Some("乙"), 4 => None, _ => Some("") };
        assert_eq!(lately(&all, 7, now, artist), [9, 1, 3, 2]);
        assert!(lately(&[], 7, now, artist).is_empty());
    }

    #[test]
    fn survives_a_torn_line() {
        let p = std::env::temp_dir().join("taoyin-history-test");
        let _ = fs::remove_file(&p);
        let mut h = History::load(&p);
        h.add(Listen(3, 100, 1.5, 2.0, 0)).unwrap();
        fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b"[4,20").unwrap();
        assert_eq!(History::load(&p).all, [Listen(3, 100, 1.5, 2.0, 0)]);
    }
}
