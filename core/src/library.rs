//! 曲库：扫描文件夹、读标签、存封面。

use crate::cue;
use lofty::{
    config::WriteOptions,
    file::{AudioFile, TaggedFile, TaggedFileExt},
    picture::{MimeType, Picture, PictureType},
    prelude::{ItemKey, TagExt},
    tag::{Accessor, ItemValue, Tag, TagItem},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Mutex,
    },
};

pub const EXTENSIONS: &[&str] = &["mp3", "m4a", "aac", "flac", "wav", "ogg", "oga", "aif", "aiff", "opus", "ape", "wv", "dsf", "dff"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: u32,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub disc: u32,
    pub no: u32,
    pub secs: f64,
    /// 封面文件名（不带扩展名）；没有封面时界面自己画一张。
    pub cover: Option<String>,
    /// 例如 "FLAC 44.1 kHz"
    pub format: String,
    pub loved: bool,
    pub genre: String,
    pub year: u32,
    /// 什么时候加进来的，1970 年以来的秒数；下面的时间都一样
    pub added: u64,
    /// 几颗星，0 是没打分
    pub rating: u8,
    pub plays: u32,
    pub skips: u32,
    /// 上次听是什么时候，0 是还没听过
    pub last: u64,
    /// 到这个时间之前不推荐、随机也跳过；最大值是一直不要
    #[serde(with = "until")]
    pub snooze: u64,
    /// 是因为听腻了才收起来的，到时候要说一声它回来了
    pub tired: bool,
    /// 这首歌让我想起……自己写的一句话，只存在陶音里
    pub memo: String,
    /// CUE 分轨在文件里的起止；`end` 是 0 就是整个文件
    pub start: f64,
    pub end: f64,
    /// 在陶音里改过、没写进文件的，重读标签时不盖掉
    pub mine: bool,
    /// 播客的一集，不和歌混在一起
    pub talk: bool,
    /// 文件的修改时间和大小揉成的一个数。改名、搬家都不变，用来认出是同一个文件；0 是不知道
    pub mark: u64,
}

/// 界面里的数字装不下 u64 的最大值，“一直”写成 -1。
mod until {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_i64(if *v == u64::MAX { -1 } else { *v as i64 })
    }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<u64, D::Error> {
        i64::deserialize(d).map(|v| if v < 0 { u64::MAX } else { v as u64 })
    }
}

impl Track {
    /// 是不是占着整个文件
    pub fn whole(&self) -> bool {
        self.end == 0.0 && self.start == 0.0
    }
}

/// 读标签的方法改了就加一，老曲库会悄悄重读一遍
pub const TAGS: u32 = 3;

#[derive(Default, Serialize, Deserialize)]
pub struct Library {
    /// 用哪一版方法读的标签
    #[serde(default)]
    pub tags: u32,
    pub next_id: u32,
    pub tracks: Vec<Track>,
    /// 下载好的播客。和歌共用编号，能放、能排队，但歌单、推荐、统计都看不见它们
    #[serde(default)]
    pub talks: Vec<Track>,
    /// 加过的文件夹，以后自动看里面有没有新歌
    #[serde(default)]
    pub folders: Vec<PathBuf>,
    /// 移出曲库的文件，自动看的时候不再加回来
    #[serde(default)]
    pub hidden: Vec<PathBuf>,
    /// 说好要写进文件、还没写到的
    #[serde(default)]
    pub unwritten: Vec<u32>,
    /// 移出去的歌。以后又加回来，还是原来的编号，喜欢、打分、歌单、歌词都还在
    #[serde(default)]
    pub removed: Vec<Track>,
}

/// 加歌的结果
#[derive(Debug, Default, PartialEq)]
pub struct Added {
    /// 多了几首，移出过又回来的也算
    pub n: usize,
    /// 本来就有，只是文件改了名、搬了家，或者后来才有 CUE
    pub mended: Vec<u32>,
    /// 声音和原来不一样长了，以前听出来的不能再用
    pub stale: Vec<u32>,
    /// 从这个编号往后是头一次来的
    pub from: u32,
}

/// 认一首歌：哪个文件，从哪里开始
type Key = (PathBuf, u64);

fn key(t: &Track) -> Key {
    (t.path.clone(), t.start.to_bits())
}

fn mark(path: &Path) -> u64 {
    let Ok(m) = path.metadata() else { return 0 };
    let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
    // 界面里的数字最多装 53 位
    (at ^ m.len().wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xff51_afd7_ed55_8ccd) >> 11
}

/// 所在的硬盘没接上。这时文件打不开，不等于搬走了
fn away(path: &Path) -> bool {
    let disk = if cfg!(windows) {
        path.ancestors().last()
    } else {
        path.starts_with("/Volumes").then(|| path.ancestors().collect::<Vec<_>>()).and_then(|a| a.len().checked_sub(3).map(|i| a[i]))
    };
    disk.is_some_and(|d| !d.exists())
}

/// 移出过的那首，和现在这个位置上的是不是同一首。`01.mp3` 这种名字，后来放的可能是别的歌
fn same_song(old: &Track, new: &Track) -> bool {
    if old.mark != 0 && old.mark == new.mark {
        return true;
    }
    // 没写艺人的多半连歌名都是从文件名来的，名字一样说明不了什么
    let named = !new.artist.is_empty() || old.mark == 0 && !other_sound(old, new);
    named && (&old.title, &old.artist) == (&new.title, &new.artist) || old.mine && !other_sound(old, new)
}

/// 同一首歌重新读过：文件里的用新的，自己的喜欢、打分、次数留着。
fn renew(old: &Track, new: Track) -> Track {
    let mut t = Track {
        id: old.id,
        loved: old.loved,
        rating: old.rating,
        plays: old.plays,
        skips: old.skips,
        last: old.last,
        snooze: old.snooze,
        tired: old.tired,
        memo: old.memo.clone(),
        added: old.added,
        cover: new.cover.clone().or_else(|| old.cover.clone()),
        ..new
    };
    if old.mine {
        let o = old.clone();
        t = Track { title: o.title, artist: o.artist, album: o.album, genre: o.genre, year: o.year, disc: o.disc, no: o.no, cover: o.cover, mine: true, ..t };
    }
    t
}

fn other_sound(a: &Track, b: &Track) -> bool {
    (a.secs - b.secs).abs() > 0.05 || a.format != b.format
}

impl Library {
    pub fn get(&self, id: u32) -> Option<&Track> {
        // 编号只增不减，列表始终按编号有序
        self.tracks.binary_search_by_key(&id, |t| t.id).ok().map(|i| &self.tracks[i]).or_else(|| self.talks.iter().find(|t| t.id == id))
    }

    pub fn add(&mut self, mut tracks: Vec<Track>) -> Added {
        // 存不回去的（不是数、路径写不成文字）只要混进一个，整个曲库文件就废了
        tracks.retain(|t| t.path.to_str().is_some() && [t.start, t.end, t.secs].iter().all(|x| x.is_finite()));
        let mut out = Added { from: self.next_id + 1, ..Added::default() };
        let mut have: HashSet<Key> = self.tracks.iter().map(key).collect();
        self.cut(&tracks, &mut have, &mut out);
        tracks.retain(|t| !have.contains(&key(t)));
        let mut removed: HashMap<Key, Track> = self.removed.iter().map(|t| (key(t), t.clone())).collect();
        for t in &tracks {
            if removed.get(&key(t)).is_some_and(|old| !same_song(old, t)) {
                removed.remove(&key(t));
            }
        }
        let moved = self.moved(&tracks, &removed);
        let now = now();
        let mut back = HashSet::new();
        for mut t in tracks {
            let k = key(&t);
            if !have.insert(k.clone()) {
                continue;
            }
            if let Some(old) = moved.get(&k).and_then(|id| self.get_mut(*id)) {
                let new = renew(old, t);
                if other_sound(old, &new) {
                    out.stale.push(new.id);
                }
                out.mended.push(new.id);
                *old = new;
            } else if let Some(old) = removed.remove(&k) {
                if other_sound(&old, &t) {
                    out.stale.push(old.id);
                }
                back.insert(old.id);
                self.tracks.push(renew(&old, t));
                out.n += 1;
            } else {
                self.next_id += 1;
                t.id = self.next_id;
                t.added = now;
                self.tracks.push(t);
                out.n += 1;
            }
        }
        if !back.is_empty() {
            self.removed.retain(|t| !back.contains(&t.id));
            self.tracks.sort_by_key(|t| t.id);
        }
        out
    }

    /// 先加了整轨，后来才放 CUE：原来那一首变成第一首，不然第一首会被当成“本来就在”。
    fn cut(&mut self, tracks: &[Track], have: &mut HashSet<Key>, out: &mut Added) {
        let mut first: HashMap<&PathBuf, &Track> = HashMap::new();
        for t in tracks.iter().filter(|t| !t.whole()) {
            let f = first.entry(&t.path).or_insert(t);
            if t.start < f.start {
                *f = t;
            }
        }
        if first.is_empty() {
            return;
        }
        for t in self.tracks.iter_mut().filter(|t| t.whole()) {
            let Some(f) = first.get(&t.path).filter(|f| f.start == 0.0 || !have.contains(&key(f))) else { continue };
            have.remove(&key(t));
            *t = renew(&Track { mine: false, ..t.clone() }, (*f).clone());
            have.insert(key(t));
            out.mended.push(t.id);
            out.stale.push(t.id);
        }
    }

    /// 新来的里面，哪些其实是原来就有、只是文件改了名或搬了家的。原来的文件还在就不算。
    /// 正好对得上移出过的，只有确实是同一个文件才算搬来的。
    fn moved(&self, fresh: &[Track], removed: &HashMap<Key, Track>) -> HashMap<Key, u32> {
        let mut out = HashMap::new();
        if fresh.is_empty() || self.tracks.is_empty() {
            return out;
        }
        let name = |t: &Track| t.path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let song = |t: &Track| (t.title.clone(), t.artist.clone(), t.album.clone());
        let (mut by_name, mut by_song, mut by_mark) = (HashMap::<_, Vec<&Track>>::new(), HashMap::<_, Vec<&Track>>::new(), HashMap::<_, Vec<&Track>>::new());
        for t in &self.tracks {
            by_name.entry(name(t)).or_default().push(t);
            by_song.entry(song(t)).or_default().push(t);
            by_mark.entry(t.mark).or_default().push(t);
        }
        // 同一个文件换了大小写的，旧路径也打得开，要看它的真名
        let mut lost: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
        let mut used = HashSet::new();
        for t in fresh {
            let near = |o: &&&Track, by: f64| o.start == t.start && o.whole() == t.whole() && (o.secs - t.secs).abs() < by;
            let mut fits = |o: &Track| match lost.entry(o.path.clone()).or_insert_with(|| o.path.exists().then(|| tidy(&o.path))) {
                None => !away(&o.path),
                Some(real) => *real != o.path && *real == t.path,
            };
            // 最可靠的是同一个文件：修改时间、大小、长短都一样
            let mut same: Vec<&Track> = by_mark.get(&t.mark).filter(|_| t.mark != 0).into_iter().flatten().filter(|o| near(o, 0.002) && !used.contains(&o.id)).copied().filter(|o| fits(o)).collect();
            // 一批导出的文件可能连时间、大小都一样，那就还得名字对得上
            if same.len() > 1 {
                same.retain(|o| o.title == t.title || name(o) == name(t));
            }
            if same.is_empty() && removed.contains_key(&key(t)) {
                continue;
            }
            if same.is_empty() {
                // 不然名字和标签至少对上一样，长短也要一样
                let named = by_name.get(&name(t)).into_iter().flatten().filter(|o| !t.artist.is_empty() || o.mark == 0 || t.mark == 0).filter(|o| o.title == t.title || o.mine || tidy(&o.path) == t.path);
                let tagged = by_song.get(&song(t)).into_iter().flatten().filter(|_| !t.artist.is_empty());
                same = named.chain(tagged).filter(|o| near(o, 0.05) && !used.contains(&o.id)).copied().filter(|o| fits(o)).collect();
            }
            // 好几首都像，挑路径最像的
            let alike = |o: &Track| o.path.iter().rev().zip(t.path.iter().rev()).take_while(|(a, b)| a.eq_ignore_ascii_case(b)).count();
            if let Some(o) = same.into_iter().max_by_key(|o| (alike(o), std::cmp::Reverse(o.id))) {
                used.insert(o.id);
                out.insert(key(t), o.id);
            }
        }
        out
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Track> {
        self.tracks.binary_search_by_key(&id, |t| t.id).ok().map(|i| &mut self.tracks[i])
    }

    pub fn add_talk(&mut self, t: Track) -> u32 {
        self.next_id += 1;
        self.talks.push(Track { id: self.next_id, added: now(), talk: true, ..t });
        self.next_id
    }

    /// 编号至少从这里往后给。换用旧备份之后，歌单、歌词、收听记录里还记着后来的编号，不能再发给别的歌。
    /// 大得离谱的是坏数据，不理。
    pub fn reserve(&mut self, used: impl Iterator<Item = u32>) {
        self.next_id = used.filter(|x| *x < u32::MAX / 2).fold(self.next_id, u32::max);
    }

    /// 重读过标签：只换标签里的内容，喜欢、次数这些不动。`keep` 说哪些别碰。
    /// 返回变了几首，和哪些换成了另一段声音。
    pub fn refresh(&mut self, fresh: Vec<Track>, keep: impl Fn(&Track) -> bool) -> (usize, Vec<u32>) {
        let mut by: HashMap<PathBuf, Track> = fresh.into_iter().filter(|t| t.whole()).map(|t| (t.path.clone(), t)).collect();
        let mut n = 0;
        let mut stale = Vec::new();
        for t in &mut self.tracks {
            let Some(f) = t.whole().then(|| by.remove(&t.path)).flatten() else { continue };
            if other_sound(t, &f) {
                stale.push(t.id);
            }
            if keep(t) {
                (t.secs, t.format, t.mark) = (f.secs, f.format, f.mark);
                continue;
            }
            let new = Track {
                title: f.title,
                artist: f.artist,
                album: f.album,
                genre: f.genre,
                year: f.year,
                disc: f.disc,
                no: f.no,
                secs: f.secs,
                format: f.format,
                mark: f.mark,
                // 上网找来的封面文件里没有，别弄丢
                cover: f.cover.or_else(|| t.cover.clone()),
                mine: false,
                ..t.clone()
            };
            // 这个位置上换成了另一首歌：写给原来那首的话、收没收起来，都不跟过来
            let other = other_sound(t, &new) && new.title != t.title && new.artist != t.artist;
            let new = if other { Track { memo: String::new(), snooze: 0, tired: false, ..new } } else { new };
            if new != *t {
                *t = new;
                n += 1;
            }
        }
        (n, stale)
    }

    /// 移出曲库，返回移出了哪些编号。歌记在 `removed` 里，随时能放回来。
    pub fn remove(&mut self, ids: &HashSet<u32>) -> Vec<u32> {
        let (out, stay): (Vec<Track>, Vec<Track>) = std::mem::take(&mut self.tracks).into_iter().partition(|t| ids.contains(&t.id));
        self.tracks = stay;
        let keys: HashSet<Key> = out.iter().map(key).collect();
        self.removed.retain(|t| !keys.contains(&key(t)));
        self.hidden.extend(out.iter().map(|t| t.path.clone()));
        let ids = out.iter().map(|t| t.id).collect();
        self.removed.extend(out);
        ids
    }

    /// 自己动手加的：记住文件夹，之前移出过的也算重新想要。
    pub fn follow(&mut self, paths: &[PathBuf]) {
        for path in paths.iter().map(|p| tidy(p)) {
            self.hidden.retain(|h| !h.starts_with(&path));
            if path.is_dir() && !self.folders.iter().any(|f| path.starts_with(f)) {
                self.folders.retain(|f| !f.starts_with(&path));
                self.folders.push(path);
            }
        }
    }

    pub fn love(&mut self, id: u32) -> Option<bool> {
        let i = self.tracks.binary_search_by_key(&id, |t| t.id).ok()?;
        self.tracks[i].loved ^= true;
        Some(self.tracks[i].loved)
    }

    /// 撤销移出，编号不变。期间已经加回来的，不在 `removed` 里，不会重复。
    pub fn put_back(&mut self, ids: &HashSet<u32>) {
        // 那个位置上后来放了别的歌的，也不放回来，不然一个文件会变成两首
        let have: HashSet<Key> = self.tracks.iter().map(key).collect();
        let (back, stay): (Vec<Track>, Vec<Track>) = std::mem::take(&mut self.removed).into_iter().partition(|t| ids.contains(&t.id) && !have.contains(&key(t)));
        self.removed = stay;
        let paths: HashSet<&PathBuf> = back.iter().map(|t| &t.path).collect();
        self.hidden.retain(|h| !paths.contains(h));
        self.tracks.extend(back);
        self.tracks.sort_by_key(|t| t.id);
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn is_audio(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    // "._xxx" 是 macOS 在外接盘上留下的附属文件，不是音乐
    !name.starts_with("._") && !name.starts_with(".taoyin-") && EXTENSIONS.contains(&ext.as_str())
}

/// 同一个文件只认一种写法。Windows 的 canonicalize 会加上 `\\?\` 前缀，别处认不出来，所以只补成绝对路径。
pub fn tidy(path: &Path) -> PathBuf {
    let tidy = if cfg!(windows) { std::path::absolute(path) } else { path.canonicalize() };
    tidy.unwrap_or_else(|_| path.to_path_buf())
}

/// 加过的文件夹里有哪些没见过的文件；还有哪些歌的文件不在了。
/// 整个文件夹都不在（硬盘没接）时，不说里面的歌不在了。`settled` 表示刚写过的文件先不碰，可能还没拷完。
pub fn look(folders: &[PathBuf], known: &[(u32, PathBuf)], skip: &HashSet<PathBuf>, settled: bool) -> (Vec<PathBuf>, Vec<u32>) {
    let have: HashSet<&PathBuf> = known.iter().map(|(_, p)| p).collect();
    let ready = |p: &PathBuf| {
        !settled || p.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|t| t.as_secs() >= 5)
    };
    let fresh = collect(folders).into_iter().filter(|p| !have.contains(p) && !skip.contains(p) && ready(p)).collect();
    let here: Vec<&PathBuf> = folders.iter().filter(|f| f.is_dir()).collect();
    let gone = known.iter().filter(|(_, p)| here.iter().any(|f| p.starts_with(f)) && !p.exists()).map(|(id, _)| *id).collect();
    (fresh, gone)
}

/// 把拖进来的文件和文件夹展开成音频文件列表。
pub fn collect(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .iter()
        .flat_map(|p| walkdir::WalkDir::new(p).follow_links(true).sort_by_file_name())
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && is_audio(e.path()))
        .map(|e| tidy(e.path()))
        .filter(|p| seen.insert(p.clone()))
        .collect()
}

/// 并行读标签。返回读好的歌和读不了的文件数。
pub fn scan(files: &[PathBuf], covers: &Path, progress: impl Fn(usize) + Sync) -> (Vec<Track>, usize) {
    let _ = fs::create_dir_all(covers);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let found = Mutex::new(Vec::with_capacity(files.len()));
    let art = Mutex::new(HashSet::new());
    let sheets = sheets(files);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 6);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Relaxed);
                let Some(path) = files.get(i) else { break };
                // 个别坏文件会让解析库 panic，隔离开，不影响其他歌
                let read = std::panic::catch_unwind(|| read(path, covers, &art)).ok().flatten();
                if let Some(track) = read {
                    let list = match sheets.get(&same(path)) {
                        Some(parts) => parts.iter().map(|p| split(&track, p)).collect(),
                        None => vec![track],
                    };
                    found.lock().unwrap_or_else(|e| e.into_inner()).push((i, list));
                }
                progress(done.fetch_add(1, Relaxed) + 1);
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_else(|e| e.into_inner());
    found.sort_by_key(|(i, _)| *i);
    let bad = files.len() - found.len();
    (found.into_iter().flat_map(|(_, t)| t).collect(), bad)
}

/// 比较用的写法。Mac 上 `tidy` 已经换成磁盘上的真名；Windows 不分大小写，要自己抹平。
fn same(path: &Path) -> PathBuf {
    if cfg!(windows) { path.to_string_lossy().to_lowercase().into() } else { path.to_path_buf() }
}

/// 这些文件旁边有没有 CUE，把一整轨切成好几首。
fn sheets(files: &[PathBuf]) -> HashMap<PathBuf, Vec<cue::Part>> {
    let dirs: HashSet<&Path> = files.iter().filter_map(|f| f.parent()).collect();
    let mut out: HashMap<PathBuf, Vec<cue::Part>> = HashMap::new();
    for entry in dirs.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue")) {
            let mut by: HashMap<PathBuf, Vec<cue::Part>> = HashMap::new();
            for part in cue::read(&p) {
                by.entry(part.file.clone()).or_default().push(part);
            }
            for (file, parts) in by {
                // 每首各有一个文件的，标签自己就够了
                if parts.len() > 1 {
                    // CUE 里的写法和磁盘上的可能不一样：é 有两种编码，大小写也常对不上
                    out.entry(same(&tidy(&file))).or_insert(parts);
                }
            }
        }
    }
    out
}

fn split(whole: &Track, p: &cue::Part) -> Track {
    let or = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { a.to_string() };
    let end = if p.end > 0.0 { p.end } else { whole.secs };
    Track {
        title: or(&p.title, &format!("{} {}", whole.title, p.no)),
        artist: or(&p.artist, &whole.artist),
        album: or(&p.album, &whole.album),
        genre: or(&p.genre, &whole.genre),
        year: if p.year > 0 { p.year } else { whole.year },
        no: p.no,
        start: p.start,
        end,
        secs: (end - p.start).max(0.1),
        ..whole.clone()
    }
}

/// 要改的标签，没写的不动。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub no: Option<u32>,
    pub disc: Option<u32>,
    /// 换成这张图片当封面
    pub cover: Option<PathBuf>,
    /// 歌名里的这段换成那段
    pub swap: Option<(String, String)>,
}

impl Edit {
    pub fn apply(&self, t: &mut Track) {
        if let Some((from, to)) = self.swap.as_ref().filter(|s| !s.0.is_empty()) {
            if t.title.contains(from) {
                t.title = t.title.replace(from, to).trim().to_string();
            }
        }
        for (to, from) in [(&mut t.title, &self.title), (&mut t.artist, &self.artist), (&mut t.album, &self.album), (&mut t.genre, &self.genre)] {
            if let Some(v) = from {
                *to = v.trim().to_string();
            }
        }
        for (to, from) in [(&mut t.year, self.year), (&mut t.no, self.no), (&mut t.disc, self.disc)] {
            if let Some(v) = from {
                *to = v;
            }
        }
    }
}

/// 把改动写进音乐文件。先在旁边的副本上写，确认写好的还能读，再换上去，中途出错原文件不受影响。
/// 一次只写一个文件：两边同时改同一首，会把副本写花，还可能丢掉先写的那份。
pub fn write_tags(path: &Path, edit: &Edit) -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    let copy = path.with_file_name(format!(".taoyin-{}-{}.{ext}", std::process::id(), COUNT.fetch_add(1, Relaxed)));
    let work = || -> Result<(), Box<dyn std::error::Error>> {
        if locked(path) {
            return Err("文件被锁定了".into());
        }
        fs::copy(path, &copy)?;
        let file = open_tags(&copy).ok_or("标签读不了")?;
        let secs = file.properties().duration();
        let kind = file.primary_tag_type();
        let mut tag = file.primary_tag().or_else(|| file.first_tag()).cloned().unwrap_or_else(|| Tag::new(kind));
        if tag.tag_type() != kind {
            tag.re_map(kind);
        }
        // 和文件里已经一样的不写：曲库里只留了第一位艺人、第一个流派和年份，照着写回去会丢掉其余的
        let now = said(&tag);
        let text = |v: &Option<String>, now: &str| v.clone().filter(|v| v.trim() != now);
        let edit = &Edit {
            title: text(&edit.title, &now.title),
            artist: text(&edit.artist, &now.artist),
            album: text(&edit.album, &now.album),
            genre: text(&edit.genre, &now.genre),
            year: edit.year.filter(|y| *y != now.year),
            no: edit.no.filter(|n| *n != now.no),
            disc: edit.disc.filter(|n| *n != now.disc),
            ..edit.clone()
        };
        for (key, v) in [
            (ItemKey::TrackTitle, &edit.title),
            (ItemKey::TrackArtist, &edit.artist),
            (ItemKey::AlbumTitle, &edit.album),
            (ItemKey::Genre, &edit.genre),
        ] {
            if let Some(v) = v {
                tag.remove_key(key);
                if !v.trim().is_empty() {
                    tag.insert_text(key, v.trim().to_string());
                }
            }
        }
        // 没改的那几项如果是乱码（GBK 当成 Latin-1 存的），一起写成对的。照抄回去的话，别的播放器就再也认不出来了
        let mut fixed = Vec::new();
        for key in [ItemKey::TrackTitle, ItemKey::TrackArtist, ItemKey::AlbumTitle, ItemKey::AlbumArtist, ItemKey::Genre, ItemKey::Composer, ItemKey::Lyricist, ItemKey::Comment, ItemKey::UnsyncLyrics, ItemKey::Lyrics] {
            let was: Vec<String> = tag.get_strings(key).map(str::to_string).collect();
            let now: Vec<String> = was.iter().map(|s| repair(s)).collect();
            if was != now {
                fixed.push((key, now));
            }
        }
        // 写进文件就改不回来了，只有一两个字的不敢认，照原样留着
        if fixed.iter().flat_map(|(_, v)| v).flat_map(|s| s.chars()).filter(|c| !c.is_ascii()).count() > 2 {
            for (key, now) in fixed {
                tag.remove_key(key);
                for s in now {
                    tag.push(TagItem::new(key, ItemValue::Text(s)));
                }
            }
        }
        if let Some(y) = edit.year {
            tag.remove_key(ItemKey::Year);
            tag.remove_key(ItemKey::RecordingDate);
            if y > 0 {
                tag.insert_text(ItemKey::RecordingDate, y.to_string());
            }
        }
        match edit.no {
            Some(0) => tag.remove_track(),
            Some(n) => tag.set_track(n),
            None => {}
        }
        match edit.disc {
            Some(0) => tag.remove_disk(),
            Some(n) => tag.set_disk(n),
            None => {}
        }
        if let Some(p) = &edit.cover {
            let bytes = fs::read(p)?;
            let mime = if bytes.starts_with(b"\x89PNG") { MimeType::Png } else { MimeType::Jpeg };
            tag.remove_picture_type(PictureType::CoverFront);
            tag.push_picture(Picture::unchecked(bytes).pic_type(PictureType::CoverFront).mime_type(mime).build());
        }
        tag.save_to_path(&copy, WriteOptions::default())?;
        let again = open_tags(&copy).ok_or("标签读不了")?.properties().duration();
        if again.abs_diff(secs).as_millis() > 500 {
            return Err("写完之后长度变了".into());
        }
        // 文件头对了不等于声音没坏，两边都解出来比一遍
        if !same_sound(path, &copy) {
            return Err("写完之后声音变了".into());
        }
        // Windows 上只读方式打开的文件不能落盘
        fs::OpenOptions::new().write(true).open(&copy)?.sync_all()?;
        fs::rename(&copy, path)?;
        Ok(())
    };
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| Err("标签写不了".into()));
    done.map_err(|e| {
        let _ = fs::remove_file(&copy);
        e.to_string()
    })
}

/// 在访达里勾了“已锁定”的。复制出来的副本也带着锁，删都删不掉，所以先看一眼。
#[cfg(target_os = "macos")]
fn locked(path: &Path) -> bool {
    use std::os::macos::fs::MetadataExt;
    path.metadata().is_ok_and(|m| m.st_flags() & 0x0002_0002 != 0)
}

#[cfg(not(target_os = "macos"))]
fn locked(_: &Path) -> bool {
    false
}

/// 两个文件解出来是不是同一段声音。结尾留 50 毫秒的余地：有的格式会把后面的标签也解出一两帧来。
fn same_sound(a: &Path, b: &Path) -> bool {
    use crate::decode::Frames;
    let (mut a, mut b) = match (Frames::open(a, 0.0, 0.0), Frames::open(b, 0.0, 0.0)) {
        (Ok(a), Ok(b)) => (a, b),
        // 本来就放不了的，没有声音可比
        (Err(_), Err(_)) => return true,
        _ => return false,
    };
    if (a.rate, a.channels) != (b.rate, b.channels) {
        return false;
    }
    let mut off = 0;
    loop {
        match (a.frame(), b.frame()) {
            (None, None) => return true,
            (x, y) if off > 0 || x != y => off += 1,
            _ => {}
        }
        if off > a.rate / 20 {
            return false;
        }
    }
}

/// 标签里写的，乱码已经还原。没写的是空的
fn said(tag: &Tag) -> Track {
    let text = |v: Option<std::borrow::Cow<str>>| v.map(|s| repair(s.trim_matches(['\0', ' ', '\n'])).trim().to_string()).unwrap_or_default();
    Track {
        title: text(tag.title()),
        artist: text(tag.artist()),
        album: text(tag.album()),
        genre: text(tag.genre()),
        year: [ItemKey::RecordingDate, ItemKey::Year, ItemKey::OriginalReleaseDate].iter().find_map(|k| tag.get_string(*k)).and_then(|s| s.get(..4)?.parse().ok()).unwrap_or(0),
        no: tag.track().unwrap_or(0),
        disc: tag.disk().unwrap_or(0),
        ..Track::default()
    }
}

fn read(path: &Path, covers: &Path, art: &Mutex<HashSet<String>>) -> Option<Track> {
    let Some(file) = open_tags(path) else { return bare(path) };
    let props = file.properties();
    let mp3 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
    // 没写总长的 MP3，标签库只看第一帧来猜，变码率的会差出好几倍，自己数一遍
    let secs = mp3.then(|| crate::mpeg::count(path)).flatten().unwrap_or_else(|| props.duration().as_secs_f64());
    // 文件头坏了，会读出几百年那么长
    if !(secs > 0.0 && secs < 7.0 * 86400.0) {
        return None;
    }
    let tag = file.primary_tag().or_else(|| file.first_tag()).map(said).unwrap_or_default();
    let (mut title, mut artist, mut no) = (tag.title, tag.artist, 0);
    if title.is_empty() {
        let (n, a, t) = from_name(path)?;
        no = n;
        title = t;
        if artist.is_empty() {
            artist = a;
        } else {
            title = path.file_stem()?.to_string_lossy().into_owned();
        }
    }
    let ext = path.extension()?.to_string_lossy().to_uppercase();
    let khz = props.sample_rate().unwrap_or(0) as f32 / 1000.0;
    Some(Track {
        id: 0,
        path: path.to_path_buf(),
        title,
        artist,
        album: tag.album,
        disc: tag.disc,
        no: if tag.no > 0 { tag.no } else { no },
        secs,
        cover: cover(&file, path, covers, art),
        format: if khz >= 1000.0 { format!("{ext} {:.1} MHz", khz / 1000.0) } else if khz > 0.0 { format!("{ext} {khz} kHz") } else { ext },
        genre: tag.genre,
        year: tag.year,
        mark: mark(path),
        ..Track::default()
    })
}

/// 没有标签的，从“艺人 - 歌名”这种文件名里认。前面有曲号的，曲号另外拿出来。
fn from_name(path: &Path) -> Option<(u32, String, String)> {
    let stem = path.file_stem()?.to_string_lossy();
    let (no, rest) = numbered(&stem).unwrap_or((0, &stem));
    Some(match rest.split_once(" - ") {
        Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() && !a.trim().chars().all(|c| c.is_ascii_digit()) => (no, a.trim().into(), t.trim().into()),
        _ => (no, String::new(), rest.into()),
    })
}

/// "01. 晴天"、"01 - 晴天"、"01 晴天"、"1-03 晴天"。"99 Luftballons" 这种歌名自己带数字的不碰。
fn numbered(stem: &str) -> Option<(u32, &str)> {
    let cut = |s: &str| s.find(|c: char| !c.is_ascii_digit()).filter(|n| (1..=2).contains(n));
    let n = cut(stem)?;
    let (mut digits, mut rest) = stem.split_at(n);
    if let Some(more) = rest.strip_prefix('-') {
        // 第几张-第几首
        let n = cut(more).filter(|n| more[*n..].starts_with([' ', '.']))?;
        (digits, rest) = more.split_at(n);
    } else if !(rest.starts_with(['.', '、', '_']) || rest.starts_with(" - ") || rest.starts_with(' ') && digits.starts_with('0')) {
        return None;
    }
    let name = rest.trim_start_matches(['.', '、', '_', ' ', '-']);
    (!name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit())).then(|| (digits.parse().unwrap_or(0), name))
}

/// `.ogg` 里装的也可能是 Opus，按扩展名读不出来就看内容。
pub fn open_tags(path: &Path) -> Option<TaggedFile> {
    lofty::read_from_path(path).ok().or_else(|| lofty::probe::Probe::open(path).ok()?.guess_file_type().ok()?.read().ok())
}

/// 标签库不认的格式（DFF），或者标签坏得读不了的：只有文件名和时长。
fn bare(path: &Path) -> Option<Track> {
    let mp3 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
    let plain = || {
        let skip = lofty::config::ParseOptions::new().read_tags(false);
        Some(lofty::probe::Probe::open(path).ok()?.options(skip).read().ok()?.properties().duration().as_secs_f64())
    };
    let secs = crate::more::secs(path).or_else(plain).or_else(|| if mp3 { crate::mpeg::measure(path) } else { None }).filter(|s| *s > 0.0 && *s < 7.0 * 86400.0)?;
    let (no, artist, title) = from_name(path)?;
    let ext = path.extension()?.to_string_lossy().to_uppercase();
    Some(Track { path: path.to_path_buf(), title, artist, no, secs, format: ext, mark: mark(path), ..Track::default() })
}

/// 老的中文 MP3 常把 GBK 字节标成 Latin-1，读出来是 "ÖÐÎÄ" 这样的乱码，这里还原。
/// 只有高位字节总是成对出现时才动手，免得误伤 "Beyoncé" 这类正常的西文。
fn repair(s: &str) -> String {
    let bytes: Option<Vec<u8>> = s.chars().map(|c| u8::try_from(c as u32).ok()).collect();
    let Some(bytes) = bytes else { return s.into() };
    if bytes.is_ascii() || western(&bytes) {
        return s.into();
    }
    let paired = bytes.split(|b| *b < 0x80).all(|r| r.len() % 2 == 0 && r.iter().all(|b| *b >= 0xA1));
    let (fixed, _, bad) = encoding_rs::GBK.decode(&bytes);
    if bad || !(paired || wide(&bytes) && fixed.chars().all(|c| c.is_ascii() || matches!(c, '\u{b7}' | '\u{2010}'..='\u{2027}' | '\u{3000}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ff01}'..='\u{ff5e}'))) {
        return s.into();
    }
    fixed.into_owned()
}

/// 重音字母挨着普通字母，而且没有一个字节不像西文：Construção、Jää、¿Él 这些两个重音字母连着的，成对不等于中文。
fn western(b: &[u8]) -> bool {
    let letter = |b: u8| b >= 0xc0 && b != 0xd7 && b != 0xf7;
    let high = |b: &u8| *b >= 0x80;
    // 只有孤零零一对，旁边又有西文单词的，也当西文
    let lone = b.iter().filter(|b| high(b)).count() < 3 && b.iter().any(u8::is_ascii_alphabetic);
    b.iter().filter(|b| high(b)).all(|b| letter(*b) || matches!(b, 0xa1 | 0xab | 0xbb | 0xbf))
        && (lone || b.windows(2).any(|w| high(&w[0]) && w[1].is_ascii_alphabetic() || w[0].is_ascii_alphabetic() && high(&w[1])))
}

/// “飄洋過海”这些字的后一半常落在字母上，光看高位字节认不出来。
/// 要求每个词从头到尾都是一对一对的，一个多余的字母都没有："Don’t"、"Motörhead" 就不会被当成中文。
fn wide(b: &[u8]) -> bool {
    let (mut pairs, mut high, mut odd) = (0, 0, false);
    let mut i = 0;
    // 这个词里有没有成对的、有没有落单的字母
    let mut word = (false, false);
    while i < b.len() {
        match (b[i], b.get(i + 1)) {
            (0..=0x3f, _) => word = (false, false),
            (0x40..=0x7f, _) => word.1 = true,
            (0x81..=0xfe, Some(0x40..=0x7e | 0x80..=0xfe)) => {
                pairs += 1;
                high += (b[i + 1] >= 0x80) as usize;
                // 西文里用不到的字节。省略号、弯引号、破折号这些不算
                let rare = |b: u8| (0x81..0xa0).contains(&b) && !matches!(b, 0x82 | 0x84 | 0x85 | 0x8b | 0x91..=0x97 | 0x99 | 0x9b);
                odd |= rare(b[i]) || rare(b[i + 1]);
                word.0 = true;
                i += 1;
            }
            _ => return false,
        }
        if word == (true, true) {
            return false;
        }
        i += 1;
    }
    high > 0 && (pairs > 1 || odd)
}

/// 取内嵌封面，没有就找同目录的 cover/folder 图片。存成大小两张 JPEG。
fn cover(file: &TaggedFile, path: &Path, dir: &Path, art: &Mutex<HashSet<String>>) -> Option<String> {
    let pictures = || file.tags().iter().flat_map(|t| t.pictures());
    let bytes = match pictures().find(|p| p.pic_type() == PictureType::CoverFront).or_else(|| pictures().next()) {
        Some(p) => p.data().to_vec(),
        None => ["cover.jpg", "cover.png", "folder.jpg", "folder.png", "Cover.jpg", "Folder.jpg"]
            .iter()
            .find_map(|n| fs::read(path.parent()?.join(n)).ok())?,
    };
    save_cover(&bytes, dir, art)
}

/// 存成大小两张，返回名字。
pub fn save_cover(bytes: &[u8], dir: &Path, art: &Mutex<HashSet<String>>) -> Option<String> {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
    let name = format!("{hash:016x}");
    let known = |add: bool| {
        let mut art = art.lock().unwrap_or_else(|e| e.into_inner());
        if add { art.insert(name.clone()) } else { art.contains(&name) }
    };
    if known(false) || dir.join(format!("{name}.jpg")).exists() {
        return Some(name);
    }
    let img = image::load_from_memory(bytes).ok()?;
    let write = |size: u32, to: String| -> Option<()> {
        let small = if img.width().max(img.height()) > size { img.thumbnail(size, size) } else { img.clone() };
        let mut out = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86);
        small.to_rgb8().write_with_encoder(enc).ok()?;
        crate::store::put(&dir.join(to), &out).ok()
    };
    write(112, format!("{name}-s.jpg"))?;
    write(720, format!("{name}.jpg"))?;
    known(true);
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_gbk_but_not_latin() {
        let (bytes, _, _) = encoding_rs::GBK.encode("晴天 - 周杰伦");
        let broken: String = bytes.iter().map(|b| *b as char).collect();
        assert_ne!(broken, "晴天 - 周杰伦");
        assert_eq!(repair(&broken), "晴天 - 周杰伦");
        for s in ["爱很简单", "陶喆", "飄洋過海來看你", "李宗盛", "讓我歡喜讓我憂", "周華健", "囍", "周杰伦 - 髒手指", "愛 Love"] {
            let (bytes, _, _) = encoding_rs::GBK.encode(s);
            assert_eq!(repair(&bytes.iter().map(|b| *b as char).collect::<String>()), s);
        }
        for ok in ["Beyoncé", "Motörhead", "Sigur Rós – Hoppípolla", "plain", "已经是中文", "", "Ça va", "Où es-tu", "Ñu", "Don\u{92}t Cry", "I\u{92}m", "Rock \u{91}n\u{92} Roll", "\u{93}Heroes\u{94}", "Für Elise", "Café Ñandú", "Édith Piaf", "Ænima", "Årabrot", "Déjà Vu", "À la carte", "Construção", "Ação", "Ações", "Jää", "Jäätyneet", "Pääskynen", "Créée", "¿Él", "Þú og ég", "Þó ég", "Þú ein", "Öö on", "À\u{85}", "\u{85}É", "É\u{97}"] {
            assert_eq!(repair(ok), ok);
        }
    }

    #[test]
    fn unplugged_disks() {
        if cfg!(target_os = "macos") {
            assert!(away(Path::new("/Volumes/没有这块盘/歌/a.mp3")));
        }
        assert!(!away(&std::env::temp_dir().join("没有这个文件.mp3")));
    }

    #[test]
    fn names_with_numbers() {
        let of = |s: &str| from_name(Path::new(&format!("/x/{s}.mp3"))).unwrap();
        let want = |n: u32, a: &str, t: &str| (n, a.to_string(), t.to_string());
        for s in ["01 - 晴天", "01. 晴天", "01 晴天", "1-01 晴天", "1、晴天", "01_晴天"] {
            assert_eq!(of(s), want(1, "", "晴天"), "{s}");
        }
        assert_eq!(of("01. 周杰伦 - 晴天"), want(1, "周杰伦", "晴天"));
        assert_eq!(of("周杰伦 - 晴天"), want(0, "周杰伦", "晴天"));
        for s in ["99 Luftballons", "7 Years", "1979", "1999", "3.14", "24K Magic", "22", "01"] {
            assert_eq!(of(s), want(0, "", s));
        }
        assert_eq!(of("311 - Amber"), want(0, "", "311 - Amber"));
    }

    #[test]
    fn ids_are_stable_and_paths_unique() {
        let t = |p: &str| Track { path: p.into(), ..Default::default() };
        let mut lib = Library::default();
        assert_eq!(lib.add(vec![t("/a"), t("/b")]).n, 2);
        assert_eq!(lib.add(vec![t("/b"), t("/c")]).n, 1);
        lib.remove(&HashSet::from([2]));
        assert_eq!(lib.get(3).unwrap().path, PathBuf::from("/c"));
        assert!(lib.get(2).is_none());
    }

    #[test]
    fn folders_are_watched_but_removed_songs_stay_out() {
        let dir = std::env::temp_dir().join(format!("taoyin-look-{}", std::process::id()));
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let dir = dir.canonicalize().unwrap();
        for f in ["a.mp3", "sub/b.mp3", "note.txt"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        let mut lib = Library::default();
        lib.follow(&[dir.join("sub")]);
        lib.follow(&[dir.clone(), dir.join("a.mp3")]);
        assert_eq!(lib.folders, [dir.clone()]);
        lib.add(vec![Track { path: dir.join("a.mp3"), ..Default::default() }, Track { path: dir.join("old.mp3"), ..Default::default() }]);
        let known = |lib: &Library| lib.tracks.iter().map(|t| (t.id, t.path.clone())).collect::<Vec<_>>();
        let hidden = |lib: &Library| lib.hidden.iter().cloned().collect::<HashSet<_>>();
        let (fresh, gone) = look(&lib.folders, &known(&lib), &hidden(&lib), false);
        assert_eq!((fresh, gone), (vec![dir.join("sub/b.mp3")], vec![2]));
        // 刚写进去的先等等
        assert!(look(&lib.folders, &known(&lib), &hidden(&lib), true).0.is_empty());
        // 移出过的不会自己回来，自己再加一次就回来
        lib.remove(&HashSet::from([1]));
        assert_eq!(look(&lib.folders, &known(&lib), &hidden(&lib), false).0.len(), 1);
        lib.follow(&[dir.join("a.mp3")]);
        assert_eq!(look(&lib.folders, &known(&lib), &hidden(&lib), false).0.len(), 2);
        // 硬盘没接上时不说歌不在了
        fs::remove_dir_all(&dir).unwrap();
        assert!(look(&lib.folders, &known(&lib), &hidden(&lib), false).1.is_empty());
    }
}
