//! 听腻了、这首歌让我想起……、听歌时间胶囊：从命令到存盘走一遍。
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}, sync::{mpsc, Mutex}, time::Duration};
use taoyin_core::{capsule, engine::Event, history::{Listen, DAY}, library::{self, Library}, store, Cmd, Engine, Track};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("taoyin-keepsakes-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    library::tidy(&d)
}
/// 一个有 12 首歌的曲库，文件都不在，只看账面
fn world(d: &Path, change: impl Fn(&mut Library)) {
    let mut l = Library { tags: library::TAGS, ..Library::default() };
    l.add((1..=12).map(|i| Track { path: format!("/gone/{i}.mp3").into(), title: format!("歌{i}"), artist: format!("艺人{}", i % 5), secs: 200.0, year: 1994 + i, ..Track::default() }).collect());
    change(&mut l);
    store::save(&d.join("library.json"), &l).unwrap();
    store::save(&d.join("prefs.json"), &json!({ "listen": false })).unwrap();
}
fn heard(d: &Path, all: &[Listen]) {
    let text: String = all.iter().map(|l| serde_json::to_string(l).unwrap() + "\n").collect();
    fs::write(d.join("history.jsonl"), text).unwrap();
}
struct Run(Option<Engine>, mpsc::Receiver<Event>, PathBuf);
impl Run {
    fn new(d: &Path) -> Run {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let e = Engine::start(d.into(), move |x| { let _ = tx.lock().unwrap().send(x); });
        let r = Run(Some(e), rx, d.into());
        r.send(json!({ "do": "hello", "zone": 0 }));
        r
    }
    fn send(&self, c: Value) {
        self.0.as_ref().unwrap().sender().send(serde_json::from_value::<Cmd>(c).unwrap()).unwrap();
    }
    fn wait<T>(&self, f: impl Fn(&Event) -> Option<T>) -> T {
        loop {
            if let Some(x) = f(&self.1.recv_timeout(Duration::from_secs(10)).expect("等不到")) { return x }
        }
    }
    fn queue(&self) -> Vec<u32> {
        self.wait(|e| if let Event::Queue { entries } = e { Some(entries.iter().map(|e| e.id).collect()) } else { None })
    }
    fn track(&self, id: u32) -> Track {
        self.wait(|e| if let Event::Tracks { tracks } = e { tracks.iter().find(|t| t.id == id).cloned() } else { None })
    }
    /// 猜你想听那一页：胶囊、十几岁时的歌、等着写一句的月份
    fn discover(&self) -> (Option<(u32, Vec<u32>, String)>, bool, Option<i32>) {
        self.send(json!({ "do": "discover", "turn": 0 }));
        self.wait(|e| if let Event::Discover { mixes, ask, .. } = e {
            let c = mixes.iter().find(|m| m.kind == "capsule").map(|m| (m.seed, m.ids.clone(), m.note.clone()));
            Some((c, mixes.iter().any(|m| m.kind == "teens"), *ask))
        } else { None })
    }
    fn stop(mut self) -> Library {
        self.0.take().unwrap().stop();
        store::load(&self.2.join("library.json")).0
    }
}

#[test]
fn a_tired_song_goes_away_and_undo_brings_it_back() {
    let d = tmp("tired");
    world(&d, |_| {});
    let now = library::now();
    heard(&d, &[Listen(3, now - 9 * DAY, 200.0, 200.0, 0), Listen(4, now - 5 * DAY, 200.0, 200.0, 0), Listen(1, now - DAY, 200.0, 200.0, 0)]);
    let r = Run::new(&d);
    r.queue();
    r.send(json!({ "do": "play", "ids": [1, 2, 5, 1], "start": 0 }));
    r.queue();
    r.send(json!({ "do": "lately", "id": 1 }));
    assert_eq!(r.wait(|e| if let Event::Lately { id: 1, ids } = e { Some(ids.clone()) } else { None }), [4, 3]);
    // 换去听 4：1 全都拿掉，4 接着是原来后面的
    r.send(json!({ "do": "tired", "id": 1, "to": 4 }));
    let t = r.track(1);
    assert!(t.tired && t.snooze >= now + 14 * DAY && t.snooze <= now + 22 * DAY);
    assert_eq!(r.queue(), [4, 2, 5]);
    assert_eq!(r.wait(|e| if let Event::State(s) = e { Some(s.current) } else { None }), Some(4));
    r.send(json!({ "do": "undo" }));
    let t = r.track(1);
    assert!(!t.tired && t.snooze == 0);
    assert_eq!(r.queue(), [1, 4, 2, 5, 1]);
    // 没说换哪首：放后面那首
    r.send(json!({ "do": "tired", "id": 4 }));
    assert_eq!(r.queue(), [1, 2, 5, 1]);
    assert_eq!(r.wait(|e| if let Event::State(s) = e { Some(s.current) } else { None }), Some(2));
    // 说过一直别放的，听腻了也还是一直
    r.send(json!({ "do": "snooze", "ids": [7], "days": -1 }));
    r.track(7);
    r.send(json!({ "do": "tired", "id": 7 }));
    let t = r.track(7);
    assert!(!t.tired && t.snooze == u64::MAX);
    assert!(r.stop().get(4).unwrap().tired, "没存下来");
}

#[test]
fn a_tired_song_says_it_is_back() {
    let d = tmp("back");
    let now = library::now();
    world(&d, |l| {
        for (i, until) in [(0, now - 5), (1, now + DAY), (2, now - 5)] {
            (l.tracks[i].snooze, l.tracks[i].tired) = (until, i < 2);
        }
    });
    let r = Run::new(&d);
    let (n, name) = r.wait(|e| if let Event::Done { what: "cameBack", n, name, .. } = e { Some((*n, name.clone())) } else { None });
    assert_eq!((n, name.as_str()), (1, "歌1"));
    let l = r.stop();
    assert!(!l.tracks[0].tired && l.tracks[0].snooze == 0 && l.tracks[1].tired && l.tracks[2].snooze > 0);
}

#[test]
fn a_memo_stays_with_its_song() {
    let d = tmp("memo");
    world(&d, |_| {});
    let r = Run::new(&d);
    r.send(json!({ "do": "memo", "id": 2, "text": " 高考完那天\n和小林在江边 " }));
    assert_eq!(r.track(2).memo, "高考完那天 和小林在江边");
    r.send(json!({ "do": "removeTracks", "ids": [2] }));
    r.send(json!({ "do": "clearHistory" }));
    let mut l = r.stop();
    let (mut other, _): (Library, bool) = store::load(&d.join("library.json"));
    // 移出去又加回来，那句话还在；换成了别的歌就不带过去
    let t = Track { path: "/gone/2.mp3".into(), title: "歌2".into(), artist: "艺人2".into(), secs: 200.0, ..Track::default() };
    l.add(vec![t.clone()]);
    assert_eq!(l.get(2).unwrap().memo, "高考完那天 和小林在江边");
    other.add(vec![Track { title: "别的".into(), artist: "别人".into(), secs: 99.0, ..t }]);
    assert!(other.tracks.iter().all(|t| t.memo.is_empty()));
}

#[test]
fn capsules_are_sealed_asked_and_opened() {
    let d = tmp("capsule");
    world(&d, |_| {});
    let now = library::now();
    let this = capsule::month((now / DAY) as i64);
    let day = |m: i32| (0..).map(|n| now / DAY - n).find(|x| capsule::month(*x as i64) == m).unwrap();
    let mut all = Vec::new();
    for (back, ids) in [(0, 9..=12), (1, 1..=4), (4, 5..=8)] {
        all.extend(ids.map(|id| Listen(id, day(this - back) * DAY, 200.0, 200.0, 0)));
    }
    heard(&d, &all);
    let r = Run::new(&d);
    let (open, teens, ask) = r.discover();
    assert_eq!((open, teens, ask), (Some(((this - 4) as u32, vec![5, 6, 7, 8], String::new())), false, Some(this - 1)));
    r.send(json!({ "do": "capsuleNote", "month": this - 1, "text": "别太累" }));
    r.send(json!({ "do": "capsuleNote", "month": this - 4, "text": "那时候天很热" }));
    r.send(json!({ "do": "capsuleSeen", "month": this - 4 }));
    r.send(json!({ "do": "set", "prefs": { "born": 1985 } }));
    let (open, teens, ask) = r.discover();
    assert_eq!((open.unwrap().2.as_str(), teens, ask), ("那时候天很热", true, None));
    r.stop();
    // 存下来了；还封着的那份不在界面里露面
    let r = Run::new(&d);
    assert!(fs::read_to_string(d.join("capsules.json")).unwrap().contains("别太累"));
    assert_eq!(r.discover().0.unwrap().0, (this - 4) as u32);
    // 清空收听记录，胶囊一起没了，备份也不留
    r.send(json!({ "do": "clearHistory" }));
    assert_eq!(r.discover(), (None, true, None));
    r.stop();
    let left: Vec<_> = fs::read_dir(&d).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).filter(|n| n.starts_with("capsules")).collect();
    assert!(left.is_empty(), "{left:?}");
}

// ---- 审查时试出来的毛病，别再犯

fn state<T>(r:&Run, f: impl Fn(&taoyin_core::engine::State)->Option<T>)->T{ r.wait(|e| if let Event::State(s)=e {f(s)} else {None}) }
fn flush(r:&Run)->Vec<Event>{ r.send(json!({"do":"detail","id":4242})); let mut v=vec![]; loop{ let e=r.1.recv_timeout(Duration::from_secs(10)).unwrap(); if matches!(e,Event::Detail{id:4242,..}){return v} v.push(e);} }
fn qs(v:&[Event])->Option<Vec<u32>>{ v.iter().rev().find_map(|e| if let Event::Queue{entries}=e {Some(entries.iter().map(|e|e.id).collect())} else {None}) }

#[test]
fn shuffle_keeps_tired_undo() {
    let d=tmp("a1"); world(&d,|_|{}); let r=Run::new(&d); flush(&r);
    r.send(json!({"do":"play","ids":[1,2,3],"start":0}));
    r.send(json!({"do":"tired","id":1}));
    r.send(json!({"do":"shuffle"}));
    r.send(json!({"do":"undo"}));
    flush(&r);
    let l=r.stop(); assert!(!l.get(1).unwrap().tired, "随机之后撤销不了听腻");
}
#[test]
fn radio_pick_the_waiting_song() {
    let d=tmp("a2"); world(&d,|_|{});
    store::save(&d.join("prefs.json"), &json!({"listen":false,"online":true})).unwrap();
    let r=Run::new(&d); flush(&r);
    r.send(json!({"do":"play","ids":[5,6],"start":0})); flush(&r);
    r.send(json!({"do":"stationPut","id":0,"name":"x","url":"http://127.0.0.1:9/x"}));
    let id=r.wait(|e| if let Event::Stations{stations}=e {stations.first().map(|s|s.id)} else {None});
    r.send(json!({"do":"tune","id":id}));
    let cur=state(&r,|s| s.radio.as_ref().map(|_| s.current)); println!("cur {cur:?}");
    flush(&r);
    r.send(json!({"do":"tired","id":1,"to":cur.unwrap()}));
    let v=flush(&r);
    let tried=v.iter().any(|e| matches!(e,Event::Trouble{..}));
    let on=v.iter().rev().find_map(|e| if let Event::State(s)=e {Some(s.radio.is_some())} else {None});
    println!("tried to play: {tried}, radio still on: {on:?}");
    assert!(tried && on==Some(false), "点了歌却没换过去");
}
#[test]
fn two_tired_two_undos() {
    let d=tmp("a4"); world(&d,|_|{}); let r=Run::new(&d); flush(&r);
    r.send(json!({"do":"play","ids":[1,2],"start":0}));
    r.send(json!({"do":"tired","id":1,"to":7}));
    r.send(json!({"do":"tired","id":7,"to":8}));
    println!("{:?}",qs(&flush(&r)));
    r.send(json!({"do":"undo"})); println!("undo1 {:?}",qs(&flush(&r)));
    r.send(json!({"do":"undo"})); let v=flush(&r); println!("undo2 {:?} undone={}",qs(&v),v.iter().any(|e|matches!(e,Event::Done{what:"undone",..})));
    assert!(qs(&v).is_some_and(|q|q.contains(&1)),"歌1没回到队列");
}
#[test]
fn memo_after_file_replaced() {
    let mut l=Library::default();
    l.add(vec![Track{path:"/gone/01.mp3".into(),title:"A".into(),artist:"X".into(),secs:200.0,mark:1,..Track::default()}]);
    l.tracks[0].memo="只属于A".into();
    l.refresh(vec![Track{path:"/gone/01.mp3".into(),title:"B".into(),artist:"Y".into(),secs:99.0,mark:2,..Track::default()}],|_|false);
    assert!(l.tracks[0].title!="B"||l.tracks[0].memo.is_empty(),"B 带着 A 的话");
}
#[test]
fn tired_shortens_30_days() {
    let d=tmp("a6"); world(&d,|_|{}); let r=Run::new(&d); flush(&r);
    r.send(json!({"do":"snooze","ids":[1],"days":30})); r.send(json!({"do":"tired","id":1})); flush(&r);
    let t=r.stop().get(1).unwrap().clone(); assert!(t.snooze>=library::now()+29*DAY,"{} 天",(t.snooze-library::now())/DAY);
}
#[test]
fn restored_toast_covered() {
    let d=tmp("a7"); world(&d,|l|{(l.tracks[0].snooze,l.tracks[0].tired)=(5,true);});
    fs::rename(d.join("library.json"),d.join("library.old")).unwrap(); fs::write(d.join("library.json"),b"{bad").unwrap();
    let r=Run::new(&d); let v=flush(&r);
    let w:Vec<_>=v.iter().filter_map(|e| if let Event::Done{what,..}=e {Some(*what)} else {None}).collect();
    assert_eq!(w.last(),Some(&"restored"),"{w:?}");
}
#[test]
fn second_note_wipes_the_first() {
    let d=tmp("a8"); world(&d,|_|{}); let now=library::now(); let this=capsule::month((now/DAY) as i64);
    let day=(0..).map(|n| now/DAY-n).find(|x| capsule::month(*x as i64)==this-1).unwrap();
    heard(&d,&(1..=4).map(|i|Listen(i,day*DAY,200.0,200.0,0)).collect::<Vec<_>>());
    let r=Run::new(&d); r.discover();
    r.send(json!({"do":"capsuleNote","month":this-1,"text":"别太累"})); r.send(json!({"do":"capsuleNote","month":this-1,"text":""}));
    flush(&r); r.stop();
    assert!(fs::read_to_string(d.join("capsules.json")).unwrap().contains("别太累"));
}
#[test]
fn edges_hold() {
    let d=tmp("b1"); world(&d,|_|{}); let r=Run::new(&d); flush(&r);
    // 空队列
    r.send(json!({"do":"tired","id":1,"to":4})); assert_eq!(qs(&flush(&r)),Some(vec![4]));
    // 一首
    r.send(json!({"do":"tired","id":4})); assert_eq!(qs(&flush(&r)),Some(vec![]));
    r.send(json!({"do":"undo"})); assert_eq!(qs(&flush(&r)),Some(vec![4]));
    // 空队列、没换
    r.send(json!({"do":"tired","id":999,"to":3})); assert_eq!(qs(&flush(&r)),None);
    r.send(json!({"do":"tired","id":4,"to":999})); assert_eq!(qs(&flush(&r)),Some(vec![]));
    for rep in 0..3 { for shuf in 0..2 {
        r.send(json!({"do":"play","ids":[5,6,5,9,5],"start":2}));
        r.send(json!({"do":"tired","id":5,"to":9})); let q=qs(&flush(&r)).unwrap(); assert!(!q.contains(&5)&&q.iter().filter(|x|**x==9).count()==2,"{q:?}");
        r.send(json!({"do":"undo"})); let q=qs(&flush(&r)).unwrap(); assert_eq!(q.iter().filter(|x|**x==5).count(),3,"{rep}{shuf}{q:?}");
        r.send(json!({"do":"tired","id":5})); let q=qs(&flush(&r)).unwrap(); assert!(!q.contains(&5));
        r.send(json!({"do":"undo"})); let q=qs(&flush(&r)).unwrap(); assert_eq!(q.iter().filter(|x|**x==5).count(),3);
        r.send(json!({"do":"shuffle"})); flush(&r);
    } r.send(json!({"do":"repeat"})); }
    let l=r.stop(); assert!(!l.get(5).unwrap().tired);
}
#[test]
fn forever_then_undo_and_came_back_then_undo() {
    let d=tmp("b2"); world(&d,|_|{}); let r=Run::new(&d); flush(&r);
    r.send(json!({"do":"snooze","ids":[1],"days":-1})); r.send(json!({"do":"tired","id":1})); r.send(json!({"do":"undo"})); flush(&r);
    r.send(json!({"do":"tired","id":2})); r.send(json!({"do":"snooze","ids":[2],"days":-1})); r.send(json!({"do":"undo"})); r.send(json!({"do":"undo"})); flush(&r);
    let l=r.stop(); assert_eq!((l.get(1).unwrap().snooze,l.get(1).unwrap().tired),(u64::MAX,false)); assert_eq!((l.get(2).unwrap().snooze,l.get(2).unwrap().tired),(u64::MAX,false));
}
