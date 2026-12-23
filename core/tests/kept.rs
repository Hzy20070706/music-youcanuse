//! 审计时查出来、修好了的毛病，别再犯。不需要声卡，也不联外网。

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use taoyin_core::{
    convert, decode, engine::Event, flac,
    library::{self, Edit, Library},
    lists, net, podcast, radio, store, text, Cmd, Engine, Track,
};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("taoyin-kept-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    library::tidy(&d)
}

/// 一段有起伏的声音，存成 FLAC
fn song(p: &Path, secs: usize) {
    let mut r = 7u32;
    let x: Vec<i32> = (0..secs * 44100 * 2)
        .map(|i| {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            ((i as f64 * 0.03).sin() * 8000.0) as i32 + (r % 2000) as i32
        })
        .collect();
    let mut w = flac::Writer::new(fs::File::create(p).unwrap(), 2, 16, 44100).unwrap();
    x.chunks(8192).for_each(|c| w.write(c).unwrap());
    w.finish().unwrap();
}

fn heard(p: &Path) -> Vec<[f32; 2]> {
    let mut f = decode::Frames::open(p, 0.0, 0.0).unwrap();
    std::iter::from_fn(|| f.frame()).collect()
}

fn scan(p: &Path, d: &Path) -> Vec<Track> {
    library::scan(&library::collect(&[p.to_path_buf()]), &d.join("covers"), |_| {}).0
}

fn start(data: &Path, online: bool) -> (Engine, mpsc::Receiver<Event>) {
    store::save(&data.join("prefs.json"), &serde_json::json!({ "listen": false, "online": online })).unwrap();
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let e = Engine::start(data.into(), move |x| {
        let _ = tx.lock().unwrap().send(x);
    });
    (e, rx)
}

fn wait<T>(rx: &mpsc::Receiver<Event>, f: impl Fn(&Event) -> Option<T>) -> T {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(20) {
        if let Some(x) = rx.recv_timeout(Duration::from_millis(100)).ok().and_then(|e| f(&e)) {
            return x;
        }
    }
    panic!("等不到");
}

fn serve(f: impl Fn(String, std::net::TcpStream) + Send + Sync + 'static) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    let f = Arc::new(f);
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let f = f.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 4096];
                let n = c.read(&mut b).unwrap_or(0);
                f(String::from_utf8_lossy(&b[..n]).to_lowercase(), c)
            });
        }
    });
    at
}

/// 两批标签一前一后写同一批文件：声音不能坏，两批改动都要在
#[test]
fn tags_in_a_row_never_hurt_the_music() {
    let d = tmp("tags");
    let m = d.join("m");
    fs::create_dir_all(&m).unwrap();
    song(&d.join("o.flac"), 20);
    let good = heard(&d.join("o.flac"));
    (0..8).for_each(|i| _ = fs::copy(d.join("o.flac"), m.join(format!("Live {i}.flac"))).unwrap());
    let (e, rx) = start(&d, false);
    let s = e.sender();
    s.send(Cmd::Import { paths: vec![m.clone()] }).unwrap();
    let ids = wait(&rx, |e| if let Event::Library { tracks } = e { (tracks.len() == 8).then(|| tracks.iter().map(|t| t.id).collect::<Vec<_>>()) } else { None });
    s.send(Cmd::Tag { ids: ids.clone(), edit: Edit { album: Some("新专辑".into()), ..Edit::default() }, file: true }).unwrap();
    s.send(Cmd::Tag { ids, edit: Edit { swap: Some(("Live".into(), "现场".into())), ..Edit::default() }, file: true }).unwrap();
    for _ in 0..2 {
        wait(&rx, |e| if let Event::Done { what: "tagged", bad, .. } = e { Some(assert_eq!(*bad, 0)) } else { None });
    }
    let all = scan(&m, &d);
    assert_eq!(all.len(), 8);
    for t in all {
        assert!(t.album == "新专辑" && t.title.starts_with("现场"), "{t:?}");
        assert!(heard(&t.path) == good);
    }
    assert_eq!(fs::read_dir(&m).unwrap().count(), 8);
}

#[test]
fn odd_names_do_not_break_search() {
    for name in ["々ぁ", "Яぁ", "한ぁ", "时々ぃ", "Ⅱぁ", "Ωァ", "œぁ", "ぁ", "っぁ"] {
        text::Index::new(&[Track { id: 1, title: name.into(), ..Track::default() }]);
    }
}

#[test]
fn endless_numbers_are_kept_out() {
    let d = tmp("inf");
    song(&d.join("a.flac"), 3);
    fs::write(d.join("a.cue"), "FILE \"A.WAV\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 1e999:00:00\n").unwrap();
    let mut l = Library::default();
    l.add(scan(&d, &d));
    l.add(vec![Track { path: "/x.mp3".into(), secs: f64::INFINITY, ..Track::default() }]);
    store::save(&d.join("l.json"), &l).unwrap();
    assert_eq!(store::load::<Library>(&d.join("l.json")).0.tracks.len(), l.tracks.len());
    let feed = b"<rss><channel><title>t</title><item><title>a</title><itunes:duration>1e308:0:0</itunes:duration><enclosure url=\"http://a/b.mp3\" type=\"audio/mpeg\"/></item></channel></rss>";
    let mut s = podcast::Shows::default();
    s.take("http://a", podcast::feed(feed).unwrap());
    store::save(&d.join("p.json"), &s).unwrap();
    assert_eq!(store::load::<podcast::Shows>(&d.join("p.json")).0.all.len(), 1);
}

/// 曲库退回旧备份后，新歌不能领到歌单和歌词还记着的编号
#[test]
fn numbers_are_never_used_twice() {
    let d = tmp("ids");
    let t = |n: &str| Track { path: format!("/gone/{n}.mp3").into(), title: n.into(), secs: 9.0, ..Track::default() };
    let mut l = Library { tags: library::TAGS, ..Library::default() };
    l.add(vec![t("a"), t("b")]);
    store::save(&d.join("library.old"), &l).unwrap();
    fs::write(d.join("library.json"), "{\"next").unwrap();
    let mut ls = lists::Lists::default();
    ls.make("旧歌单".into(), vec![1, 3], None);
    store::save(&d.join("lists.json"), &ls).unwrap();
    fs::create_dir_all(d.join("lyrics")).unwrap();
    fs::write(d.join("lyrics/7.lrc"), "别的歌的词").unwrap();
    song(&d.join("new.flac"), 2);
    let (e, rx) = start(&d, false);
    e.sender().send(Cmd::Import { paths: vec![d.join("new.flac")] }).unwrap();
    let id = wait(&rx, |e| if let Event::Library { tracks } = e { tracks.iter().find(|t| t.title == "new").map(|t| t.id) } else { None });
    assert!(id > 7, "{id}");
}

#[test]
fn half_a_song_is_not_converted() {
    let d = tmp("half");
    let p = d.join("a.flac");
    song(&p, 20);
    let whole = scan(&p, &d).remove(0);
    assert!(convert::one(&whole, &d, false).is_ok());
    let b = fs::read(&p).unwrap();
    fs::write(&p, &b[..b.len() / 3]).unwrap();
    assert!(convert::one(&whole, &d, true).is_err());
    assert!(!d.join("a 2.flac").exists());
}

/// CUE 分轨导出再读进来，还是那几首；井号开头的文件名也认得
#[test]
fn lists_come_back_as_they_were() {
    let d = tmp("m3u");
    song(&d.join("a.flac"), 6);
    fs::write(d.join("a.cue"), "FILE \"a.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 00:02:00\nTRACK 03 AUDIO\nINDEX 01 00:04:00\n").unwrap();
    let (e, rx) = start(&d, false);
    let s = e.sender();
    s.send(Cmd::Import { paths: vec![d.join("a.flac")] }).unwrap();
    wait(&rx, |e| matches!(e, Event::Scanned { .. }).then_some(()));
    for ids in [vec![1, 2, 3], vec![2]] {
        let path = d.join("list.m3u8");
        s.send(Cmd::ListExport { ids: ids.clone(), path: path.clone() }).unwrap();
        s.send(Cmd::ListImport { path }).unwrap();
        let got = wait(&rx, |e| if let Event::Done { what: "listRead", n, .. } = e { Some(*n) } else { None });
        assert_eq!(got, ids.len());
    }
    fs::write(d.join("#1.wav"), "x").unwrap();
    let t = Track { path: d.join("#1.wav"), ..Track::default() };
    lists::write_m3u(&d.join("h.m3u8"), &[&t]).unwrap();
    assert_eq!(lists::read_m3u(&d.join("h.m3u8")).0.len(), 1);
}

/// 网断了也能停，后面排着的接着下
#[test]
fn a_dead_download_can_be_stopped() {
    let at = serve(|_, mut c| {
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nContent-Length: 1000000\r\n\r\nabcdef");
        std::thread::sleep(Duration::from_secs(60));
    });
    let d = tmp("dead");
    let item = |n: &str| format!("<item><title>{n}</title><enclosure url=\"{at}/{n}.mp3\" type=\"audio/mpeg\"/></item>");
    let mut shows = podcast::Shows::default();
    shows.take("http://x", podcast::feed(format!("<rss><channel><title>t</title>{}{}</channel></rss>", item("a"), item("b")).as_bytes()).unwrap());
    let ids: Vec<u32> = shows.all[0].episodes.iter().map(|e| e.id).collect();
    store::save(&d.join("podcasts.json"), &shows).unwrap();
    let (e, rx) = start(&d, true);
    let s = e.sender();
    ids.iter().for_each(|&id| s.send(Cmd::PodGet { id, play: false }).unwrap());
    std::thread::sleep(Duration::from_millis(800));
    s.send(Cmd::PodStop { id: ids[0] }).unwrap();
    wait(&rx, |e| if let Event::Pods { getting, .. } = e { (*getting == [ids[1]]).then_some(()) } else { None });
    wait(&rx, |e| if let Event::Getting { id, .. } = e { (*id == ids[1]).then_some(()) } else { None });
}

/// 文件在对方那里换过了，断点续传要从头来，不能前后接错
#[test]
fn a_changed_file_is_fetched_afresh() {
    let at = serve(|ask, mut c| {
        let same = ask.contains("if-range: \"new\"");
        let _ = if same {
            c.write_all(b"HTTP/1.1 206 P\r\nETag: \"new\"\r\nContent-Range: bytes 5-9/10\r\nContent-Length: 5\r\nConnection: close\r\n\r\nBBBBB")
        } else {
            c.write_all(b"HTTP/1.1 200 OK\r\nETag: \"new\"\r\nContent-Length: 10\r\nConnection: close\r\n\r\nBBBBBBBBBB")
        };
    });
    let d = tmp("range");
    for (mark, want) in [(None, "BBBBBBBBBB"), (Some("\"old\""), "BBBBBBBBBB"), (Some("\"new\""), "AAAAABBBBB")] {
        let p = d.join("x.part");
        fs::write(&p, "AAAAA").unwrap();
        mark.map(|m| fs::write(p.with_extension("mark"), m).unwrap());
        net::save(&at, &p, |_| true).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), want);
    }
}

/// 关掉联网以后，电台也不许再连
#[test]
fn offline_means_offline() {
    let hits = Arc::new(Mutex::new(0));
    let n = hits.clone();
    let at = serve(move |_, mut c| {
        *n.lock().unwrap() += 1;
        let _ = c.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    });
    let d = tmp("offline");
    let mut st = radio::Stations::default();
    st.put(0, "r", &at);
    store::save(&d.join("stations.json"), &st).unwrap();
    let (e, _rx) = start(&d, true);
    let s = e.sender();
    s.send(Cmd::Tune { id: 1 }).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(*hits.lock().unwrap(), 1);
    s.send(Cmd::Set { prefs: serde_json::Map::from_iter([("online".to_string(), false.into())]) }).unwrap();
    s.send(Cmd::Resume).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(*hits.lock().unwrap(), 1);
}

/// 只在陶音里改过的，后台重读标签时不盖掉
#[test]
fn own_edits_survive_a_reread() {
    let mut l = Library::default();
    let t = vec![Track { path: "/a.mp3".into(), title: "文件里的".into(), secs: 1.0, ..Track::default() }];
    l.add(t.clone());
    let x = l.get_mut(1).unwrap();
    (x.title, x.mine) = ("我改的".into(), true);
    l.refresh(t, |t| t.mine);
    assert_eq!(l.get(1).unwrap().title, "我改的");
}
