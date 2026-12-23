//! 第二轮审计查出来、修好了的毛病，别再犯。
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}, sync::{mpsc, Arc, Mutex}, time::{Duration, Instant}};
use taoyin_core::{engine::{Event, Trouble}, flac, library::{self, Edit, Library}, podcast, radio, store, Cmd, Engine, Track};
fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("taoyin-again-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    library::tidy(&d)
}
fn song(p: &Path, secs: usize) {
    let x: Vec<i32> = (0..secs * 44100 * 2).map(|i| ((i as f64 * 0.03).sin() * 8000.0) as i32).collect();
    let mut w = flac::Writer::new(fs::File::create(p).unwrap(), 2, 16, 44100).unwrap();
    x.chunks(8192).for_each(|c| w.write(c).unwrap());
    w.finish().unwrap();
}
fn start(data: &Path, online: bool) -> (Engine, mpsc::Receiver<Event>) {
    store::save(&data.join("prefs.json"), &serde_json::json!({ "listen": false, "online": online })).unwrap();
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    (Engine::start(data.into(), move |x| { let _ = tx.lock().unwrap().send(x); }), rx)
}
fn drain(rx: &mpsc::Receiver<Event>, ms: u64) -> Vec<Event> {
    let t = Instant::now();
    let mut v = vec![];
    while t.elapsed() < Duration::from_millis(ms) { if let Ok(e) = rx.recv_timeout(Duration::from_millis(50)) { v.push(e) } }
    v
}
fn serve(f: impl Fn(String, std::net::TcpStream) + Send + Sync + 'static) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    let f = Arc::new(f);
    std::thread::spawn(move || for mut c in l.incoming().flatten() {
        let f = f.clone();
        std::thread::spawn(move || { let mut b = [0u8; 4096]; let n = c.read(&mut b).unwrap_or(0); f(String::from_utf8_lossy(&b[..n]).to_lowercase(), c) });
    });
    at
}
#[test]
fn offline_disk_keeps_place() {
    let d = tmp("place");
    let mut l = Library { tags: library::TAGS, ..Library::default() };
    l.add((0..5).map(|i| Track { path: format!("/gone/{i}.mp3").into(), title: i.to_string(), secs: 600.0, ..Track::default() }).collect());
    store::save(&d.join("library.json"), &l).unwrap();
    let (e, rx) = start(&d, false);
    let s = e.sender();
    s.send(Cmd::Play { ids: vec![1, 2, 3, 4, 5], start: 0 }).unwrap();
    drain(&rx, 300);
    s.send(Cmd::Seek { to: 300.0 }).unwrap();
    s.send(Cmd::Resume).unwrap();
    let v = drain(&rx, 500);
    assert!(v.iter().any(|e| matches!(e, Event::Trouble { what: Trouble::Offline, .. })));
    let last = v.iter().rev().find_map(|e| if let Event::State(s) = e { Some((s.current, s.pos)) } else { None }).unwrap();
    assert_eq!(last, (Some(1), 300.0));
}
#[test]
fn radio_survives_a_podcast_download() {
    let at = serve(|ask, mut c| {
        if ask.contains("/r") { std::thread::sleep(Duration::from_millis(1500)); let _ = c.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); } else { std::thread::sleep(Duration::from_secs(20)) }
    });
    for pod in [false, true] {
        let d = tmp("turn");
        let mut st = radio::Stations::default();
        st.put(0, "r", &format!("{at}/r"));
        store::save(&d.join("stations.json"), &st).unwrap();
        let mut shows = podcast::Shows::default();
        shows.take("http://x", podcast::feed(format!("<rss><channel><title>t</title><item><title>a</title><enclosure url=\"{at}/a.mp3\" type=\"audio/mpeg\"/></item></channel></rss>").as_bytes()).unwrap());
        let id = shows.all[0].episodes[0].id;
        store::save(&d.join("podcasts.json"), &shows).unwrap();
        let (e, rx) = start(&d, true);
        e.sender().send(Cmd::Tune { id: 1 }).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        if pod { e.sender().send(Cmd::PodGet { id, play: false }).unwrap(); }
        let v = drain(&rx, 6000);
        assert!(v.iter().any(|e| matches!(e, Event::Done { what: "radioFailed", .. })), "pod={pod}：电台的结果被扔了");
    }
}
#[test]
fn old_sleep_does_not_stop_a_new_radio() {
    let at = serve(|_, _c| std::thread::sleep(Duration::from_secs(20)));
    let d = tmp("sleep");
    let mut st = radio::Stations::default();
    st.put(0, "r", &at);
    store::save(&d.join("stations.json"), &st).unwrap();
    let (e, rx) = start(&d, true);
    e.sender().send(Cmd::Sleep { mins: 0.01 }).unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    e.sender().send(Cmd::Tune { id: 1 }).unwrap();
    let v = drain(&rx, 1500);
    let last = v.iter().rev().find_map(|e| if let Event::State(s) = e { Some(s.playing) } else { None }).unwrap();
    assert!(last, "刚点的电台被过期的定时停了");
}
#[test]
fn lost_is_said_once() {
    let d = tmp("lost");
    let mut l = Library { tags: library::TAGS, ..Library::default() };
    l.add(vec![Track { path: "/x.mp3".into(), title: "a".into(), secs: 9.0, ..Track::default() }]);
    store::save(&d.join("library.json"), &l).unwrap();
    fs::write(d.join("lists.json"), "{bad").unwrap();
    let mut n = vec![];
    for _ in 0..3 {
        let (mut e, rx) = start(&d, false);
        e.sender().send(Cmd::Hello { zone: 0 }).unwrap();
        n.push(drain(&rx, 700).iter().filter(|e| matches!(e, Event::Done { what: "lost", .. })).count());
        e.stop();
    }
    assert_eq!(n, [1, 0, 0]);
}
#[test]
fn earlier_library_only_edits_survive_a_file_write() {
    let d = tmp("mine");
    song(&d.join("a.flac"), 3);
    let (e, rx) = start(&d, false);
    let s = e.sender();
    s.send(Cmd::Import { paths: vec![d.join("a.flac")] }).unwrap();
    drain(&rx, 700);
    s.send(Cmd::Tag { ids: vec![1], edit: Edit { album: Some("只改曲库的专辑".into()), ..Edit::default() }, file: false }).unwrap();
    s.send(Cmd::Tag { ids: vec![1], edit: Edit { title: Some("新名".into()), ..Edit::default() }, file: true }).unwrap();
    let v = drain(&rx, 1500);
    let t = v.iter().rev().find_map(|e| if let Event::Tracks { tracks } = e { Some(tracks[0].clone()) } else { None }).unwrap();
    assert_eq!((t.title.as_str(), t.album.as_str()), ("新名", "只改曲库的专辑"));
}
#[test]
fn big_list_import_time() {
    let d = tmp("biglist");
    let mut l = Library { tags: library::TAGS, ..Library::default() };
    let m = d.join("m"); fs::create_dir_all(&m).unwrap();
    let t: Vec<Track> = (0..20000).map(|i| Track { path: m.join(format!("some artist - some album name - {i}.flac")), title: i.to_string(), secs: 9.0, ..Track::default() }).collect();
    let mut s = String::new();
    for x in t.iter().take(1500) { fs::write(&x.path, b"x").unwrap(); s += &format!("{}\n", x.path.display()); }
    l.add(t);
    store::save(&d.join("library.json"), &l).unwrap();
    fs::write(d.join("a.m3u8"), s).unwrap();
    let (e, rx) = start(&d, false);
    let t0 = Instant::now();
    e.sender().send(Cmd::ListImport { path: d.join("a.m3u8") }).unwrap();
    let mut scanned = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(200)).unwrap() {
            Event::Scanned { .. } => scanned = Some(t0.elapsed()),
            Event::Done { what: "listRead", .. } => { assert!(t0.elapsed() < Duration::from_secs(30), "{scanned:?}"); break }
            _ => {}
        }
    }
}
