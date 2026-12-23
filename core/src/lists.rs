//! 歌单：自己排的，和按条件自动更新的。导入导出用 M3U。

use crate::library::Track;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    pub id: u32,
    pub name: String,
    /// 放在哪个文件夹里，空的就是最外层
    pub folder: String,
    pub ids: Vec<u32>,
    /// 有条件的就是智能歌单，ids 自动算
    pub rule: Option<Rule>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// true 要全部满足，false 满足一条就行
    pub all: bool,
    pub tests: Vec<Test>,
    /// 最多几首，0 不限
    pub limit: usize,
    /// title、artist、added、last、plays、rating、year、secs、bpm、random，前面加 - 是倒序
    pub sort: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Test {
    pub field: String,
    /// has、not、is、more、less、within（最近几天）、before（几天以前）
    pub op: String,
    pub value: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lists {
    pub next_id: u32,
    pub all: Vec<List>,
}

pub struct Facts<'a> {
    pub now: u64,
    /// 比标准时间早几分钟
    pub zone: i32,
    pub bpm: &'a dyn Fn(u32) -> f32,
}

impl Test {
    fn pass(&self, t: &Track, f: &Facts) -> bool {
        let text = |s: &str| {
            let (s, v) = (crate::text::plain(s), crate::text::plain(&self.value));
            match self.op.as_str() {
                "is" => s == v,
                "not" => v.is_empty() || !s.contains(&v),
                _ => s.contains(&v),
            }
        };
        let want: f64 = self.value.trim().parse().unwrap_or(0.0);
        let number = |n: f64| match self.op.as_str() {
            "more" => n > want,
            "less" => n < want,
            "not" => n != want,
            _ => n == want,
        };
        let when = |at: u64| {
            let days = f.now.saturating_sub(at) as f64 / 86_400.0;
            match self.op.as_str() {
                "before" => at == 0 || days > want,
                _ => at > 0 && days <= want,
            }
        };
        // 没写年份、没听过节奏的不知道是多少，不能当成 0 去比大小
        let known = |n: f64| if n == 0.0 && self.op == "less" { false } else { number(n) };
        match self.field.as_str() {
            "title" => text(&t.title),
            "artist" => text(&t.artist),
            "album" => text(&t.album),
            "genre" => text(&t.genre),
            "format" => text(&t.format),
            "path" => text(&t.path.to_string_lossy()),
            "year" => known(t.year as f64),
            "secs" => number(t.secs / 60.0),
            "plays" => number(t.plays as f64),
            "skips" => number(t.skips as f64),
            "rating" => number(t.rating as f64),
            "bpm" => known((f.bpm)(t.id).round() as f64),
            "loved" => t.loved == (self.value != "no"),
            "added" => when(t.added),
            "last" => when(t.last),
            _ => true,
        }
    }
}

impl Rule {
    pub fn run(&self, tracks: &[Track], f: &Facts) -> Vec<u32> {
        let fits = |t: &&Track| {
            t.snooze <= f.now && (self.tests.is_empty() || if self.all { self.tests.iter().all(|x| x.pass(t, f)) } else { self.tests.iter().any(|x| x.pass(t, f)) })
        };
        let mut hit: Vec<&Track> = tracks.iter().filter(fits).collect();
        let (down, by) = self.sort.strip_prefix('-').map_or((false, self.sort.as_str()), |s| (true, s));
        let day = (f.now as i64 + f.zone as i64 * 60).div_euclid(86_400) as u64;
        let num = |t: &Track| match by {
            "added" => t.added as f64,
            "last" => t.last as f64,
            "plays" => t.plays as f64,
            "rating" => t.rating as f64,
            "year" => t.year as f64,
            "secs" => t.secs,
            "bpm" => (f.bpm)(t.id) as f64,
            // 随机的一天换一次，不然每听完一首就全乱了
            "random" => ((t.id as u64 ^ day.wrapping_mul(0x9e37_79b9)).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 20) as f64,
            _ => 0.0,
        };
        match by {
            "title" => hit.sort_by_cached_key(|t| crate::text::plain(&t.title)),
            "artist" => hit.sort_by_cached_key(|t| (crate::text::plain(&t.artist), crate::text::plain(&t.album), t.disc, t.no)),
            "" => {}
            _ => hit.sort_by(|a, b| num(a).total_cmp(&num(b))),
        }
        if down {
            hit.reverse();
        }
        if self.limit > 0 {
            hit.truncate(self.limit);
        }
        hit.iter().map(|t| t.id).collect()
    }
}

impl Lists {
    pub fn get(&mut self, id: u32) -> Option<&mut List> {
        self.all.iter_mut().find(|l| l.id == id)
    }

    pub fn make(&mut self, name: String, ids: Vec<u32>, rule: Option<Rule>) -> u32 {
        self.next_id += 1;
        self.all.push(List { id: self.next_id, name, ids, rule, ..List::default() });
        self.next_id
    }

    /// 加进去，已经有的不重复加。返回真的加了几首。
    pub fn put(&mut self, id: u32, ids: &[u32]) -> usize {
        let Some(l) = self.get(id).filter(|l| l.rule.is_none()) else { return 0 };
        let before = l.ids.len();
        for i in ids {
            if !l.ids.contains(i) {
                l.ids.push(*i);
            }
        }
        l.ids.len() - before
    }

    /// 重算智能歌单。返回有没有变。
    pub fn refresh(&mut self, tracks: &[Track], f: &Facts) -> bool {
        let mut changed = false;
        for l in &mut self.all {
            if let Some(r) = &l.rule {
                let ids = r.run(tracks, f);
                changed |= ids != l.ids;
                l.ids = ids;
            }
        }
        changed
    }
}

/// 整轨里的一首，另写一行记着从第几秒开始；别的软件会当成注释跳过
const START: &str = "#TAOYIN-START:";

/// 歌单里的一行：哪个文件，整轨的话从第几秒开始
pub type Row = (PathBuf, Option<f64>);

/// 歌单里的文件，和有几行没找到。
pub fn read_m3u(path: &Path) -> (Vec<Row>, usize) {
    let Ok(bytes) = std::fs::read(path) else { return (Vec::new(), 0) };
    let text = match std::str::from_utf8(&bytes) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
        Err(_) => encoding_rs::GBK.decode(&bytes).0.into_owned(),
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut out: Vec<Row> = Vec::new();
    let mut start = None;
    let mut lost = 0;
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(s) = l.strip_prefix(START) {
            start = s.trim().parse().ok().filter(|s: &f64| s.is_finite());
        }
        let local = l.strip_prefix("file://").map(|s| unescape(s.strip_prefix("localhost").unwrap_or(s)));
        if l.starts_with('#') || local.is_none() && l.contains("://") {
            continue;
        }
        let start = start.take();
        let l = local.as_deref().unwrap_or(l);
        // Mac 的文件名里可以有反斜杠，先照原样找，找不到再当成 Windows 的写法
        let p = Some(dir.join(l)).filter(|p| p.is_file()).unwrap_or_else(|| dir.join(l.replace('\\', "/")));
        if p.is_file() {
            out.push((p, start));
        } else {
            lost += 1;
        }
    }
    (out, lost)
}

/// file:// 地址里的 %E6%99%B4 换回字。Windows 的写法是 /C:/…，去掉最前面的斜杠
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    let s = String::from_utf8_lossy(&out).into_owned();
    if cfg!(windows) { s.trim_start_matches('/').into() } else { s }
}

pub fn write_m3u(path: &Path, tracks: &[&Track]) -> std::io::Result<()> {
    let mut out = String::from("#EXTM3U\n");
    let dir = path.parent().unwrap_or(Path::new(""));
    for t in tracks {
        let who = if t.artist.is_empty() { t.title.clone() } else { format!("{} - {}", t.artist, t.title) };
        // 在同一个文件夹底下的写相对路径，整个文件夹搬走也认得
        let p = t.path.strip_prefix(dir).unwrap_or(&t.path);
        out += &format!("#EXTINF:{},{}\n", t.secs.round() as i64, who.replace(['\n', '\r'], " "));
        if !t.whole() {
            out += &format!("{START}{}\n", t.start);
        }
        // 井号开头的文件名会被当成注释
        let p = p.display().to_string();
        out += &format!("{}{p}\n", if p.starts_with('#') { "./" } else { "" });
    }
    crate::store::put(path, out.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_pick_and_sort() {
        let now = 1_800_000_000;
        let t = |id: u32, artist: &str, plays, last_days: u64, year| Track { id, title: format!("t{id}"), artist: artist.into(), plays, last: if last_days == 0 { 0 } else { now - last_days * 86_400 }, year, loved: id == 3, ..Default::default() };
        let tracks = [t(1, "周杰倫", 5, 100, 2003), t(2, "Queen", 1, 2, 1975), t(3, "周杰伦", 9, 3, 2008), t(4, "Adele", 0, 0, 2015)];
        let bpm = |_: u32| 100.0;
        let f = Facts { now, zone: 0, bpm: &bpm };
        let test = |field: &str, op: &str, value: &str| Test { field: field.into(), op: op.into(), value: value.into() };
        let run = |all, tests, sort: &str, limit| Rule { all, tests, sort: sort.into(), limit }.run(&tracks, &f);
        assert_eq!(run(true, vec![test("artist", "has", "周杰伦")], "-plays", 0), [3, 1]);
        assert_eq!(run(true, vec![test("artist", "has", "周杰伦"), test("last", "before", "30")], "", 0), [1]);
        assert_eq!(run(false, vec![test("loved", "is", "yes"), test("year", "less", "1980")], "year", 0), [2, 3]);
        assert_eq!(run(true, vec![test("last", "within", "7")], "", 1), [2]);
        assert_eq!(run(true, vec![test("last", "before", "30")], "", 0), [1, 4]);
        assert_eq!(run(true, vec![], "-year", 2), [4, 3]);
    }

    #[test]
    fn m3u_round_trip() {
        let dir = std::env::temp_dir().join("taoyin-m3u-test");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let song = dir.join("sub/歌 1.mp3");
        std::fs::write(&song, b"x").unwrap();
        let t = Track { path: song.clone(), title: "歌".into(), artist: "人".into(), secs: 61.4, ..Default::default() };
        let m = dir.join("a.m3u8");
        write_m3u(&m, &[&t]).unwrap();
        assert!(std::fs::read_to_string(&m).unwrap().contains("#EXTINF:61,人 - 歌\nsub"));
        assert_eq!(read_m3u(&m), (vec![(song.clone(), None)], 0));
        let url: String = song.to_string_lossy().bytes().map(|b| if b.is_ascii_alphanumeric() || b"/.-_".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        std::fs::write(&m, format!("file://{url}\n没有这个.mp3\nhttp://a/b.mp3\n")).unwrap();
        assert_eq!(read_m3u(&m), (vec![(song, None)], 1));
    }
}
