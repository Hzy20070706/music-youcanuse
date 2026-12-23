//! 引擎里管播客的部分：订阅、更新、下载、删掉，和听到哪了。

use super::*;
use crate::podcast::{self, Episode, Show};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

/// 交给界面的一个节目，不带每一集
#[derive(Clone, Debug, Serialize)]
pub struct Brief {
    id: u32,
    url: String,
    title: String,
    author: String,
    about: String,
    cover: Option<String>,
    count: usize,
    fresh: usize,
    /// 最近一集是哪天
    date: u64,
}

/// 交给界面的一集
#[derive(Clone, Debug, Serialize)]
pub struct Row {
    #[serde(flatten)]
    e: Episode,
    show: u32,
}

/// 排着队下载的一集
pub(super) struct Getting {
    id: u32,
    /// 第几次下载。停下以后又重新下的，靠它认出晚到的旧结果
    turn: u32,
    /// 下载完就放
    play: bool,
    pub(super) stop: Arc<AtomicBool>,
}

pub type Fed = (String, Result<Show, bool>);

/// 取一份节目单。填的是网站地址，就去网页里找节目单在哪。错误里的 true 表示连不上，false 表示不是播客。
fn fetch(url: &str, art: &str, covers: &Path) -> Fed {
    let get = |u: &str| net::get(u, 40 << 20).map_err(|_| true);
    let mut at = url.to_string();
    let got = get(url).and_then(|page| match podcast::feed(&page) {
        Some(f) => Ok(f),
        None => {
            at = podcast::hint(&page, url).ok_or(false)?;
            podcast::feed(&get(&at)?).ok_or(false)
        }
    });
    let got = got.map(|mut f| {
        if !f.art.is_empty() && f.art != art {
            f.cover = net::get(&f.art, 12 << 20).ok().and_then(|b| library::save_cover(&b, covers, &Mutex::default()));
            if f.cover.is_none() {
                f.art.clear(); // 下次再试
            }
        }
        f
    });
    (at, got)
}

impl Core {
    pub(super) fn send_pods(&mut self) {
        let brief = |s: &Show| Brief {
            id: s.id,
            url: s.url.clone(),
            title: s.title.clone(),
            author: s.author.clone(),
            about: s.about.clone(),
            cover: s.cover.clone(),
            count: s.episodes.len(),
            fresh: s.episodes.iter().filter(|e| e.fresh).count(),
            date: s.episodes.first().map_or(0, |e| e.date),
        };
        let kept = |s: &Show| s.episodes.iter().filter(|e| e.track != 0).map(|e| Row { e: e.clone(), show: s.id }).collect::<Vec<_>>();
        let shows = self.shows.all.iter().map(brief).collect();
        let mut kept: Vec<Row> = self.shows.all.iter().flat_map(kept).collect();
        kept.sort_by_key(|r| std::cmp::Reverse(r.e.date));
        let getting = self.getting.iter().map(|g| g.id).collect();
        (self.emit)(Event::Pods { shows, kept, talks: self.lib.talks.clone(), getting });
        if let Some(s) = self.shows.show(self.show) {
            let list = s.episodes.iter().map(|e| Row { e: e.clone(), show: s.id }).collect();
            (self.emit)(Event::Episodes { show: s.id, list });
        }
    }

    fn pods_changed(&mut self) {
        self.pods_dirty.get_or_insert_with(Instant::now);
        self.lib_dirty.get_or_insert_with(Instant::now);
        self.send_pods();
    }

    pub(super) fn offline(&self) -> bool {
        if !self.prefs.online {
            (self.emit)(Event::Done { what: "podOff", n: 0, bad: 0, name: String::new() });
        }
        !self.prefs.online
    }

    pub(super) fn handle_pod(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::PodAdd { url } => {
                let url = url.trim();
                // 有些软件给的地址是 feed:// 或 podcast:// 开头
                let bare = ["feed://", "podcast://", "itpc://", "feed:"].iter().find_map(|p| url.strip_prefix(p));
                let url = bare.map_or(url.to_string(), |b| if podcast::web(b) { b.into() } else { format!("https://{b}") });
                let url = if url.contains("://") { url } else { format!("https://{url}") };
                if !podcast::web(&url) {
                    return (self.emit)(Event::Done { what: "badPod", n: 0, bad: 0, name: url });
                }
                self.fetch_pods(vec![url], true);
            }
            Cmd::PodRead { path } => {
                let urls = std::fs::read(&path).map(|b| podcast::list(&b)).unwrap_or_default();
                if urls.is_empty() {
                    return (self.emit)(Event::Done { what: "podsEmpty", n: 0, bad: 0, name: String::new() });
                }
                self.fetch_pods(urls, true);
            }
            Cmd::PodWrite { path } => {
                let what = if store::put(&path, podcast::write_list(&self.shows).as_bytes()).is_ok() { "podsSaved" } else { "listNotSaved" };
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                (self.emit)(Event::Done { what, n: self.shows.all.len(), bad: 0, name });
            }
            Cmd::PodLook { id } => {
                let urls: Vec<String> = self.shows.all.iter().filter(|s| id == 0 || s.id == id).map(|s| s.url.clone()).collect();
                if !urls.is_empty() {
                    self.fetch_pods(urls, false);
                }
            }
            Cmd::PodFed { got, new } => {
                if new {
                    self.show = 0;
                }
                let (mut n, mut bad, mut name, mut lost) = (0, 0, String::new(), false);
                for (url, got) in got {
                    match got {
                        Ok(feed) => {
                            let had = self.shows.all.iter().any(|s| s.url == url);
                            // 更新途中退订了的，不加回来
                            if !new && !had {
                                continue;
                            }
                            if !had || name.is_empty() {
                                name.clone_from(&feed.title);
                            }
                            let (id, more) = self.shows.take(&url, feed);
                            n += if new { usize::from(!had) } else { more };
                            if new && (!had || self.show == 0) {
                                self.show = id;
                            }
                        }
                        Err(l) => {
                            bad += 1;
                            lost |= l;
                        }
                    }
                }
                self.pods_changed();
                let what = match (new, n, bad) {
                    (true, 0, 0) => "podHad",
                    (true, 0, _) if lost => "netFailed",
                    (true, 0, _) => "notPod",
                    (true, ..) => "podAdded",
                    (false, 0, b) if b > 0 && lost => "netFailed",
                    (false, ..) => "podLooked",
                };
                // 新订的那个，界面接着打开它
                let bad = if new && bad == 0 { self.show as usize } else { bad };
                (self.emit)(Event::Done { what, n, bad, name });
            }
            Cmd::PodOpen { id } => {
                self.show = id;
                self.send_pods();
                // 看过一眼就不算新的了；这一次还标着，下次就没有了
                if let Some(s) = self.shows.all.iter_mut().find(|s| s.id == id) {
                    if s.episodes.iter().any(|e| e.fresh) {
                        s.episodes.iter_mut().for_each(|e| e.fresh = false);
                        self.pods_dirty.get_or_insert_with(Instant::now);
                    }
                }
            }
            Cmd::PodDrop { id } => {
                let Some(s) = self.shows.show(id) else { return };
                let (kept, all): (Vec<u32>, HashSet<u32>) = (s.episodes.iter().filter(|e| e.track != 0).map(|e| e.id).collect(), s.episodes.iter().map(|e| e.id).collect());
                self.stop_getting(|id| all.contains(&id));
                kept.iter().for_each(|&e| self.free(e));
                let _ = std::fs::remove_dir(self.dir.join("podcasts").join(id.to_string()));
                self.shows.all.retain(|s| s.id != id);
                self.pods_changed();
            }
            Cmd::PodGet { id, play } => {
                let Some((_, e)) = self.shows.episode(id) else { return };
                if e.track != 0 {
                    return;
                }
                if let Some(g) = self.getting.iter_mut().find(|g| g.id == id) {
                    g.play |= play;
                    return;
                }
                if self.offline() {
                    return;
                }
                self.pod_turn += 1;
                self.getting.push(Getting { id, turn: self.pod_turn, play, stop: Arc::default() });
                if self.getting.len() == 1 {
                    self.get_next();
                }
                self.send_pods();
            }
            Cmd::PodStop { id } => {
                self.stop_getting(|i| i == id);
                self.send_pods();
            }
            Cmd::PodGot { id, turn, got } => {
                let Some(g) = (self.getting.first().is_some_and(|g| g.turn == turn)).then(|| self.getting.remove(0)) else {
                    // 停下以后才下完的，不要了；又重新下好的那份别误删
                    if let Ok(t) = got {
                        if !self.lib.talks.iter().any(|x| x.path == t.path) {
                            let _ = std::fs::remove_file(t.path);
                        }
                    }
                    return;
                };
                let about = self.shows.episode(id).map(|(s, e)| (s.title.clone(), s.cover.clone(), e.clone()));
                match (got, about) {
                    (Ok(t), Some((show, cover, e))) => {
                        let t = Track { title: e.title, artist: show.clone(), album: show, cover: cover.or(t.cover), ..t };
                        let secs = t.secs;
                        let track = self.lib.add_talk(t);
                        if let Some(e) = self.shows.episode_mut(id) {
                            (e.track, e.secs, e.fresh) = (track, secs, false);
                        }
                        self.pods_changed();
                        if g.play {
                            self.handle(Cmd::Play { ids: vec![track], start: 0 });
                        }
                    }
                    (Ok(t), _) => {
                        let _ = std::fs::remove_file(t.path);
                        self.send_pods();
                    }
                    (Err(what), about) => {
                        self.send_pods();
                        (self.emit)(Event::Done { what, n: 0, bad: 0, name: about.map_or(String::new(), |a| a.2.title) });
                    }
                }
                self.get_next();
            }
            Cmd::PodFree { id } => {
                self.free(id);
                self.pods_changed();
            }
            Cmd::PodDone { ids, on } => {
                for id in ids {
                    if let Some(e) = self.shows.episode_mut(id) {
                        (e.done, e.at, e.fresh) = (on, 0.0, false);
                    }
                }
                self.pods_changed();
            }
            Cmd::PodFind { q } => {
                if self.offline() || q.trim().is_empty() {
                    return;
                }
                let (tx, q) = (self.tx.clone(), q.trim().to_string());
                std::thread::spawn(move || {
                    let got = std::panic::catch_unwind(|| net::podcasts(&q)).unwrap_or(Err(String::new()));
                    let _ = tx.send(Cmd::PodFound { q, got });
                });
            }
            Cmd::PodFound { q, got } => match got {
                Ok(found) => (self.emit)(Event::PodFound { q, found }),
                Err(_) => (self.emit)(Event::Done { what: "netFailed", n: 0, bad: 0, name: q }),
            },
            _ => {}
        }
    }

    /// 一起取好几份节目单，最多同时六份。
    fn fetch_pods(&mut self, urls: Vec<String>, new: bool) {
        if self.offline() {
            return;
        }
        let art: HashMap<String, String> = self.shows.all.iter().map(|s| (s.url.clone(), s.art.clone())).collect();
        let (tx, covers) = (self.tx.clone(), self.dir.join("covers"));
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&covers);
            let (next, got) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
            std::thread::scope(|s| {
                for _ in 0..urls.len().min(6) {
                    s.spawn(|| {
                        while let Some(u) = urls.get(next.fetch_add(1, Relaxed)) {
                            let old = art.get(u).map_or("", |a| a.as_str());
                            let one = std::panic::catch_unwind(|| fetch(u, old, &covers)).unwrap_or_else(|_| (u.clone(), Err(false)));
                            got.lock().unwrap_or_else(|e| e.into_inner()).push(one);
                        }
                    });
                }
            });
            let _ = tx.send(Cmd::PodFed { got: got.into_inner().unwrap_or_else(|e| e.into_inner()), new });
        });
    }

    /// 这几集不下了。正在下的那条线程不用等它，它自己会停；晚到的结果按第几次认出来扔掉。
    pub(super) fn stop_getting(&mut self, which: impl Fn(u32) -> bool) {
        let Some(first) = self.getting.first().map(|g| g.turn) else { return };
        for g in self.getting.iter().filter(|g| which(g.id)) {
            g.stop.store(true, Relaxed);
            if let Some((show, _)) = self.shows.episode(g.id) {
                let part = self.dir.join("podcasts").join(show.id.to_string()).join(format!("{}.part", g.id));
                let _ = std::fs::remove_file(part.with_extension("mark"));
                let _ = std::fs::remove_file(part);
            }
        }
        self.getting.retain(|g| !which(g.id));
        if self.getting.first().is_some_and(|g| g.turn != first) {
            self.get_next();
        }
    }

    /// 下载排在最前面的一集。一次只下一集。
    fn get_next(&mut self) {
        let Some(g) = self.getting.first() else { return };
        let (id, turn, stop) = (g.id, g.turn, g.stop.clone());
        let Some((show, e)) = self.shows.episode(id) else {
            self.getting.remove(0);
            return self.get_next();
        };
        let (show, url, dir) = (show.id, e.url.clone(), self.dir.join("podcasts"));
        let (tx, emit, covers) = (self.tx.clone(), self.emit.clone(), self.dir.join("covers"));
        std::thread::spawn(move || {
            let work = || -> Result<Track, &'static str> {
                let part = dir.join(show.to_string()).join(format!("{id}.part"));
                std::fs::create_dir_all(dir.join(show.to_string())).map_err(|_| "podNoRoom")?;
                let kind = net::save(&url, &part, |p| {
                    let on = !stop.load(Relaxed);
                    if on {
                        emit(Event::Getting { id, part: p });
                    }
                    on
                });
                // 停下的，半截文件引擎已经删了；同名的可能是新下的那份，别碰
                if stop.load(Relaxed) {
                    return Err("podFailed");
                }
                let path = podcast::file(&dir, show, id, &url, &kind.map_err(|_| "podFailed")?);
                std::fs::rename(&part, &path).map_err(|_| "podNoRoom")?;
                library::scan(std::slice::from_ref(&path), &covers, |_| {}).0.into_iter().next().ok_or_else(|| {
                    let _ = std::fs::remove_file(&path);
                    "podUnplayable"
                })
            };
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Err("podFailed"));
            let _ = tx.send(Cmd::PodGot { id, turn, got });
        });
    }

    /// 删掉这一集下载的文件，听到哪了还记着
    fn free(&mut self, id: u32) {
        let Some(e) = self.shows.episode_mut(id) else { return };
        let track = std::mem::take(&mut e.track);
        let Some(i) = self.lib.talks.iter().position(|t| t.id == track) else { return };
        // 正在放的话先停下、放开文件，Windows 上开着的文件删不掉
        if self.ses.queue.entries.iter().any(|q| q.id == track) {
            self.drop_entries(|q| q.id == track);
        }
        let t = self.lib.talks.remove(i);
        if let Some(e) = self.shows.episode_mut(id) {
            e.track = 0;
        }
        // 只删自己下载的那个文件夹里的
        if t.path.starts_with(self.dir.join("podcasts")) {
            let _ = std::fs::remove_file(&t.path);
        }
    }

    /// 打开时收拾一下：听完的删掉，文件不见了的改回没下载
    pub(super) fn tidy_pods(&mut self) {
        let playing = self.ses.queue.current().map(|e| e.id);
        let old = |e: &&Episode| e.track != 0 && Some(e.track) != playing && self.prefs.tidy && e.done;
        let lost = |e: &&Episode| e.track != 0 && self.lib.get(e.track).is_none_or(|t| !t.path.exists());
        let ids: Vec<u32> = self.shows.all.iter().flat_map(|s| &s.episodes).filter(|e| old(e) || lost(e)).map(|e| e.id).collect();
        if !ids.is_empty() {
            ids.iter().for_each(|&i| self.free(i));
            self.pods_changed();
        }
    }

    /// 一集停下来了：记住听到哪，快到头了就算听完
    pub(super) fn talk_heard(&mut self, track: u32, last: f64, dur: f64) {
        let Some(e) = self.shows.by_track(track) else { return };
        if last > dur - 45.0_f64.min(dur * 0.1) {
            (e.done, e.at) = (true, 0.0);
        } else if last > 5.0 {
            (e.done, e.at) = (false, last);
        }
        self.pods_changed();
    }
}
