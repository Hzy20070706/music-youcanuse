//! 移出再加回、改名、搬家、后来才放 CUE：喜欢、打分、歌单都要跟着走。不需要声卡，也不联网。

use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{mpsc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use taoyin_core::{
    engine::Event, flac,
    library::{self, Library},
    lists::Lists,
    store, Cmd, Engine, Track,
};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("taoyin-moves-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("m")).unwrap();
    library::tidy(&d)
}

/// 日期写成一分钟前，“刚写过的先不碰”不会拦着
fn song(p: &Path, secs: usize) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let x: Vec<i32> = (0..secs * 88200).map(|i| ((i as f64 * 0.03).sin() * 8000.0) as i32).collect();
    let mut w = flac::Writer::new(fs::File::create(p).unwrap(), 2, 16, 44100).unwrap();
    x.chunks(8192).for_each(|c| w.write(c).unwrap());
    w.finish().unwrap();
    fs::OpenOptions::new().write(true).open(p).unwrap().set_modified(SystemTime::now() - Duration::from_secs(60)).unwrap();
}

struct Run(Engine, mpsc::Receiver<Event>, PathBuf);

impl Run {
    fn new(d: &Path) -> Run {
        store::save(&d.join("data/prefs.json"), &json!({ "listen": false })).unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let e = Engine::start(d.join("data"), move |x| {
            let _ = tx.lock().unwrap().send(x);
        });
        Run(e, rx, d.into())
    }
    fn send(&self, c: serde_json::Value) {
        self.0.sender().send(serde_json::from_value(c).unwrap()).unwrap();
    }
    fn wait<T>(&self, f: impl Fn(&Event) -> Option<T>) -> T {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) {
            if let Some(x) = self.1.recv_timeout(Duration::from_millis(100)).ok().and_then(|e| f(&e)) {
                return x;
            }
        }
        panic!("等太久了");
    }
    fn import(&self, p: PathBuf) -> (usize, usize) {
        self.0.sender().send(Cmd::Import { paths: vec![p] }).unwrap();
        self.wait(|e| if let Event::Scanned { added, known, .. } = e { Some((*added, *known)) } else { None })
    }
    fn look(&self) -> (usize, Vec<u32>) {
        self.0.sender().send(Cmd::Look).unwrap();
        self.wait(|e| if let Event::Looked { added, gone, .. } = e { Some((*added, gone.clone())) } else { None })
    }
    fn stop(mut self) -> (Library, Lists) {
        self.0.stop();
        (store::load(&self.2.join("data/library.json")).0, store::load(&self.2.join("data/lists.json")).0)
    }
}

#[test]
fn removed_songs_come_back_as_they_were() {
    let d = tmp("back");
    song(&d.join("m/a.flac"), 1);
    song(&d.join("m/b.flac"), 2);
    let r = Run::new(&d);
    r.import(d.join("m"));
    r.send(json!({"do":"love","id":1}));
    r.send(json!({"do":"rate","ids":[1],"to":5}));
    r.send(json!({"do":"listMake","name":"x","ids":[1,2],"rule":null}));
    r.send(json!({"do":"removeTracks","ids":[1,2]}));
    // 移出过的，自己看文件夹时不加回来
    assert_eq!(r.look(), (0, vec![]));
    // 自己再加一次，就和没移出过一样
    assert_eq!(r.import(d.join("m")), (2, 0));
    let (lib, lists) = r.stop();
    assert_eq!(lib.tracks.iter().map(|t| (t.id, t.loved, t.rating)).collect::<Vec<_>>(), [(1, true, 5), (2, false, 0)]);
    assert_eq!(lists.all[0].ids, [1, 2]);
    assert!(lib.removed.is_empty() && lib.hidden.is_empty());
}

#[test]
fn renamed_and_moved_files_are_the_same_songs() {
    let d = tmp("moved");
    for f in ["beatles/a.flac", "beatles/b.flac", "c.flac"] {
        song(&d.join("m").join(f), 1);
    }
    let r = Run::new(&d);
    r.import(d.join("m"));
    r.send(json!({"do":"rate","ids":[1,2,3],"to":4}));
    fs::rename(d.join("m/c.flac"), d.join("m/好听的.flac")).unwrap();
    assert_eq!(r.look(), (0, vec![]));
    // 只改大小写；Mac 和 Windows 上旧路径照样打得开
    fs::rename(d.join("m/beatles"), d.join("m/Beatles")).unwrap();
    assert_eq!(r.look(), (0, vec![]));
    // 整个文件夹搬走，再从新地方加
    fs::rename(d.join("m"), d.join("n")).unwrap();
    assert_eq!(r.import(d.join("n")).0, 0);
    let (lib, _) = r.stop();
    assert_eq!(lib.tracks.iter().map(|t| (t.id, t.rating)).collect::<Vec<_>>(), [(1, 4), (2, 4), (3, 4)]);
    assert!(lib.tracks.iter().all(|t| t.path.starts_with(d.join("n")) && t.path.exists()));
    assert_eq!(lib.tracks[2].title, "好听的");
}

#[test]
fn copies_are_not_mistaken_for_moves() {
    let d = tmp("copy");
    song(&d.join("m/甲 - 歌.flac"), 1);
    let r = Run::new(&d);
    r.import(d.join("m"));
    // 原来那份还在，这是另一份
    song(&d.join("m/备份/甲 - 歌.flac"), 1);
    assert_eq!(r.look().0, 1);
    // 原来那份删了，新来的长短不一样，是另一首
    fs::remove_file(d.join("m/甲 - 歌.flac")).unwrap();
    song(&d.join("m/新/甲 - 歌.flac"), 3);
    assert_eq!(r.look(), (1, vec![1]));
    assert_eq!(r.stop().0.tracks.len(), 3);
}

#[test]
fn a_cue_added_later_splits_the_file() {
    let d = tmp("cue");
    song(&d.join("m/cd.flac"), 6);
    let r = Run::new(&d);
    r.import(d.join("m"));
    r.send(json!({"do":"love","id":1}));
    fs::write(d.join("m/cd.cue"), "FILE \"cd.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"一\"\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE \"二\"\nINDEX 01 00:02:00\n").unwrap();
    assert_eq!(r.import(d.join("m")).0, 1);
    let lib = r.stop().0;
    assert_eq!(lib.tracks.iter().map(|t| (t.title.as_str(), t.start, t.end, t.loved)).collect::<Vec<_>>(), [("一", 0.0, 2.0, true), ("二", 2.0, 6.0, false)]);
}

#[test]
fn undo_leaves_later_changes_alone() {
    let d = tmp("undo");
    let r = Run::new(&d);
    for c in [
        json!({"do":"listMake","name":"A","ids":[],"rule":null}),
        json!({"do":"listMake","name":"B","ids":[],"rule":null}),
        json!({"do":"listDrop","id":1}),
        json!({"do":"listMake","name":"C","ids":[],"rule":null}),
        json!({"do":"listName","id":2,"name":"B2","folder":""}),
        json!({"do":"undo"}),
    ] {
        r.send(c);
    }
    r.wait(|e| matches!(e, Event::Done { what: "undone", .. }).then_some(()));
    assert_eq!(r.stop().1.all.iter().map(|l| l.name.clone()).collect::<Vec<_>>(), ["A", "B2", "C"]);
}

/// 两万首移出再撤销，以前要十几秒
#[test]
fn undoing_a_big_removal_is_quick() {
    let mut lib = Library::default();
    lib.add((0..20_000).map(|i| Track { path: format!("/x/{i}.mp3").into(), secs: 1.0, ..Default::default() }).collect());
    let t = Instant::now();
    let ids = lib.remove(&(1..=19_000).collect()).into_iter().collect();
    lib.put_back(&ids);
    assert!(t.elapsed() < Duration::from_secs(1));
    assert_eq!((lib.tracks.len(), lib.hidden.len()), (20_000, 0));
    assert!(lib.tracks.windows(2).all(|w| w[0].id < w[1].id));
}

#[test]
fn lyrics_put_beside_a_song_later_can_be_found() {
    let d = tmp("words");
    song(&d.join("m/a.flac"), 1);
    let r = Run::new(&d);
    r.import(d.join("m"));
    fs::write(d.join("m/a.lrc"), "[00:01.00]穿过人山人海").unwrap();
    r.look();
    let t = Instant::now();
    loop {
        r.send(json!({"do":"search","q":"人山人海"}));
        if r.wait(|e| if let Event::Found(f) = e { Some(f.words.len()) } else { None }) == 1 {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn tag(p: &Path, title: &str, artist: &str) {
    library::write_tags(p, &library::Edit { title: Some(title.into()), artist: Some(artist.into()), ..Default::default() }).unwrap();
}

/// 换了一首歌，哪怕一样长、放在同一个地方，也不能把喜欢接过去
#[test]
fn another_song_does_not_inherit() {
    let d = tmp("other");
    song(&d.join("m/a.flac"), 2);
    song(&d.join("m/01.flac"), 2);
    tag(&d.join("m/a.flac"), "晴天", "周杰伦");
    tag(&d.join("m/01.flac"), "夜曲", "周杰伦");
    let r = Run::new(&d);
    r.import(d.join("m"));
    r.send(json!({"do":"rate","ids":[1,2],"to":5}));
    // 同一个文件夹里少了一首，又来了一首一样长的
    fs::remove_file(d.join("m/a.flac")).unwrap();
    song(&d.join("m/b.flac"), 2);
    tag(&d.join("m/b.flac"), "海阔天空", "Beyond");
    assert_eq!(r.import(d.join("m")).0, 1);
    // 移出 01，同样的名字后来换成别的歌（编号按路径排，01 是 1）
    r.send(json!({"do":"removeTrack","id":1}));
    song(&d.join("m/01.flac"), 2);
    tag(&d.join("m/01.flac"), "光辉岁月", "Beyond");
    assert_eq!(r.import(d.join("m")).0, 1);
    let lib = r.stop().0;
    let got: Vec<_> = lib.tracks.iter().map(|t| (t.id, t.title.as_str(), t.rating)).collect();
    assert_eq!(got, [(2, "晴天", 5), (3, "海阔天空", 0), (4, "光辉岁月", 0)]);
}

/// 只改一项，别的一个字都不动：第二位艺人、完整的日期都留着
#[test]
fn writing_one_thing_keeps_the_rest() {
    use lofty::{config::WriteOptions, file::{AudioFile, TaggedFileExt}, prelude::ItemKey, tag::{ItemValue, Tag, TagItem, TagType}};
    let d = tmp("rest");
    let p = d.join("m/a.flac");
    song(&p, 1);
    let mut t = Tag::new(TagType::VorbisComments);
    for (k, v) in [(ItemKey::TrackTitle, "Construção"), (ItemKey::TrackArtist, "周杰伦"), (ItemKey::TrackArtist, "温岚"), (ItemKey::Genre, "流行"), (ItemKey::Genre, "R&B"), (ItemKey::RecordingDate, "2003-07-31")] {
        t.push(TagItem::new(k, ItemValue::Text(v.into())));
    }
    let mut f = lofty::read_from_path(&p).unwrap();
    f.insert_tag(t);
    f.save_to_path(&p, WriteOptions::default()).unwrap();
    let r = Run::new(&d);
    r.import(d.join("m"));
    // 先只改在陶音里，再连着写两次文件
    r.send(json!({"do":"tag","ids":[1],"edit":{"album":"专辑"},"file":false}));
    r.send(json!({"do":"tag","ids":[1],"edit":{"no":3},"file":true}));
    r.send(json!({"do":"tag","ids":[1],"edit":{"disc":2},"file":true}));
    let left = std::cell::Cell::new(3);
    r.wait(|e| {
        if matches!(e, Event::Done { what: "tagged", .. }) {
            left.set(left.get() - 1);
        }
        (left.get() == 0).then_some(())
    });
    r.stop();
    let f = lofty::read_from_path(&p).unwrap();
    let t = f.primary_tag().unwrap();
    let all = |k: ItemKey| t.get_strings(k).map(str::to_string).collect::<Vec<_>>();
    assert_eq!(all(ItemKey::TrackTitle), ["Construção"]);
    assert_eq!(all(ItemKey::TrackArtist), ["周杰伦", "温岚"]);
    assert_eq!(all(ItemKey::Genre), ["流行", "R&B"]);
    assert_eq!(all(ItemKey::RecordingDate), ["2003-07-31"]);
    assert_eq!((all(ItemKey::AlbumTitle), all(ItemKey::TrackNumber), all(ItemKey::DiscNumber)), (vec!["专辑".to_string()], vec!["3".to_string()], vec!["2".to_string()]));
}

/// 老歌的标签是 GBK 却标成 Latin-1。只改年份，歌名也要写成对的，不能把乱码写死
#[test]
fn garbled_tags_are_healed_not_frozen() {
    let d = tmp("gbk");
    let p = d.join("m/a.mp3");
    let g = |s: &str| encoding_rs::GBK.encode(s).0.into_owned();
    let mut body = vec![];
    for (k, v) in [("TIT2", g("晴天")), ("TPE1", g("周杰伦"))] {
        body.extend(k.as_bytes());
        body.extend((v.len() as u32 + 1).to_be_bytes());
        body.extend([0, 0, 0]);
        body.extend(v);
    }
    let mut b = b"ID3\x03\0\0\0\0\0".to_vec();
    b.push(body.len() as u8);
    b.extend(body);
    for _ in 0..100 {
        let mut f = vec![0u8; 417];
        f[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0]);
        b.extend(f);
    }
    fs::write(&p, b).unwrap();
    library::write_tags(&p, &library::Edit { year: Some(2003), ..Default::default() }).unwrap();
    let now = fs::read(&p).unwrap();
    let has = |x: &str| now.windows(x.len()).any(|w| w == x.as_bytes()) || now.windows(x.len()).any(|w| w == x.encode_utf16().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>().as_slice());
    assert!(has("晴天") && has("周杰伦"));
}

#[test]
fn a_folder_waiting_its_turn_is_not_forgotten() {
    let d = tmp("wait");
    (0..300).for_each(|i| song(&d.join(format!("m/{i}.flac")), 0));
    song(&d.join("n/b.flac"), 1);
    let r = Run::new(&d);
    r.send(json!({"do":"import","paths":[d.join("m")]}));
    r.send(json!({"do":"import","paths":[d.join("n")]}));
    assert_eq!(r.stop().0.folders, [d.join("m"), d.join("n")]);
}

#[test]
fn undo_goes_back_more_than_one_step() {
    let d = tmp("steps");
    (1..=5).for_each(|i| song(&d.join(format!("m/{i}.flac")), i));
    let r = Run::new(&d);
    r.import(d.join("m"));
    r.send(json!({"do":"listMake","name":"x","ids":[1,2,3,4,5],"rule":null}));
    r.send(json!({"do":"listTake","id":1,"ids":[5]}));
    r.send(json!({"do":"listOrder","id":1,"ids":[4,3,2,1]}));
    r.send(json!({"do":"removeTrack","id":1}));
    r.send(json!({"do":"removeTrack","id":2}));
    (0..3).for_each(|_| r.send(json!({"do":"undo"})));
    let (lib, lists) = r.stop();
    assert_eq!(lib.tracks.len(), 5);
    // 5 插回 4 的后面，后来自己排的顺序不动
    assert_eq!(lists.all[0].ids, [4, 5, 3, 2, 1]);
}
