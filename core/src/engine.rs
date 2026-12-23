//! 引擎：一条线程独占曲库、队列和声卡，界面只发命令、收事件。

mod pods;

use crate::{
    capsule::{self, Capsules},
    convert,
    ears::{self, Sound},
    history::{self, History, Listen, Stats, DAY},
    library::{self, Edit, Library, Track},
    lists::{self, Facts, List, Lists, Rule},
    lyrics::{self, Line},
    net,
    output::{devices, OpenError, Output, Song},
    podcast::Shows,
    prefs::Prefs,
    queue::{Queue, Repeat},
    radio::{self, Live, Station, Stations},
    recommend::{Mix, Pick, Taste},
    spectrum::{Spectrum, BANDS},
    store,
    text::{to_full, to_simple, Found, Index},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// 切回窗口时，离上次看文件夹超过这么久才再看一遍
const LOOK_AGAIN: Duration = Duration::from_secs(120);
/// 画面每秒 24 格，和电影一样；窗口不在前台时降到每秒 8 格
const FRAME: Duration = Duration::from_micros(41_667);
const FRAME_BACK: Duration = Duration::from_millis(125);
/// 说是在放，位置却这么久没动，就当声卡卡死了（合盖唤醒、蓝牙断连之后会这样）
const STUCK: Duration = Duration::from_millis(2500);
const RELEASE_AFTER: Duration = Duration::from_secs(20);
const SAVE_AFTER: Duration = Duration::from_millis(1200);
/// 没存下，隔多久再试
const SAVE_AGAIN: Duration = Duration::from_secs(10);
/// 听出来的特征攒着写，免得一首一写
const SAVE_SOUNDS: Duration = Duration::from_secs(45);
/// 提前这么多秒把下一首接在后面
const AHEAD: f64 = 4.0;
/// 放着的时候隔多久随手记一次位置，断电也不会退回很远
const NOTE_EVERY: Duration = Duration::from_secs(15);
/// 隔多久看一次有没有歌该回来、有没有月份该封
const CHECK_BACK: Duration = Duration::from_secs(60);
/// 响度对齐的目标
const TARGET: f32 = -15.0;
/// 这么长的才记住听到哪了
const LONG: f64 = 1200.0;

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Cmd {
    /// 界面刚打开，要一份完整状态；`zone` 是时区差几分钟
    Hello {
        #[serde(default)]
        zone: i32,
    },
    /// 界面可见时才推送画面帧
    Watch { on: bool, front: bool },
    Import { paths: Vec<PathBuf> },
    /// 看看加过的文件夹里有没有新歌
    Look,
    Love { id: u32 },
    #[serde(skip)]
    Imported { tracks: Vec<Track>, bad: usize, then: Then },
    #[serde(skip)]
    Looked { tracks: Vec<Track>, tried: Vec<PathBuf>, gone: Vec<u32>, asked: bool },
    RemoveTrack { id: u32 },
    Play { ids: Vec<u32>, start: usize },
    Toggle,
    Resume,
    Pause,
    Next,
    Previous,
    Jump { key: u32 },
    Seek { to: f64 },
    SeekBy { by: f64 },
    Volume { to: f32 },
    /// 全局快捷键用：在现在的基础上加减
    VolumeBy { by: f32 },
    LoveCurrent,
    Mute,
    Shuffle,
    Repeat,
    PlayNext { id: u32 },
    Enqueue { id: u32 },
    Dequeue { key: u32 },
    Move { key: u32, to: usize },
    ClearQueue,
    /// 撤销最近一次移出或清空
    Undo,
    Theme { to: String },

    /// 改几项设置
    Set { prefs: serde_json::Map<String, serde_json::Value> },
    /// 一次排进好几首
    QueueAll { ids: Vec<u32>, next: bool },
    RemoveTracks { ids: Vec<u32> },
    /// 打几颗星
    Rate { ids: Vec<u32>, to: u8 },
    /// 几天内不推荐也不随机到；0 是取消，负数是一直
    Snooze { ids: Vec<u32>, days: i64 },
    /// 听腻了：收起来两三周，到时候自己回来。`to` 是换去听哪首，没有就放下一首
    Tired { id: u32, to: Option<u32> },
    /// 最近一个月还听过哪些别的歌
    Lately { id: u32 },
    /// 这首歌让我想起……空的就是擦掉
    Memo { id: u32, text: String },
    /// 给刚封好的那个月写一句，空的就是不写
    CapsuleNote { month: i32, text: String },
    CapsuleSeen { month: i32 },
    Search { q: String },
    Similar { id: u32 },
    Discover { turn: u64 },
    /// 从这首歌出发，一路放相似的
    Radio { id: u32 },
    Path { from: u32, to: u32 },
    /// 在这些歌里穿插相似的
    Blend { ids: Vec<u32> },
    Lyrics { id: u32 },
    /// 歌词早一点或晚一点，秒
    LyricShift { id: u32, by: f64 },
    LyricSave { id: u32, text: String },
    /// 上网找歌词或封面；设置里没打开就不动
    FindLyrics { id: u32 },
    FindCover { id: u32 },
    ListMake { name: String, ids: Vec<u32>, rule: Option<Rule> },
    ListPut { id: u32, ids: Vec<u32> },
    ListTake { id: u32, ids: Vec<u32> },
    ListOrder { id: u32, ids: Vec<u32> },
    ListName { id: u32, name: String, folder: String },
    ListRule { id: u32, rule: Rule },
    ListDrop { id: u32 },
    ListImport { path: PathBuf },
    ListExport { ids: Vec<u32>, path: PathBuf },
    Stats { days: u64 },
    ClearHistory,
    /// 改标签；`file` 表示同时写进音乐文件
    Tag { ids: Vec<u32>, edit: Edit, file: bool },
    /// 标签在别处改过，重读一遍；空的就是全部
    Reread { ids: Vec<u32> },
    /// A-B 反复，都不给就是取消
    Loop { a: Option<f64>, b: Option<f64> },
    /// 睡眠定时：几分钟后停；0 是取消，负数是放完这首停
    Sleep { mins: f64 },
    Devices,
    /// 不再看这个文件夹里有没有新歌；已经加进来的歌不动
    DropFolder { path: PathBuf },
    /// 这首歌听出来的节奏、调性、响度
    Detail { id: u32 },
    /// 歌词条刚打开，要一份现在的样子
    Peek,
    /// 从别处双击打开的文件：加进来并开始放
    Open { paths: Vec<PathBuf> },
    /// 听一个电台
    Tune { id: u32 },
    /// 加一个电台，或改它的名字和地址；`id` 是 0 就是新的
    StationPut { id: u32, name: String, url: String },
    StationDrop { id: u32 },
    /// 转成 FLAC 或 WAV，放进这个文件夹；原文件不动
    Convert { ids: Vec<u32>, flac: bool, dir: PathBuf },
    /// 订一个播客：节目单的地址，或者它的网站
    PodAdd { url: String },
    /// 读别的软件导出的订阅列表，或者写一份出去
    PodRead { path: PathBuf },
    PodWrite { path: PathBuf },
    /// 看看有没有新的一集；0 是全部
    PodLook { id: u32 },
    /// 翻开一个节目；0 是合上
    PodOpen { id: u32 },
    PodDrop { id: u32 },
    /// 下载一集
    PodGet { id: u32, play: bool },
    PodStop { id: u32 },
    PodFree { id: u32 },
    PodDone { ids: Vec<u32>, on: bool },
    /// 按名字找播客
    PodFind { q: String },
    #[serde(skip)]
    PodFed { got: Vec<pods::Fed>, new: bool },
    #[serde(skip)]
    PodGot { id: u32, turn: u32, got: Result<Track, &'static str> },
    #[serde(skip)]
    PodFound { q: String, got: Result<Vec<(String, String, String)>, String> },
    #[serde(skip)]
    Tuned { turn: u32, got: Result<Arc<Live>, radio::Trouble> },
    #[serde(skip)]
    Converted { n: usize, bad: usize },
    #[serde(skip)]
    Heard { id: u32, sound: Option<Sound>, words: String },
    #[serde(skip)]
    Words { got: Vec<(u32, String)> },
    #[serde(skip)]
    Reread2 { tracks: Vec<Track>, quiet: bool, back: bool },
    #[serde(skip)]
    Tagged { was: Vec<Track>, tried: Vec<u32>, tracks: Vec<Track>, bad: Vec<String> },
    #[serde(skip)]
    Fetched { id: u32, lyric: bool, got: Result<Option<Vec<u8>>, String> },
    #[serde(skip)]
    Quit,
}

/// 导入完还要做什么。
#[derive(Clone, Debug, Default)]
pub enum Then {
    #[default]
    Nothing,
    Play(Vec<PathBuf>),
    List(String, Vec<lists::Row>, usize),
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub current: Option<u32>,
    pub playing: bool,
    pub pos: f64,
    pub dur: f64,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub index: usize,
    pub theme: String,
    /// 最近听过的专辑，每张记一首，新的在前
    pub recent: Vec<u32>,
    /// A-B 反复的两头
    pub a: Option<f64>,
    pub b: Option<f64>,
    /// 睡眠定时还剩几秒；-1 是放完这首停，0 是没开
    pub sleep: f64,
    /// 正在听电台
    pub radio: Option<OnAir>,
    /// 正在放的歌。界面自己有曲库，这份给系统的“正在播放”用
    #[serde(skip)]
    pub track: Option<Box<Track>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct OnAir {
    pub id: u32,
    pub name: String,
    /// 电台说正在放什么，不是每个都会说
    pub song: String,
    pub format: String,
    /// 还在连，或者网慢正在攒
    pub waiting: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    Library { tracks: Vec<Track> },
    Queue { entries: Vec<crate::queue::Entry> },
    State(State),
    /// 播放位置和 32 段频谱，每秒 24 次
    Frame { pos: f64, bands: Vec<u8> },
    Scanning { done: usize, total: usize },
    Scanned { added: usize, known: usize, bad: usize },
    /// 自动看文件夹的结果：新加了几首，哪些歌的文件不在了
    Looked { added: usize, gone: Vec<u32>, asked: bool },
    Trouble { what: Trouble, title: String },
    Prefs(Box<Prefs>),
    /// 只有这几首变了
    Tracks { tracks: Vec<Track> },
    Lists { lists: Vec<List> },
    Found(Found),
    Similar { id: u32, picks: Vec<Pick> },
    /// `ask` 是哪个月的时间胶囊刚封好，等着写一句
    Discover { turn: u64, guess: Vec<Pick>, mixes: Vec<Mix>, ask: Option<i32> },
    Lately { id: u32, ids: Vec<u32> },
    Lyrics { id: u32, lines: Vec<Line>, timed: bool, shift: f64, raw: String },
    Stats { days: u64, stats: Box<Stats> },
    Devices { list: Vec<(String, String)> },
    Folders { folders: Vec<PathBuf> },
    Detail { id: u32, sound: Option<Box<Sound>> },
    Stations { stations: Vec<Station> },
    /// 订的节目，下载好的几集，和正排着队下载的
    Pods { shows: Vec<pods::Brief>, kept: Vec<pods::Row>, talks: Vec<Track>, getting: Vec<u32> },
    Episodes { show: u32, list: Vec<pods::Row> },
    /// 下载到几成
    Getting { id: u32, part: f32 },
    PodFound { q: String, found: Vec<(String, String, String)> },
    /// 听歌进度：听完几首、一共几首
    Ears { done: usize, total: usize },
    /// 一件事做完了，说一声
    Done { what: &'static str, n: usize, bad: usize, name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Trouble {
    Missing,
    Offline,
    Unplayable,
    NoDevice,
    CannotSave,
    Unplugged,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Session {
    queue: Queue,
    pos: f64,
    volume: f32,
    muted: bool,
    theme: String,
    recent: Vec<u32>,
    /// 很长的音频上次听到哪
    marks: HashMap<u32, f64>,
    /// 歌词调过早晚的歌
    shifts: HashMap<u32, f64>,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            queue: Queue::default(),
            pos: 0.0,
            volume: 0.7,
            muted: false,
            theme: "system".into(),
            recent: Vec::new(),
            marks: HashMap::new(),
            shifts: HashMap::new(),
        }
    }
}

type Emit = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Engine {
    tx: Sender<Cmd>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    pub fn start(dir: PathBuf, emit: impl Fn(Event) + Send + Sync + 'static) -> Engine {
        let (tx, rx) = channel();
        let own = tx.clone();
        let emit: Emit = Arc::new(emit);
        let thread = std::thread::Builder::new()
            .name("engine".into())
            .spawn(move || Core::new(dir, own, emit).run(rx))
            .expect("无法启动播放线程");
        Engine { tx, thread: Some(thread) }
    }

    pub fn sender(&self) -> Sender<Cmd> {
        self.tx.clone()
    }

    /// 停止播放、存盘，然后返回。
    pub fn stop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(Default)]
struct Undo {
    queue: Option<Queue>,
    /// 移出去的歌
    tracks: HashSet<u32>,
    /// 动过的那张歌单，和它原来排第几
    list: Option<(usize, List)>,
    /// 听腻了收起来的歌，和它原来的样子
    tired: Option<(u32, u64, bool)>,
}

/// 听出来的东西一起存：编号 → 特征，编号 → 歌词里的字
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Heard {
    sounds: HashMap<u32, Sound>,
    words: HashMap<u32, String>,
}

/// 正在听的电台
struct Air {
    show: OnAir,
    url: String,
    live: Option<Arc<Live>>,
    /// 连着断了几次
    tries: u8,
    since: Instant,
}

struct Core {
    dir: PathBuf,
    stations: Stations,
    shows: Shows,
    /// 界面上翻开的节目
    show: u32,
    getting: Vec<pods::Getting>,
    /// 曲库或歌单坏过，用了备份，要跟用户说一声
    restored: bool,
    /// 坏了，备份也用不了
    lost: bool,
    /// 上次随手记位置是什么时候
    noted: Instant,
    pods_dirty: Option<Instant>,
    air: Option<Air>,
    /// 每连一次加一，晚到的旧结果就不认了
    turn: u32,
    /// 播客下载也一样，各数各的
    pod_turn: u32,
    /// 写标签的那条线程，一件一件按顺序做
    pen: Option<Pen>,
    /// 后台重读标签时又改过的，读到的旧内容别盖上去
    touched: HashSet<u32>,
    /// 接不出相似的歌了，这一首不再反复试
    no_more: Option<u32>,
    /// 哪一首，连着几次刚打开就放完
    blanks: (u32, u8),
    tx: Sender<Cmd>,
    emit: Emit,
    lib: Library,
    ses: Session,
    out: Output,
    spectrum: Spectrum,
    playing: bool,
    watching: bool,
    front: bool,
    /// 上次看到位置前进是什么时候、在哪里，以及已经重连过几次
    alive: (Instant, f64, u8),
    settle: u8,
    scanning: bool,
    paused_at: Instant,
    /// 最近几次移出之前的样子，后来的在后面
    undo: Vec<Undo>,
    prefs: Prefs,
    lists: Lists,
    history: History,
    sounds: HashMap<u32, Sound>,
    /// 歌词里的字，搜索用
    words: HashMap<u32, String>,
    index: Option<Index>,
    zone: i32,
    /// 正在听的这一次：哪首、什么时候开始、听了几秒、上次看到的位置
    listening: Option<(u32, u64, f64, f64)>,
    /// 后面已经接好的那一条
    followed: Option<u32>,
    a: Option<f64>,
    b: Option<f64>,
    sleep_at: Option<Instant>,
    sleep_end: bool,
    /// 后台正在听曲库
    ears: bool,
    /// 听不了的，这次运行里不再试
    deaf: HashSet<u32>,
    capsules: Capsules,
    /// 封到哪个月了，月份没变就不用再看
    sealed: i32,
    /// 上次看有没有歌该回来是什么时候；界面还没打开时是空的
    checked: Option<Instant>,
    capsules_dirty: Option<Instant>,
    lists_dirty: Option<Instant>,
    prefs_dirty: Option<Instant>,
    sounds_dirty: Option<Instant>,
    /// 正在扫描时又拖进来的，排队等着
    waiting: Vec<(Vec<PathBuf>, Then)>,
    /// 读不了的文件，这次运行里不再反复试
    unreadable: HashSet<PathBuf>,
    looked: Option<Instant>,
    lib_dirty: Option<Instant>,
    ses_dirty: Option<Instant>,
    warned: bool,
}

impl Core {
    fn new(dir: PathBuf, tx: Sender<Cmd>, emit: Emit) -> Core {
        let mut restored = false;
        // 两份都坏了，和从来没有过是两回事，要说一声
        let had = ["library.json", "lists.json"].map(|f| dir.join(f)).map(|p| (p.exists(), p));
        let (mut lib, old): (Library, bool) = store::load(&dir.join("library.json"));
        restored |= old;
        let (mut ses, _): (Session, bool) = store::load(&dir.join("session.json"));
        // 上次没好好退出（断电、被强退）：位置以最后随手记的那笔为准
        if let Some((_, pos)) = place(&dir).filter(|p| ses.queue.current().is_some_and(|e| e.id == p.0)) {
            ses.pos = pos;
        }
        ses.queue.remove(|e| lib.get(e.id).is_none());
        let (prefs, _): (Prefs, bool) = store::load(&dir.join("prefs.json"));
        let (lists, old): (Lists, bool) = store::load(&dir.join("lists.json"));
        restored |= old;
        let (mut heard, _): (Heard, bool) = store::load(&dir.join("heard.json"));
        lib.reserve(heard.sounds.keys().chain(heard.words.keys()).copied());
        heard.sounds.retain(|id, s| s.v == ears::VERSION && lib.get(*id).is_some());
        let (mut shows, _): (Shows, bool) = store::load(&dir.join("podcasts.json"));
        if let Some((e, pos)) = place(&dir).and_then(|(id, pos)| Some((shows.by_track(id)?, pos))) {
            if !e.done && pos > 5.0 {
                e.at = pos;
            }
        }
        let history = History::load(&dir.join("history.jsonl"));
        let (capsules, _): (Capsules, bool) = store::load(&dir.join("capsules.json"));
        // 曲库换过备份的话，别处还记着后来的编号，新歌不能再用
        let words = std::fs::read_dir(dir.join("lyrics")).into_iter().flatten().flatten().filter_map(|f| f.path().file_stem()?.to_str()?.parse().ok());
        let used = history.all.iter().map(|l| l.id()).chain(lists.all.iter().flat_map(|l| l.ids.iter().copied())).chain(words).chain(capsules.all.iter().flat_map(|c| c.ids.iter().copied()));
        let used = used.chain(shows.all.iter().flat_map(|s| &s.episodes).map(|e| e.track)).chain(ses.marks.keys().copied()).chain(ses.shifts.keys().copied());
        lib.reserve(used);
        // 刚才还在，读完就被挪成 .bad，又没有备份可放回来
        let lost = had.iter().any(|(was, p)| *was && !p.exists());
        let mut out = Output::default();
        out.set_volume(if ses.muted { 0.0 } else { ses.volume });
        out.set_tone(&prefs.tone);
        out.set_device(Some(prefs.device.clone()).filter(|d| !d.is_empty()));
        Core {
            stations: store::load(&dir.join("stations.json")).0,
            shows,
            restored,
            lost,
            pen: None,
            touched: HashSet::new(),
            no_more: None,
            blanks: (0, 0),
            noted: Instant::now(),
            show: 0,
            getting: Vec::new(),
            pods_dirty: None,
            air: None,
            turn: 0,
            pod_turn: 0,
            prefs,
            lists,
            history,
            sounds: heard.sounds,
            words: heard.words,
            index: None,
            zone: 0,
            listening: None,
            followed: None,
            a: None,
            b: None,
            sleep_at: None,
            sleep_end: false,
            ears: false,
            deaf: HashSet::new(),
            capsules,
            sealed: 0,
            checked: None,
            capsules_dirty: None,
            lists_dirty: None,
            prefs_dirty: None,
            sounds_dirty: None,
            dir,
            tx,
            emit,
            lib,
            ses,
            out,
            spectrum: Spectrum::default(),
            playing: false,
            watching: true,
            front: true,
            waiting: Vec::new(),
            unreadable: HashSet::new(),
            looked: None,
            undo: Vec::new(),
            alive: (Instant::now(), 0.0, 0),
            settle: 0,
            scanning: false,
            paused_at: Instant::now(),
            lib_dirty: None,
            ses_dirty: None,
            warned: false,
        }
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        let mut last_frame = Instant::now();
        loop {
            let animate = self.watching && (self.playing || self.settle > 0);
            let mut wait = if animate {
                self.pace().saturating_sub(last_frame.elapsed())
            } else if self.playing {
                Duration::from_millis(120)
            } else if self.out.is_open() || self.lib_dirty.is_some() || self.ses_dirty.is_some() || self.lists_dirty.is_some() || self.prefs_dirty.is_some() || self.pods_dirty.is_some() || self.capsules_dirty.is_some() {
                Duration::from_millis(500)
            } else {
                Duration::from_secs(3600)
            };
            // 反复的终点要掐准
            if let Some(b) = self.b.filter(|_| self.playing) {
                wait = wait.min(Duration::from_secs_f64(((b - self.pos()) / self.speed()).clamp(0.002, 1.0)));
            }
            match rx.recv_timeout(wait) {
                Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                // 一条命令出了没想到的错，只当这条没做成；播放器还要接着用，退出时还要存盘
                Ok(cmd) => guard(|| self.handle(cmd)),
                Err(RecvTimeoutError::Timeout) => {}
            }
            guard(|| self.tick());
            if animate && last_frame.elapsed() >= self.pace() {
                let secs = last_frame.elapsed().as_secs_f32();
                last_frame = Instant::now();
                self.frame(secs);
            }
        }
        self.sync_pos();
        self.finish_listen();
        self.leave_air();
        self.out.release();
        self.save(true);
        // 等手头那首的标签写完；后面没写的只改在曲库里，标着没写进文件
        if let Some(pen) = self.pen.take() {
            pen.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            drop(pen.jobs);
            let _ = pen.thread.join();
        }
    }

    fn stop_for_unplug(&mut self) {
        self.pause();
        (self.emit)(Event::Trouble { what: Trouble::Unplugged, title: String::new() });
        self.state();
    }

    fn pace(&self) -> Duration {
        if self.front { FRAME } else { FRAME_BACK }
    }

    /// 位置还在走就记一笔；卡住太久就换一个声卡连接，从原位置接着放。
    fn check_alive(&mut self) {
        // 看声卡真正走到哪。`pos()` 不会超过曲库里写的时长，写短了的歌走到那儿就不动了，会当成卡死
        let pos = self.out.position().unwrap_or(self.ses.pos);
        let (since, last, tries) = self.alive;
        if pos != last {
            // 重连后又顺利放了一秒多，才算真的好了
            let healthy = pos > self.ses.pos + 1.0;
            self.alive = (Instant::now(), pos, if healthy { 0 } else { tries });
        } else if since.elapsed() > STUCK && !self.out.ended() {
            self.out.give_up_device();
            self.alive = (Instant::now(), pos, tries + 1);
            if tries >= 2 {
                self.pause();
                let title = String::new();
                (self.emit)(Event::Trouble { what: Trouble::NoDevice, title });
                self.state();
            }
        }
    }

    fn tick(&mut self) {
        if self.watching && self.checked.is_some_and(|t| t.elapsed() > CHECK_BACK) {
            self.turn_page();
        }
        if self.out.unplugged() {
            if self.playing {
                self.stop_for_unplug();
            }
            self.out.unhold();
        }
        if self.air.is_some() {
            self.tick_air();
            return self.save(false);
        }
        if self.playing {
            if self.noted.elapsed() > NOTE_EVERY {
                self.note_place();
            }
            self.check_alive();
            self.count_listen();
            self.check_sleep();
        }
        if self.playing {
            self.out.sweep();
            if let Some(b) = self.b.filter(|b| self.pos() >= *b) {
                let a = self.a.unwrap_or(0.0).min(b);
                self.seek(a);
                return self.state();
            }
            if self.out.moved_on() {
                self.next_began();
            } else {
                self.plan_next();
            }
            if self.out.is_broken() && self.out.device_gone() {
                self.stop_for_unplug();
            } else if self.out.is_broken() {
                // 耳机拔了或采样率被别的程序改了：从原位置重新打开
                self.sync_pos();
                let at = self.ses.pos;
                let _ = self.load(at, true, 0.0);
                self.state();
            } else if self.out.ended() {
                self.finish_listen();
                // 只有文件头、没有声音的，单曲循环时会不停重开
                let blank = self.out.position().is_some_and(|p| p - self.ses.pos < 0.05);
                let key = self.ses.queue.current().map_or(0, |e| e.key);
                self.blanks = if !blank { (0, 0) } else if self.blanks.0 == key { (key, self.blanks.1 + 1) } else { (key, 1) };
                if self.blanks.1 >= 3 {
                    self.blanks = (0, 0);
                    self.playing = false;
                    self.out.release();
                    self.settle = 32;
                    let title = self.ses.queue.current().and_then(|e| self.lib.get(e.id)).map_or(String::new(), |t| t.title.clone());
                    (self.emit)(Event::Trouble { what: Trouble::Unplayable, title });
                    self.state();
                } else if self.sleep_end {
                    self.sleep_end = false;
                    self.ses.queue.advance(true);
                    self.playing = false;
                    self.ses.pos = 0.0;
                    self.out.release();
                    self.settle = 32;
                    self.touch();
                    self.state();
                } else if self.ses.queue.advance(true) {
                    self.start_current(0.0);
                } else {
                    self.playing = false;
                    self.ses.pos = 0.0;
                    self.out.release();
                    self.settle = 32;
                    self.touch();
                    self.state();
                }
            }
        } else if self.out.is_open() && self.paused_at.elapsed() > RELEASE_AFTER {
            self.sync_pos();
            self.out.release();
        }
        self.save(false);
    }

    fn frame(&mut self, secs: f32) {
        if !self.playing {
            self.settle = self.settle.saturating_sub(1);
        }
        let bands: [u8; BANDS] = self.spectrum.frame(&self.out.tap, self.playing, secs);
        (self.emit)(Event::Frame { pos: self.shown_pos(), bands: bands.to_vec() });
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Hello { zone } => {
                self.zone = zone;
                (self.emit)(Event::Prefs(Box::new(self.prefs.clone())));
                self.library_changed();
                self.send_lists();
                self.send_stations();
                self.tidy_pods();
                self.send_pods();
                self.queue_changed();
                self.upgrade_tags();
                // 上次写标签写到一半退出了，剩下的接着写。硬盘没接上的先留着
                let left: Vec<u32> = self.lib.unwritten.iter().copied().filter(|i| self.lib.get(*i).is_some_and(|t| t.path.exists())).collect();
                if self.pen.is_none() && !left.is_empty() {
                    self.lib.unwritten.retain(|i| !left.contains(i));
                    self.tag(left, Edit::default(), true);
                }
                self.keep_listening();
                // 界面一次只显示一句，曲库坏过这种要紧的放在后面说
                self.turn_page();
                if std::mem::take(&mut self.restored) {
                    (self.emit)(Event::Done { what: "restored", n: self.lib.tracks.len(), bad: 0, name: String::new() });
                }
                if std::mem::take(&mut self.lost) {
                    (self.emit)(Event::Done { what: "lost", n: 0, bad: 0, name: String::new() });
                }
                return self.look(false);
            }
            Cmd::Watch { on, front } => {
                self.watching = on;
                self.front = front;
                // 切回来时顺便看一眼，隔得太近就不看
                if on && front && self.looked.is_some_and(|t| t.elapsed() > LOOK_AGAIN) {
                    self.look(false);
                }
                if !on {
                    return;
                }
            }
            Cmd::Import { paths } => return self.import(paths),
            Cmd::Look => return self.look(true),
            Cmd::Love { id } => {
                if self.lib.love(id).is_some() {
                    self.tracks_changed(&[id]);
                }
                return;
            }
            Cmd::Looked { tracks, tried, gone, asked } => {
                self.scanning = false;
                let read: HashSet<&PathBuf> = tracks.iter().map(|t| &t.path).collect();
                self.unreadable.extend(tried.into_iter().filter(|p| !read.contains(p)));
                drop(read);
                // 扫描途中被移出去的，不加回来
                let hidden: HashSet<&PathBuf> = self.lib.hidden.iter().collect();
                let wanted = tracks.into_iter().filter(|t| !hidden.contains(&t.path)).collect();
                let got = self.take_in(wanted);
                // 只是改了名、搬了家的，不算不在了
                let gone = gone.into_iter().filter(|id| !got.mended.contains(id)).collect();
                self.read_words(got.from);
                (self.emit)(Event::Looked { added: got.n, gone, asked });
                return self.import_waiting();
            }
            Cmd::Imported { tracks, bad, then } => {
                self.scanning = false;
                let read = tracks.len();
                let library::Added { n: added, from, .. } = self.take_in(tracks);
                self.read_words(from);
                (self.emit)(Event::Scanned { added, known: read - added, bad });
                self.after_import(then);
                return self.import_waiting();
            }
            Cmd::RemoveTrack { id } => return self.remove_tracks(&[id]),
            Cmd::RemoveTracks { ids } => return self.remove_tracks(&ids),
            Cmd::Play { ids, start } => {
                let start_id = ids.get(start).copied();
                // 说过先别放的跳过，除非点的就是它
                let now = library::now();
                let ids: Vec<u32> = ids.into_iter().filter(|&id| self.lib.get(id).is_some_and(|t| t.snooze <= now || Some(id) == start_id)).collect();
                let start = start_id.and_then(|s| ids.iter().position(|&i| i == s)).unwrap_or(0);
                self.ses.queue.replace(&ids, start, seed());
                self.spread();
                self.queue_changed();
                self.start_current(0.0);
                return;
            }
            Cmd::Toggle if self.playing => self.pause(),
            Cmd::Toggle | Cmd::Resume => self.resume(),
            Cmd::Pause => self.pause(),
            Cmd::Next if self.air.is_some() => return self.other_station(1),
            Cmd::Previous if self.air.is_some() => return self.other_station(-1),
            Cmd::LoveCurrent | Cmd::Loop { .. } if self.air.is_some() => return,
            Cmd::Tune { id } => return self.tune(id),
            Cmd::Tuned { turn, got } => return self.tuned(turn, got),
            Cmd::Next => {
                // 到头了又说过“放完接着放”的，先接上再走
                if self.prefs.autoplay && self.ses.queue.upcoming().is_none() {
                    if let Some(id) = self.ses.queue.current().map(|e| e.id).filter(|id| self.lib.get(*id).is_some_and(|t| !t.talk)) {
                        self.play_on(id);
                    }
                }
                if self.ses.queue.advance(false) {
                    self.change_track();
                }
                return;
            }
            Cmd::Previous => {
                if self.pos() > 3.0 || self.ses.queue.entries.len() < 2 {
                    self.seek(0.0);
                } else {
                    self.ses.queue.back();
                    self.change_track();
                    return;
                }
            }
            Cmd::Jump { key } => {
                if self.ses.queue.jump(key) {
                    self.start_current(0.0);
                }
                return;
            }
            Cmd::Seek { to } => self.seek(to),
            Cmd::SeekBy { by } => self.seek(self.pos() + by),
            Cmd::VolumeBy { by } => return self.handle(Cmd::Volume { to: self.ses.volume + by }),
            Cmd::LoveCurrent => {
                if let Some(e) = self.ses.queue.current() {
                    self.handle(Cmd::Love { id: e.id });
                }
                return;
            }
            Cmd::Volume { to } => {
                self.ses.volume = if to.is_finite() { to.clamp(0.0, 1.0) } else { 0.7 };
                self.ses.muted = false;
                self.out.set_volume(self.ses.volume);
                self.touch();
            }
            Cmd::Mute => {
                self.ses.muted = !self.ses.muted;
                self.out.set_volume(if self.ses.muted { 0.0 } else { self.ses.volume });
                self.touch();
            }
            Cmd::Shuffle => {
                // 顺序全变了，队列回不去；移出去的歌还能放回来
                self.undo.iter_mut().for_each(|u| u.queue = None);
                self.undo.retain(|u| !u.tracks.is_empty() || u.list.is_some() || u.tired.is_some());
                let on = !self.ses.queue.shuffle;
                self.ses.queue.set_shuffle(on, seed());
                self.spread();
                self.queue_changed();
                return;
            }
            Cmd::Repeat => {
                self.ses.queue.repeat = match self.ses.queue.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                };
                self.touch();
            }
            Cmd::PlayNext { id } | Cmd::Enqueue { id } if self.lib.get(id).is_none() => return,
            Cmd::PlayNext { id } => {
                self.ses.queue.play_next(id);
                self.queue_changed();
                return;
            }
            Cmd::Enqueue { id } => {
                self.ses.queue.push(id);
                self.queue_changed();
                return;
            }
            Cmd::Dequeue { key } => {
                self.can_undo(Undo { queue: Some(self.ses.queue.clone()), ..Undo::default() });
                return self.drop_entries(|e| e.key == key);
            }
            Cmd::Move { key, to } => {
                self.ses.queue.shift(key, to);
                self.queue_changed();
                return;
            }
            Cmd::ClearQueue => {
                self.can_undo(Undo { queue: Some(self.ses.queue.clone()), ..Undo::default() });
                self.ses.queue.clear_upcoming();
                self.queue_changed();
                return;
            }
            Cmd::Undo => {
                let Some(undo) = self.undo.pop() else { return };
                let mut did = false;
                if !undo.tracks.is_empty() {
                    self.lib.put_back(&undo.tracks);
                    self.lib_dirty.get_or_insert_with(Instant::now);
                    self.library_changed();
                    self.keep_listening();
                    did = true;
                }
                if let Some((at, old)) = undo.list {
                    // 只还原动过的这一张，后来改的名、新加的歌都留着
                    match self.lists.get(old.id) {
                        Some(l) => {
                            // 拿掉的各自插回原来前一首的后面，后来排的顺序不动
                            let mut have: HashSet<u32> = l.ids.iter().copied().collect();
                            let mut before = None;
                            for id in old.ids {
                                if have.insert(id) {
                                    let at = before.and_then(|b| l.ids.iter().position(|x| *x == b)).map_or(0, |i| i + 1);
                                    l.ids.insert(at, id);
                                }
                                before = Some(id);
                            }
                        }
                        None => self.lists.all.insert(at.min(self.lists.all.len()), old),
                    }
                    self.lists_changed();
                    did = true;
                }
                if let Some((id, snooze, tired)) = undo.tired.filter(|u| self.lib.get(u.0).is_some_and(|t| t.tired)) {
                    self.each(&[id], |t| (t.snooze, t.tired) = (snooze, tired));
                    did = true;
                }
                if undo.queue.is_some_and(|q| self.ses.queue.restore(&q)) {
                    self.queue_changed();
                    did = true;
                }
                if did {
                    (self.emit)(Event::Done { what: "undone", n: 0, bad: 0, name: String::new() });
                }
                return;
            }
            Cmd::Theme { to } => {
                self.ses.theme = to;
                self.touch();
            }
            Cmd::QueueAll { ids, next } => {
                let ids: Vec<u32> = ids.into_iter().filter(|&id| self.lib.get(id).is_some()).collect();
                if next {
                    ids.iter().rev().for_each(|&id| self.ses.queue.play_next(id));
                } else {
                    ids.iter().for_each(|&id| self.ses.queue.push(id));
                }
                return self.queue_changed();
            }
            Cmd::Set { prefs } => return self.set_prefs(prefs),
            Cmd::Loop { a, b } => {
                let fits = |x: &f64| x.is_finite() && *x >= 0.0;
                // 定了起点又往回拖，再定终点：两头对调
                let (a, b) = match (a, b) {
                    (Some(a), Some(b)) if b < a => (Some(b), Some(a)),
                    x => x,
                };
                (self.a, self.b) = (a.filter(fits), b.filter(fits).filter(|b| *b > a.unwrap_or(0.0) + 0.2));
            }
            Cmd::Sleep { mins } => {
                self.sleep_end = mins < 0.0;
                self.sleep_at = (mins > 0.0).then(|| Instant::now() + Duration::from_secs_f64(mins.min(1440.0) * 60.0));
                // 已经在变轻了又反悔，马上回到原来那么响
                self.out.set_quiet(0.0);
            }
            Cmd::Quit => return,
            other => return self.handle_more(other),
        }
        self.state();
    }

    /// 和播放没有直接关系的命令。
    fn handle_more(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::PodAdd { .. } | Cmd::PodRead { .. } | Cmd::PodWrite { .. } | Cmd::PodLook { .. } | Cmd::PodOpen { .. } | Cmd::PodDrop { .. } | Cmd::PodGet { .. } | Cmd::PodStop { .. } => self.handle_pod(cmd),
            Cmd::PodFree { .. } | Cmd::PodDone { .. } | Cmd::PodFind { .. } | Cmd::PodFed { .. } | Cmd::PodGot { .. } | Cmd::PodFound { .. } => self.handle_pod(cmd),
            Cmd::StationPut { id, name, url } => {
                if !self.stations.put(id, &name, &url) {
                    return (self.emit)(Event::Done { what: "badStation", n: 0, bad: 0, name });
                }
                self.send_stations();
            }
            Cmd::StationDrop { id } => {
                self.stations.all.retain(|s| s.id != id);
                self.send_stations();
            }
            Cmd::Convert { ids, flac, dir } => {
                let songs: Vec<Track> = ids.iter().filter_map(|&i| self.lib.get(i).cloned()).collect();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let one = |t: &Track| std::panic::catch_unwind(|| convert::one(t, &dir, flac)).is_ok_and(|r| r.is_ok());
                    let n = songs.iter().filter(|t| one(t)).count();
                    let _ = tx.send(Cmd::Converted { n, bad: songs.len() - n });
                });
            }
            Cmd::Converted { n, bad } => (self.emit)(Event::Done { what: "converted", n, bad, name: String::new() }),
            Cmd::Rate { ids, to } => {
                self.each(&ids, |t| t.rating = to.min(5));
            }
            Cmd::Snooze { ids, days } => {
                let until = match days {
                    0 => 0,
                    d if d < 0 => u64::MAX,
                    d => library::now() + d as u64 * DAY,
                };
                self.each(&ids, |t| (t.snooze, t.tired) = (until, false));
                if until > 0 {
                    // 后面排着的也拿掉，正在放的让它放完
                    let cur = self.ses.queue.current().map(|e| e.key);
                    self.can_undo(Undo { queue: Some(self.ses.queue.clone()), ..Undo::default() });
                    self.drop_entries(|e| ids.contains(&e.id) && Some(e.key) != cur);
                }
            }
            Cmd::Tired { id, to } => self.tired(id, to),
            Cmd::Lately { id } => {
                let now = library::now();
                let artist = |id: u32| self.lib.get(id).filter(|t| t.snooze <= now && !t.talk).map(|t| t.artist.as_str());
                let ids = history::lately(&self.history.all, id, now, artist);
                (self.emit)(Event::Lately { id, ids });
            }
            Cmd::Memo { id, text } => {
                let memo = capsule::line(&text);
                self.each(&[id], |t| t.memo = memo.clone());
            }
            Cmd::CapsuleNote { month, text } => {
                if let Some(c) = self.capsules.get(month).filter(|c| !c.asked) {
                    (c.note, c.asked) = (capsule::line(&text), true);
                    self.capsules_dirty.get_or_insert_with(Instant::now);
                }
            }
            Cmd::CapsuleSeen { month } => {
                let now = self.month();
                if let Some(c) = self.capsules.get(month).filter(|c| c.seen == 0) {
                    c.seen = now;
                    self.capsules_dirty.get_or_insert_with(Instant::now);
                }
            }
            Cmd::Search { q } => {
                let index = self.index.get_or_insert_with(|| Index::new(&self.lib.tracks));
                (self.emit)(Event::Found(index.find(&q, &self.words)));
            }
            Cmd::Similar { id } => {
                let picks = self.taste(|t| t.similar(id, 30));
                (self.emit)(Event::Similar { id, picks });
            }
            Cmd::Discover { turn } => {
                self.turn_page();
                let born = self.prefs.born;
                let (guess, mut mixes, teens) = self.taste(|t| (t.guess(24, turn), t.mixes(turn), t.teens(born, turn)));
                mixes.extend(teens);
                let month = self.month();
                let known = |i: u32| self.lib.get(i).is_some();
                let open = self.capsules.due(month, known).into_iter().map(|c| {
                    let ids = c.ids.iter().copied().filter(|i| known(*i)).collect();
                    Mix { kind: "capsule", seed: c.month as u32, ids, note: c.note.clone() }
                });
                mixes.splice(0..0, open);
                (self.emit)(Event::Discover { turn, guess, mixes, ask: self.capsules.ask(month) });
            }
            Cmd::Radio { id } => {
                let mut ids = vec![id];
                ids.extend(self.taste(|t| t.radio(id, 30, &HashSet::new())));
                self.play_in_order(ids);
            }
            Cmd::Path { from, to } => {
                let ids = self.taste(|t| t.path(from, to, 10));
                self.play_in_order(ids);
            }
            Cmd::Blend { ids } => {
                let mut q = Queue::default();
                q.replace(&ids, 0, 1);
                q.set_shuffle(true, seed());
                q.jump(q.entries.first().map_or(0, |e| e.key));
                let mixed: Vec<u32> = q.entries.iter().map(|e| e.id).collect();
                let ids = self.taste(|t| t.blend(&mixed));
                self.play_in_order(ids);
            }
            Cmd::Lyrics { id } => self.send_lyrics(id),
            Cmd::LyricShift { id, by } => {
                let s = self.ses.shifts.entry(id).or_default();
                *s = if by == 0.0 { 0.0 } else { (*s + by).clamp(-30.0, 30.0) };
                if s.abs() < 0.01 {
                    self.ses.shifts.remove(&id);
                }
                self.touch();
                self.send_lyrics(id);
            }
            Cmd::LyricSave { id, text } => {
                let path = self.lyric_path(id);
                let kept = if text.trim().is_empty() {
                    let _ = std::fs::remove_file(&path);
                    Ok(())
                } else {
                    std::fs::create_dir_all(self.dir.join("lyrics")).and_then(|_| store::put(&path, text.as_bytes()))
                };
                if kept.is_err() {
                    (self.emit)(Event::Trouble { what: Trouble::CannotSave, title: String::new() });
                }
                self.send_lyrics(id);
            }
            Cmd::FindLyrics { id } => self.fetch(id, true),
            Cmd::FindCover { id } => self.fetch(id, false),
            Cmd::Fetched { id, lyric, got } => self.fetched(id, lyric, got),
            Cmd::ListMake { name, ids, rule } => {
                let id = self.lists.make(name.clone(), ids, rule);
                self.lists_changed();
                (self.emit)(Event::Done { what: "listMade", n: id as usize, bad: 0, name });
            }
            Cmd::ListPut { id, ids } => {
                let n = self.lists.put(id, &ids);
                let name = self.lists.get(id).map_or(String::new(), |l| l.name.clone());
                self.lists_changed();
                (self.emit)(Event::Done { what: "listPut", n, bad: ids.len() - n, name });
            }
            Cmd::ListTake { id, ids } => {
                self.keep_list(id);
                if let Some(l) = self.lists.get(id) {
                    l.ids.retain(|i| !ids.contains(i));
                }
                self.lists_changed();
            }
            Cmd::ListOrder { id, ids } => {
                if let Some(l) = self.lists.get(id).filter(|l| l.rule.is_none()) {
                    l.ids = ids;
                }
                self.lists_changed();
            }
            Cmd::ListName { id, name, folder } => {
                if let Some(l) = self.lists.get(id) {
                    (l.name, l.folder) = (name, folder.trim().to_string());
                }
                self.lists_changed();
            }
            Cmd::ListRule { id, rule } => {
                if let Some(l) = self.lists.get(id) {
                    l.rule = Some(rule);
                }
                self.lists_changed();
            }
            Cmd::ListDrop { id } => {
                self.keep_list(id);
                self.lists.all.retain(|l| l.id != id);
                self.lists_changed();
            }
            Cmd::ListImport { path } => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let (files, lost) = lists::read_m3u(&path);
                if files.is_empty() {
                    return (self.emit)(Event::Done { what: "listEmpty", n: 0, bad: lost, name });
                }
                let mut paths: Vec<PathBuf> = files.iter().map(|f| f.0.clone()).collect();
                paths.dedup();
                self.import_then(paths, Then::List(name, files, lost));
            }
            Cmd::ListExport { ids, path } => {
                let tracks: Vec<&Track> = ids.iter().filter_map(|i| self.lib.get(*i)).collect();
                let ok = lists::write_m3u(&path, &tracks).is_ok();
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                (self.emit)(Event::Done { what: if ok { "listSaved" } else { "listNotSaved" }, n: tracks.len(), bad: 0, name });
            }
            Cmd::Stats { days } => {
                let name = |id: u32| self.lib.get(id).map(|t| (t.artist.as_str(), t.album.as_str()));
                let stats = Box::new(history::stats(&self.history.all, days, library::now(), self.zone, name));
                (self.emit)(Event::Stats { days, stats });
            }
            Cmd::ClearHistory => {
                self.history.clear();
                // 胶囊是从收听记录里来的，说清空就一起清，备份也不留
                self.capsules = Capsules::default();
                self.capsules_dirty = None;
                for end in ["json", "old", "bad", "copy", "tmp"] {
                    let p = self.dir.join("capsules").with_extension(end);
                    // Windows 上别的程序正开着它就删不掉，改成写空，再不行过一会儿重写
                    if std::fs::remove_file(&p).is_err() && p.exists() && std::fs::write(&p, "{}").is_err() {
                        self.capsules_dirty = Some(Instant::now());
                    }
                }
                for t in self.lib.tracks.iter_mut().chain(&mut self.lib.removed) {
                    (t.plays, t.skips, t.last) = (0, 0, 0);
                }
                self.lib_dirty.get_or_insert_with(Instant::now);
                self.library_changed();
                self.lists_changed();
            }
            Cmd::Tag { ids, edit, file } => self.tag(ids, edit, file),
            Cmd::Tagged { was, tried, tracks, bad } => {
                let n = tracks.len();
                let ids: Vec<u32> = tracks.iter().map(|t| t.id).collect();
                // 写文件的时候又改过的，以后来改的为准
                let was: HashMap<u32, Track> = was.into_iter().map(|t| (t.id, t)).collect();
                // 同一首排了两次的，只划掉这一次
                for id in tried {
                    if let Some(i) = self.lib.unwritten.iter().position(|x| *x == id) {
                        self.lib.unwritten.remove(i);
                    }
                }
                // 封面只在陶音里换过的，文件里还是旧的那张：留着新的，记号也留着
                let mut own = Vec::new();
                let mut tracks = tracks;
                for t in &mut tracks {
                    let cover = was.get(&t.id).and_then(|w| w.cover.clone());
                    if cover.is_some() && t.cover.is_some() && cover != t.cover {
                        t.cover = cover;
                        own.push(t.id);
                    }
                }
                let tags = |t: &Track| (t.title.clone(), t.artist.clone(), t.album.clone(), t.genre.clone(), t.year, t.no, t.disc, t.cover.clone());
                let _ = self.lib.refresh(tracks, |t| was.get(&t.id).is_none_or(|w| tags(w) != tags(t)));
                own.iter().for_each(|id| if let Some(t) = self.lib.get_mut(*id) { t.mine = true });
                self.tracks_changed(&ids);
                (self.emit)(Event::Done { what: "tagged", n, bad: bad.len(), name: bad.first().cloned().unwrap_or_default() });
            }
            Cmd::Reread { ids } => self.reread(ids, false),
            Cmd::Reread2 { tracks, quiet, back } => {
                self.scanning = false;
                self.lib.tags = library::TAGS;
                let touched = std::mem::take(&mut self.touched);
                let (n, stale) = self.lib.refresh(tracks, |t| touched.contains(&t.id) || t.mine && !back);
                self.forget(&stale);
                self.lib_dirty.get_or_insert_with(Instant::now);
                self.read_words(0);
                self.keep_listening();
                if n > 0 {
                    self.library_changed();
                    self.lists_changed();
                }
                if !quiet {
                    (self.emit)(Event::Done { what: "reread", n, bad: 0, name: String::new() });
                }
                self.import_waiting();
            }
            Cmd::DropFolder { path } => {
                self.lib.folders.retain(|f| *f != path);
                self.lib_dirty.get_or_insert_with(Instant::now);
                (self.emit)(Event::Folders { folders: self.lib.folders.clone() });
            }
            Cmd::Detail { id } => {
                (self.emit)(Event::Detail { id, sound: self.sounds.get(&id).cloned().map(Box::new) });
            }
            Cmd::Peek => {
                (self.emit)(Event::Prefs(Box::new(self.prefs.clone())));
                if let Some(t) = self.ses.queue.current().and_then(|e| self.lib.get(e.id)) {
                    (self.emit)(Event::Tracks { tracks: vec![t.clone()] });
                }
                self.state();
            }
            Cmd::Devices => (self.emit)(Event::Devices { list: devices() }),
            Cmd::Open { paths } => {
                let (sheets, paths): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8")));
                sheets.into_iter().for_each(|path| self.handle(Cmd::ListImport { path }));
                if paths.is_empty() {
                    return;
                }
                let files = library::collect(&paths);
                self.import_then(files.clone(), Then::Play(files));
            }
            Cmd::Words { got } => {
                // 这会儿已经有的是后来存的，更新
                for (id, words) in got.into_iter().filter(|(id, _)| self.lib.get(*id).is_some()) {
                    self.words.entry(id).or_insert(words);
                }
                self.sounds_dirty.get_or_insert_with(Instant::now);
            }
            Cmd::Heard { id, sound, words } => {
                self.ears = false;
                if let Some(s) = sound {
                    self.sounds.insert(id, s);
                } else {
                    self.deaf.insert(id);
                }
                if !words.is_empty() {
                    self.words.insert(id, words);
                }
                self.sounds_dirty.get_or_insert_with(Instant::now);
                self.keep_listening();
            }
            _ => {}
        }
    }

    fn set_prefs(&mut self, change: serde_json::Map<String, serde_json::Value>) {
        let old = std::mem::take(&mut self.prefs);
        self.prefs = old.merge(change);
        let p = &self.prefs;
        self.out.set_tone(&p.tone);
        let device = (!p.device.is_empty()).then(|| p.device.clone());
        let moved = self.out.set_device(device);
        let again = moved || p.speed != old.speed || p.talk_speed != old.talk_speed || p.pitch != old.pitch || p.level != old.level;
        let more = p.listen && !old.listen;
        if !p.online && (old.online || !self.getting.is_empty()) {
            self.stop_getting(|_| true);
            self.send_pods();
            // 正听着的电台也要断开，不然说好不联网还在连
            if self.air.is_some() {
                self.leave_air();
                self.state();
            }
        }
        self.prefs_dirty.get_or_insert_with(Instant::now);
        (self.emit)(Event::Prefs(Box::new(self.prefs.clone())));
        if self.air.is_some() {
            // 电台没有快慢和响度对齐，只有换了设备才重连
            if moved && self.playing {
                self.retune();
            }
        } else if again && self.out.is_open() {
            // 快慢、升降调和响度是打开时定下来的，从原位置重开
            self.sync_pos();
            let (at, playing) = (self.ses.pos, self.playing);
            let _ = self.load(at, playing, 0.0);
            self.state();
        }
        if more {
            self.keep_listening();
        }
    }

    fn taste<T>(&self, f: impl FnOnce(&Taste) -> T) -> T {
        f(&Taste::new(&self.lib.tracks, &self.sounds, &self.history.all, library::now(), self.zone))
    }

    fn play_in_order(&mut self, mut ids: Vec<u32>) {
        ids.retain(|id| self.lib.get(*id).is_some());
        if ids.is_empty() {
            return;
        }
        self.ses.queue.shuffle = false;
        self.ses.queue.replace(&ids, 0, seed());
        self.queue_changed();
        self.start_current(0.0);
    }

    fn month(&self) -> i32 {
        capsule::month((library::now() as i64 + self.zone as i64 * 60).div_euclid(DAY as i64))
    }

    /// 日子往前走了：听腻了收起来的歌到时候就回来，过完的月份封上。
    fn turn_page(&mut self) {
        self.checked = Some(Instant::now());
        let now = library::now();
        let back: Vec<u32> = self.lib.tracks.iter().filter(|t| t.tired && t.snooze <= now).map(|t| t.id).collect();
        if let Some(name) = back.first().and_then(|i| self.lib.get(*i)).map(|t| t.title.clone()) {
            self.each(&back, |t| (t.snooze, t.tired) = (0, false));
            (self.emit)(Event::Done { what: "cameBack", n: back.len(), bad: 0, name });
        }
        let month = self.month();
        if month != self.sealed {
            self.sealed = month;
            let lib = &self.lib;
            if self.capsules.seal(&self.history.all, month, |id| lib.get(id).is_some_and(|t| !t.talk)) {
                self.capsules_dirty.get_or_insert_with(Instant::now);
            }
        }
    }

    /// 听腻了：收起来两三周，换去听别的。
    fn tired(&mut self, id: u32, to: Option<u32>) {
        let Some(t) = self.lib.get(id).filter(|t| !t.talk) else { return };
        let was = (id, t.snooze, t.tired);
        // 十四到二十一天，每首不一样，免得一起收的又一起回来
        let until = library::now() + (14 + seed() % 8) * DAY;
        let cur = self.ses.queue.current().map(|e| e.id);
        let to = to.filter(|x| *x != id && (Some(*x) != cur || self.air.is_some()) && self.lib.get(*x).is_some());
        // 先排进新的再记样子，撤销时队列才接得回去
        let mut key = None;
        if let Some(to) = to {
            if self.ses.queue.entries.is_empty() {
                self.ses.queue.push(to);
                key = self.ses.queue.entries.first().map(|e| e.key);
            } else {
                self.ses.queue.play_next(to);
                key = self.ses.queue.entries.get(self.ses.queue.index + 1).map(|e| e.key);
            }
        }
        self.can_undo(Undo { queue: Some(self.ses.queue.clone()), tired: Some(was), ..Undo::default() });
        // 说过一直别放的，还是一直
        self.each(&[id], |t| {
            if t.snooze != u64::MAX {
                (t.snooze, t.tired) = (t.snooze.max(until), true);
            }
        });
        match key {
            Some(key) => {
                self.ses.queue.jump(key);
                self.ses.queue.remove(|e| e.id == id);
                self.queue_changed();
                self.start_current(0.0);
            }
            None => self.drop_entries(|e| e.id == id),
        }
    }

    /// 随机之后别让同一位艺人连着来。
    fn spread(&mut self) {
        if self.ses.queue.shuffle {
            let lib = &self.lib;
            self.ses.queue.spread(|id| {
                let artist = lib.get(id).map_or("", |t| t.artist.as_str());
                artist.bytes().fold(0, |h: u64, b| h.wrapping_mul(131).wrapping_add(b as u64 + 1))
            });
        }
    }

    fn each(&mut self, ids: &[u32], f: impl Fn(&mut Track)) {
        for id in ids {
            if let Some(t) = self.lib.get_mut(*id) {
                f(t);
            }
        }
        self.tracks_changed(ids);
    }

    /// 只有这几首变了，不用把整个曲库再发一遍。
    fn tracks_changed(&mut self, ids: &[u32]) {
        self.index = None;
        self.lib_dirty.get_or_insert_with(Instant::now);
        let tracks: Vec<Track> = ids.iter().filter_map(|i| self.lib.get(*i)).cloned().collect();
        (self.emit)(Event::Tracks { tracks });
        if self.refresh_lists() {
            self.lists_changed();
        }
    }

    fn library_changed(&mut self) {
        self.index = None;
        (self.emit)(Event::Folders { folders: self.lib.folders.clone() });
        (self.emit)(Event::Library { tracks: self.lib.tracks.clone() });
        if self.refresh_lists() {
            self.send_lists();
        }
    }

    fn refresh_lists(&mut self) -> bool {
        let sounds = &self.sounds;
        let bpm = |id: u32| sounds.get(&id).map_or(0.0, |s| s.bpm);
        self.lists.refresh(&self.lib.tracks, &Facts { now: library::now(), zone: self.zone, bpm: &bpm })
    }

    /// 记一步，最多留二十步
    fn can_undo(&mut self, step: Undo) {
        if self.undo.len() >= 20 {
            self.undo.remove(0);
        }
        self.undo.push(step);
    }

    fn keep_list(&mut self, id: u32) {
        let list = self.lists.all.iter().position(|l| l.id == id).map(|i| (i, self.lists.all[i].clone()));
        self.can_undo(Undo { list, ..Undo::default() });
    }

    /// 读好的歌放进曲库，该通知的都通知到。
    fn take_in(&mut self, tracks: Vec<Track>) -> library::Added {
        let got = self.lib.add(tracks);
        self.forget(&got.stale);
        if got.n > 0 || !got.mended.is_empty() {
            self.lib_dirty.get_or_insert_with(Instant::now);
            self.library_changed();
            self.keep_listening();
        }
        got
    }

    /// 文件换成了另一段声音，以前听出来的不算数了。
    fn forget(&mut self, ids: &[u32]) {
        for id in ids {
            self.sounds.remove(id);
            self.words.remove(id);
            self.deaf.remove(id);
        }
        if !ids.is_empty() {
            self.sounds_dirty.get_or_insert_with(Instant::now);
        }
    }

    /// 后台把还没读过的歌词读进来，搜索用。平时只看旁边有歌词文件的；编号从 `from` 往后的，连标签里的也翻。
    fn read_words(&mut self, from: u32) {
        let todo: Vec<lyrics::Ask> =
            self.lib.tracks.iter().filter(|t| t.whole() && !self.words.contains_key(&t.id)).map(|t| lyrics::Ask { id: t.id, own: self.lyric_path(t.id), song: t.path.clone(), all: t.id >= from }).collect();
        if todo.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().name("words".into()).spawn(move || {
            let got = lyrics::gather(&todo);
            if !got.is_empty() {
                let _ = tx.send(Cmd::Words { got });
            }
        });
    }

    fn lists_changed(&mut self) {
        self.lists_dirty.get_or_insert_with(Instant::now);
        self.refresh_lists();
        self.send_lists();
    }

    fn send_lists(&self) {
        (self.emit)(Event::Lists { lists: self.lists.all.clone() });
    }

    fn remove_tracks(&mut self, ids: &[u32]) {
        let queue = Some(self.ses.queue.clone());
        let tracks: HashSet<u32> = self.lib.remove(&ids.iter().copied().collect()).into_iter().collect();
        if tracks.is_empty() {
            return;
        }
        self.can_undo(Undo { queue, tracks: tracks.clone(), ..Undo::default() });
        self.lib_dirty.get_or_insert_with(Instant::now);
        self.library_changed();
        self.drop_entries(|e| tracks.contains(&e.id));
    }

    // ---- 歌词

    fn lyric_path(&self, id: u32) -> PathBuf {
        self.dir.join("lyrics").join(format!("{id}.lrc"))
    }

    fn raw_lyrics(&self, id: u32) -> Option<String> {
        let t = self.lib.get(id)?;
        lyrics::raw(&self.lyric_path(id), &t.path, t.whole())
    }

    fn send_lyrics(&mut self, id: u32) {
        let raw = self.raw_lyrics(id).unwrap_or_default();
        let mut got = lyrics::parse(&raw);
        // 看到的和搜得到的要一样
        let words = lyrics::words(&got);
        if self.words.get(&id).map_or("", |w| w.as_str()) != words {
            if words.is_empty() { self.words.remove(&id) } else { self.words.insert(id, words) };
            self.sounds_dirty.get_or_insert_with(Instant::now);
        }
        let turn: Option<fn(&str) -> String> = match self.prefs.lyric_script.as_str() {
            "hans" => Some(to_simple),
            "hant" => Some(to_full),
            _ => None,
        };
        if let Some(turn) = turn {
            for l in &mut got.lines {
                (l.text, l.also) = (turn(&l.text), turn(&l.also));
            }
        }
        let shift = self.ses.shifts.get(&id).copied().unwrap_or(0.0);
        (self.emit)(Event::Lyrics { id, lines: got.lines, timed: got.timed, shift, raw });
    }

    /// 联网查一次。开关没开，什么也不发。
    fn fetch(&mut self, id: u32, lyric: bool) {
        let Some(t) = self.lib.get(id).filter(|_| self.prefs.online) else { return };
        let (t, tx) = (t.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let got = std::panic::catch_unwind(|| match lyric {
                true => net::lyrics(&t.title, &t.artist, t.secs).map(|x| x.map(String::into_bytes)),
                false => net::cover(&t.album, &t.artist),
            });
            let _ = tx.send(Cmd::Fetched { id, lyric, got: got.unwrap_or_else(|_| Err(String::new())) });
        });
    }

    fn fetched(&mut self, id: u32, lyric: bool, got: Result<Option<Vec<u8>>, String>) {
        let said = match got {
            Err(_) => "netFailed",
            Ok(None) if lyric => "noLyrics",
            Ok(None) => "noCover",
            Ok(Some(bytes)) if lyric => {
                self.handle(Cmd::LyricSave { id, text: String::from_utf8_lossy(&bytes).into_owned() });
                "gotLyrics"
            }
            Ok(Some(bytes)) => {
                let name = library::save_cover(&bytes, &self.dir.join("covers"), &Mutex::default());
                let album = self.lib.get(id).map(|t| (t.album.clone(), t.artist.clone()));
                match name.zip(album) {
                    Some((name, (album, artist))) => {
                        let same = |t: &&Track| t.id == id || (!album.is_empty() && t.album == album && t.artist == artist && t.cover.is_none());
                        let ids: Vec<u32> = self.lib.tracks.iter().filter(same).map(|t| t.id).collect();
                        self.each(&ids, |t| t.cover = Some(name.clone()));
                        "gotCover"
                    }
                    None => "noCover",
                }
            }
        };
        (self.emit)(Event::Done { what: said, n: id as usize, bad: 0, name: String::new() });
    }

    // ---- 标签

    fn tag(&mut self, ids: Vec<u32>, edit: Edit, file: bool) {
        // 先改曲库，界面马上就看到；写文件放到后台
        let cover = edit.cover.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| library::save_cover(&b, &self.dir.join("covers"), &Mutex::default()));
        if self.scanning {
            self.touched.extend(&ids);
        }
        // 改之前叫什么，是不是已经有没写进文件的改动
        let was: HashMap<u32, (String, bool)> = ids.iter().filter_map(|i| self.lib.get(*i)).map(|t| (t.id, (t.title.clone(), t.mine))).collect();
        self.each(&ids, |t| {
            edit.apply(t);
            if cover.is_some() {
                t.cover = cover.clone();
            }
            // 真的写进文件了再去掉这个记号；写不了、没写完就退出的，重读标签时才不会把改动盖掉
            t.mine = true;
        });
        let whole: Vec<Track> = ids.iter().filter_map(|i| self.lib.get(*i)).filter(|t| t.whole()).cloned().collect();
        let parts = ids.iter().filter_map(|i| self.lib.get(*i)).filter(|t| !t.whole()).map(|t| t.title.clone()).collect::<Vec<_>>();
        if file && !parts.is_empty() {
            // 整轨里的一首没有自己的文件，只能改在曲库里
            (self.emit)(Event::Done { what: "tagParts", n: parts.len(), bad: 0, name: String::new() });
            if whole.is_empty() {
                return;
            }
        }
        if !file || whole.is_empty() {
            return (self.emit)(Event::Done { what: "tagged", n: ids.len(), bad: 0, name: String::new() });
        }
        // Windows 不让换掉正开着的文件，先放开
        let busy = self.ses.queue.current().is_some_and(|e| ids.contains(&e.id));
        if busy && cfg!(windows) {
            self.pause();
            self.out.release();
            self.state();
        }
        self.out.unfollow();
        self.followed = None;
        let songs = whole
            .into_iter()
            .map(|t| {
                // 换字的时候，每首的歌名各不相同；没换到字的，歌名不动
                let (name, mine) = was.get(&t.id).cloned().unwrap_or_default();
                let new = edit.swap.as_ref().filter(|_| name != t.title).map(|_| t.title.clone());
                let mut own = Edit { title: new.or_else(|| edit.title.clone()), ..edit.clone() };
                if mine {
                    // 以前只改在曲库里的，这次一起写进去，不然写完重读又变回旧的
                    own = Edit {
                        title: Some(t.title.clone()),
                        artist: Some(t.artist.clone()),
                        album: Some(t.album.clone()),
                        genre: Some(t.genre.clone()),
                        year: Some(t.year),
                        no: Some(t.no),
                        disc: Some(t.disc),
                        ..own
                    };
                }
                (own, t)
            })
            .collect::<Vec<_>>();
        // 没写完就退出的，下次打开接着写
        self.lib.unwritten.extend(songs.iter().map(|(_, t)| t.id));
        let (tx, covers) = (self.tx.clone(), self.dir.join("covers"));
        let pen = self.pen.get_or_insert_with(|| Pen::new(tx, covers));
        let _ = pen.jobs.send(songs);
    }

    /// 旧版曲库没有流派和年代，悄悄重读一遍补上。
    fn upgrade_tags(&mut self) {
        if self.lib.tags < library::TAGS {
            if self.lib.tracks.is_empty() {
                self.lib.tags = library::TAGS;
            } else {
                self.reread(Vec::new(), true);
            }
        }
    }

    fn reread(&mut self, ids: Vec<u32>, quiet: bool) {
        if self.scanning {
            if !quiet {
                (self.emit)(Event::Done { what: "busy", n: 0, bad: 0, name: String::new() });
            }
            return;
        }
        let files: Vec<PathBuf> =
            self.lib.tracks.iter().filter(|t| if ids.is_empty() { !t.mine } else { ids.contains(&t.id) }).filter(|t| t.whole() && t.path.exists()).map(|t| t.path.clone()).collect();
        self.scanning = true;
        self.touched.clear();
        // 点名要“用回文件里写的”，自己改过的也换掉
        let back = !ids.is_empty();
        let (tx, covers) = (self.tx.clone(), self.dir.join("covers"));
        std::thread::spawn(move || {
            let (tracks, _) = library::scan(&files, &covers, |_| {});
            let _ = tx.send(Cmd::Reread2 { tracks, quiet, back });
        });
    }

    // ---- 听曲库

    /// 后台一次听一首，听完一首再给下一首。放歌的时候放慢一半，不和播放抢。
    fn keep_listening(&mut self) {
        if self.ears || !self.prefs.listen {
            return;
        }
        let todo = |t: &&Track| !self.sounds.contains_key(&t.id) && !self.deaf.contains(&t.id);
        // 正在放的先听，这样“相似的歌”马上能用
        let next = self.ses.queue.current().and_then(|e| self.lib.get(e.id)).filter(todo).or_else(|| self.lib.tracks.iter().find(todo));
        // 每听完十首报一次进度，数一遍整个曲库也只在这时候
        if next.is_none() || self.sounds.len() % 10 == 0 {
            let total = self.lib.tracks.len();
            let done = total - self.lib.tracks.iter().filter(todo).count();
            (self.emit)(Event::Ears { done, total });
        }
        let Some(t) = next.cloned() else { return };
        self.ears = true;
        let (tx, own, playing) = (self.tx.clone(), self.lyric_path(t.id), self.playing);
        let _ = std::thread::Builder::new().name("ears".into()).spawn(move || {
            let began = Instant::now();
            let sound = std::panic::catch_unwind(|| ears::listen(&t.path, t.start, t.secs)).ok().flatten();
            let words = lyrics::raw(&own, &t.path, t.whole()).map(|r| lyrics::words(&lyrics::parse(&r))).unwrap_or_default();
            if playing {
                std::thread::sleep(began.elapsed().min(Duration::from_secs(3)));
            }
            let _ = tx.send(Cmd::Heard { id: t.id, sound, words });
        });
    }

    // ---- 收听记录

    fn count_listen(&mut self) {
        let pos = self.pos();
        if let Some((_, _, secs, last)) = &mut self.listening {
            let step = pos - *last;
            // 跳转不算在内
            if step > 0.0 && step < 1.5 {
                *secs += step;
            }
            *last = pos;
        }
    }

    fn finish_listen(&mut self) {
        let Some((id, began, secs, last)) = self.listening.take() else { return };
        let Some(dur) = self.lib.get(id).map(|t| t.secs) else { return };
        if self.lib.get(id).is_some_and(|t| t.talk) {
            return self.talk_heard(id, last, dur);
        }
        if dur > LONG {
            if last > 60.0 && last < dur - 60.0 {
                self.ses.marks.insert(id, last);
            } else {
                self.ses.marks.remove(&id);
            }
        }
        if secs < 1.0 || !self.prefs.history {
            return;
        }
        let l = Listen(id, began, (secs * 10.0).round() as f32 / 10.0, dur as f32, self.zone);
        if self.history.add(l).is_err() && !self.warned {
            self.warned = true;
            (self.emit)(Event::Trouble { what: Trouble::CannotSave, title: String::new() });
        }
        self.each(&[id], |t| {
            t.last = began;
            if l.full() {
                t.plays += 1;
            } else if l.skipped() {
                t.skips += 1;
            }
        });
    }

    // ---- 接下一首

    /// 快放完时，把下一首接在后面，或者叠着淡进来。
    fn plan_next(&mut self) {
        let Some(cur) = self.ses.queue.current() else { return };
        let left = (self.stop_at(cur.id) - self.pos()) / self.speed();
        if self.sleep_end || self.b.is_some() || left > 15.0 {
            if self.followed.take().is_some() {
                self.out.unfollow();
            }
            return;
        }
        // 播客放完就停，不往后接歌
        if self.prefs.autoplay && self.no_more != Some(cur.key) && self.ses.queue.upcoming().is_none() && self.lib.get(cur.id).is_some_and(|t| !t.talk) {
            self.play_on(cur.id);
            if self.ses.queue.upcoming().is_none() {
                self.no_more = Some(cur.key);
            }
        }
        let next = self.ses.queue.upcoming();
        // 接好之后队列又变了，换掉
        if self.followed.is_some() && self.followed != next.map(|e| e.key) {
            self.out.unfollow();
            self.followed = None;
        }
        let Some(next) = next else { return };
        let fade = self.prefs.fade;
        let blend = fade > 0.0 && self.lib.get(cur.id).zip(self.lib.get(next.id)).is_some_and(|(a, b)| {
            // 同一张专辑接着放，按原样无缝；太短的歌不叠
            let same = !a.album.is_empty() && a.album == b.album && !self.ses.queue.shuffle;
            !same && !a.talk && !b.talk && a.secs > fade * 3.0 && b.secs > fade * 3.0
        });
        if blend {
            if left <= fade && self.ses.queue.advance(true) {
                self.finish_listen();
                self.a = None;
                if self.load(0.0, true, left.max(0.3)).is_ok() {
                    self.begin_listen();
                    self.remember();
                    self.state();
                } else {
                    self.start_current(0.0);
                }
            }
        } else if left < AHEAD && self.followed.is_none() {
            let Some(song) = self.lib.get(next.id).cloned() else { return };
            let song = self.song(&song, 0.0);
            // 打不开就算了，等这首放完按老办法换歌，那时会说清楚
            let ok = self.out.follow(&song.lend()).is_ok();
            let _ = ok;
            self.followed = Some(next.key);
        }
    }

    /// 已经无缝接到下一首了，把队列和显示跟上。
    fn next_began(&mut self) {
        self.finish_listen();
        if let Some(key) = self.followed.take() {
            self.ses.queue.jump(key);
        }
        self.a = None;
        self.ses.pos = 0.0;
        self.alive = (Instant::now(), 0.0, 0);
        self.begin_listen();
        self.remember();
        self.touch();
        self.keep_listening();
        self.state();
    }

    /// 队列到头了，再接一段相似的。
    fn play_on(&mut self, id: u32) {
        let had: HashSet<u32> = self.ses.queue.entries.iter().map(|e| e.id).collect();
        let mut ids = self.taste(|t| t.radio(id, 10, &had));
        if ids.is_empty() {
            ids = self.taste(|t| t.guess(10, 0)).into_iter().map(|p| p.id).filter(|i| !had.contains(i)).collect();
        }
        if !ids.is_empty() {
            ids.iter().for_each(|&i| self.ses.queue.push(i));
            self.queue_changed();
        }
    }

    /// 到点了就轻轻停下。
    fn check_sleep(&mut self) {
        let Some(at) = self.sleep_at else { return };
        let left = at.saturating_duration_since(Instant::now()).as_secs_f64();
        if left <= 0.0 {
            self.sleep_at = None;
            self.pause();
            self.out.release();
            self.out.set_quiet(0.0);
            self.state();
        } else {
            self.out.set_quiet(1.0 - (left / 12.0).min(1.0) as f32);
        }
    }

    /// 停着的时候定时已经过了点，就不算数了，不然一按播放又马上停。
    fn drop_old_sleep(&mut self) {
        if !self.playing && self.sleep_at.is_some_and(|t| t <= Instant::now()) {
            self.sleep_at = None;
            self.out.set_quiet(0.0);
        }
    }

    fn after_import(&mut self, then: Then) {
        let mut by: HashMap<PathBuf, Vec<u32>> = HashMap::new();
        if !matches!(then, Then::Nothing) {
            self.lib.tracks.iter().for_each(|t| by.entry(t.path.clone()).or_default().push(t.id));
        }
        let ids = |files: &[PathBuf]| -> Vec<u32> {
            let mut seen = HashSet::new();
            files.iter().filter_map(|f| by.get(library::tidy(f).as_path())).flatten().copied().filter(|i| seen.insert(*i)).collect()
        };
        match then {
            Then::Nothing => {}
            Then::Play(files) => {
                let ids = ids(&files);
                self.play_in_order(ids);
            }
            Then::List(name, files, lost) => {
                // 写着从第几秒开始的，只要整轨里那一首；没写的整份都要
                let mut seen = HashSet::new();
                let mut out = Vec::new();
                for (path, start) in files {
                    let all = ids(std::slice::from_ref(&path));
                    let one = start.and_then(|s| all.iter().copied().find(|i| self.lib.get(*i).is_some_and(|t| (t.start - s).abs() < 0.01)));
                    out.extend(one.map_or(all, |i| vec![i]).into_iter().filter(|i| seen.insert(*i)));
                }
                let ids = out;
                let n = ids.len();
                self.lists.make(name.clone(), ids, None);
                self.lists_changed();
                (self.emit)(Event::Done { what: "listRead", n, bad: lost, name });
            }
        }
    }

    fn import(&mut self, paths: Vec<PathBuf>) {
        self.import_then(paths, Then::Nothing);
    }

    fn import_then(&mut self, paths: Vec<PathBuf>, then: Then) {
        // 排队等的也先记下文件夹，没轮到就退出，下次打开会接着读
        self.lib.follow(&paths);
        self.lib_dirty.get_or_insert_with(Instant::now);
        if self.scanning {
            self.waiting.push((paths, then));
            return;
        }
        self.scanning = true;
        let (tx, emit, covers) = (self.tx.clone(), self.emit.clone(), self.dir.join("covers"));
        std::thread::spawn(move || {
            let files = library::collect(&paths);
            let total = files.len();
            emit(Event::Scanning { done: 0, total });
            let (tracks, bad) = library::scan(&files, &covers, |done| {
                if done % 8 == 0 || done == total {
                    emit(Event::Scanning { done, total });
                }
            });
            let _ = tx.send(Cmd::Imported { tracks, bad, then });
        });
    }

    fn import_waiting(&mut self) {
        if !self.waiting.is_empty() {
            let (paths, then) = self.waiting.remove(0);
            self.import_then(paths, then);
        }
    }

    /// 悄悄看一遍加过的文件夹。没有新歌就什么也不说，除非是用户点的。
    fn look(&mut self, asked: bool) {
        if self.scanning && asked {
            (self.emit)(Event::Done { what: "busy", n: 0, bad: 0, name: String::new() });
        }
        if self.scanning || (self.lib.folders.is_empty() && !asked) {
            return;
        }
        self.scanning = true;
        self.looked = Some(Instant::now());
        let (tx, covers, folders) = (self.tx.clone(), self.dir.join("covers"), self.lib.folders.clone());
        let known: Vec<(u32, PathBuf)> = self.lib.tracks.iter().map(|t| (t.id, t.path.clone())).collect();
        let mut skip: HashSet<PathBuf> = self.lib.hidden.iter().cloned().collect();
        if !asked {
            skip.extend(self.unreadable.iter().cloned());
        }
        std::thread::spawn(move || {
            let (files, gone) = library::look(&folders, &known, &skip, !asked);
            let (tracks, _) = library::scan(&files, &covers, |_| {});
            let _ = tx.send(Cmd::Looked { tracks, tried: files, gone, asked });
        });
    }

    fn drop_entries(&mut self, gone: impl Fn(&crate::queue::Entry) -> bool) {
        let hit = self.ses.queue.remove(gone);
        self.queue_changed();
        if hit && self.air.is_some() {
            self.ses.pos = 0.0;
        } else if hit {
            self.finish_listen();
            if self.ses.queue.current().is_some() {
                self.change_track();
            } else {
                self.playing = false;
                self.ses.pos = 0.0;
                self.out.release();
                self.settle = 32;
                self.state();
            }
        }
    }

    /// 换到队列当前这首；原来在放就接着放，原来停着就只换不放。
    fn change_track(&mut self) {
        (self.a, self.b) = (None, None);
        if self.playing {
            self.start_current(0.0);
        } else {
            self.finish_listen();
            self.out.release();
            self.ses.pos = 0.0;
            self.touch();
            self.state();
        }
    }

    /// 从头播放当前这首。放不了就提示并跳到下一首，最多把队列试一遍。
    /// 连着三首都找不到文件，多半是移动硬盘没接上：停在原来那首，不再往下翻。
    fn start_current(&mut self, mut at: f64) {
        self.drop_old_sleep();
        self.leave_air();
        let here = self.ses.queue.current().map(|e| e.id);
        if at == 0.0 || self.listening.is_some_and(|l| Some(l.0) != here) {
            self.finish_listen();
            (self.a, self.b) = (None, None);
        }
        if at == 0.0 {
            at = self.kept_at(here);
        }
        let start = self.ses.queue.index;
        let first = at;
        let mut gone = 0;
        for _ in 0..self.ses.queue.entries.len() {
            match self.load(at, true, 0.0) {
                Ok(()) => {
                    self.begin_listen();
                    self.remember();
                    return self.state();
                }
                Err(OpenError::NoDevice) => break,
                Err(e) => {
                    gone = if e == OpenError::Missing { gone + 1 } else { 0 };
                    if gone == 3 {
                        self.ses.queue.index = start;
                        self.ses.pos = first;
                        self.touch();
                        (self.emit)(Event::Trouble { what: Trouble::Offline, title: String::new() });
                        break;
                    }
                    let last = self.ses.queue.index + 1 >= self.ses.queue.entries.len();
                    if last || !self.ses.queue.advance(false) {
                        break;
                    }
                    // 换了一首，上一首的位置不能带过来
                    at = self.kept_at(self.ses.queue.current().map(|e| e.id));
                }
            }
        }
        self.playing = false;
        self.settle = 32;
        self.state();
    }

    /// 长音频和播客，上次听到第几秒
    fn kept_at(&mut self, id: Option<u32>) -> f64 {
        let Some(id) = id else { return 0.0 };
        let mark = if self.prefs.resume { self.ses.marks.get(&id).copied().unwrap_or(0.0) } else { 0.0 };
        if mark > 0.0 { mark } else { self.shows.by_track(id).map_or(0.0, |e| e.at) }
    }

    fn begin_listen(&mut self) {
        if self.listening.is_none() {
            self.listening = self.ses.queue.current().map(|e| (e.id, library::now(), 0.0, self.ses.pos));
        }
    }

    /// 这首歌放到第几秒算完；跳过静音时，会比全长短一点。
    fn stop_at(&self, id: u32) -> f64 {
        let Some(t) = self.lib.get(id) else { return 0.0 };
        match self.sounds.get(&id).filter(|_| self.prefs.trim) {
            Some(s) if s.tail > 0.0 => s.tail.min(t.secs),
            _ => t.secs,
        }
    }

    /// 响度对齐要乘多少。没听过的歌不动。
    fn level(&self, t: &Track) -> f32 {
        let Some(s) = self.sounds.get(&t.id) else { return 1.0 };
        let (lufs, peak) = match self.prefs.level.as_str() {
            "track" => (s.lufs, s.peak),
            "album" if !t.album.is_empty() => {
                // 整张专辑用同一个倍数，歌与歌之间的轻重不变
                let mates = self.lib.tracks.iter().filter(|x| x.album == t.album && (x.artist == t.artist || x.path.parent() == t.path.parent())).filter_map(|x| self.sounds.get(&x.id));
                let (mut sum, mut n, mut peak) = (0.0, 0, 0.0f32);
                for m in mates {
                    (sum, n, peak) = (sum + 10f32.powf(m.lufs / 10.0), n + 1, peak.max(m.peak));
                }
                (10.0 * (sum / n.max(1) as f32).log10(), peak)
            }
            "album" => (s.lufs, s.peak),
            _ => return 1.0,
        };
        // 抬高时留意峰值，最多让限幅器收 2 dB
        let up = 10f32.powf((TARGET - lufs).clamp(-14.0, 10.0) / 20.0);
        up.min(1.25 / peak.max(0.05)).max(0.2)
    }

    fn song(&self, t: &Track, at: f64) -> Ready {
        let trim = self.sounds.get(&t.id).filter(|s| self.prefs.trim && s.tail > 0.0);
        let at = if at == 0.0 { trim.map_or(0.0, |s| s.lead) } else { at };
        Ready {
            path: t.path.clone(),
            start: t.start,
            end: trim.map_or(t.end, |s| t.start + s.tail),
            at,
            level: self.level(t),
            speed: if t.talk { self.prefs.talk_speed } else { self.prefs.speed },
            pitch: self.prefs.pitch,
        }
    }

    /// 正在放的这首用的快慢
    fn speed(&self) -> f64 {
        let talk = self.ses.queue.current().and_then(|e| self.lib.get(e.id)).is_some_and(|t| t.talk);
        if talk { self.prefs.talk_speed } else { self.prefs.speed }
    }

    /// 把正在放的专辑记到“最近”最前面。同一张专辑只留一条。
    fn remember(&mut self) {
        let Some(id) = self.ses.queue.current().map(|e| e.id) else { return };
        let Some(album) = self.lib.get(id).filter(|t| !t.talk).map(|t| t.album.clone()) else { return };
        let lib = &self.lib;
        self.ses.recent.retain(|&r| lib.get(r).is_some_and(|t| t.album != album));
        self.ses.recent.insert(0, id);
        self.ses.recent.truncate(8);
    }

    /// `over` 大于 0 时和上一首叠着过渡。
    fn load(&mut self, at: f64, play: bool, over: f64) -> Result<(), OpenError> {
        let Some(track) = self.ses.queue.current().and_then(|e| self.lib.get(e.id)) else {
            return Err(OpenError::Missing);
        };
        let title = track.title.clone();
        let song = self.song(track, at);
        self.followed = None;
        let result = self.out.open(&song.lend(), play, over);
        match &result {
            Ok(()) => {
                self.playing = play;
                self.ses.pos = at;
                self.paused_at = Instant::now();
                self.alive = (Instant::now(), at, self.alive.2);
            }
            Err(e) => {
                self.playing = false;
                // 上一首还在响的话要停掉，界面已经换到这一首了
                self.out.release();
                self.ses.pos = if *e == OpenError::NoDevice { at } else { 0.0 };
                let what = match e {
                    OpenError::Missing => Trouble::Missing,
                    OpenError::Unplayable => Trouble::Unplayable,
                    OpenError::NoDevice => Trouble::NoDevice,
                };
                (self.emit)(Event::Trouble { what, title });
            }
        }
        self.touch();
        result
    }

    fn resume(&mut self) {
        if self.playing {
            return;
        }
        self.drop_old_sleep();
        if self.air.is_some() {
            return self.retune();
        }
        if self.ses.queue.current().is_none() {
            return;
        }
        if self.out.is_open() && !self.out.is_broken() && !self.out.ended() {
            self.out.play();
            self.playing = true;
            self.alive = (Instant::now(), self.pos(), 0);
        } else {
            self.sync_pos();
            let at = self.ses.pos;
            self.start_current(at);
        }
    }

    fn pause(&mut self) {
        if self.air.is_some() {
            return self.hush();
        }
        if self.playing {
            self.out.pause();
            self.playing = false;
            self.settle = 32;
            self.paused_at = Instant::now();
            self.sync_pos();
            self.touch();
        }
    }

    fn seek(&mut self, to: f64) {
        if self.air.is_some() {
            return;
        }
        let dur = self.dur();
        if dur <= 0.0 || !to.is_finite() {
            return;
        }
        let to = to.clamp(0.0, (dur - 0.3).max(0.0));
        if self.out.is_open() {
            let playing = self.playing;
            let _ = self.load(to, playing, 0.0);
            if let Some(l) = &mut self.listening {
                l.3 = to;
            }
        } else {
            self.ses.pos = to;
            self.touch();
        }
    }

    fn dur(&self) -> f64 {
        self.ses.queue.current().and_then(|e| self.lib.get(e.id)).map_or(0.0, |t| t.secs)
    }

    fn pos(&self) -> f64 {
        if self.air.is_some() {
            return self.ses.pos; // 队列停在原处等着
        }
        self.out.position().unwrap_or(self.ses.pos).min(self.dur())
    }

    /// 只记“哪首、第几秒”，几十个字节，不等它落盘，不费电
    fn note_place(&mut self) {
        self.noted = Instant::now();
        if let Some(e) = self.ses.queue.current().filter(|_| self.air.is_none()) {
            let _ = std::fs::write(self.dir.join("place"), format!("{} {:.1}", e.id, self.pos()));
        }
    }

    fn sync_pos(&mut self) {
        self.ses.pos = self.pos();
    }

    fn touch(&mut self) {
        self.ses_dirty.get_or_insert_with(Instant::now);
    }

    fn queue_changed(&mut self) {
        self.touch();
        (self.emit)(Event::Queue { entries: self.ses.queue.entries.clone() });
        self.state();
    }

    fn state(&self) {
        (self.emit)(Event::State(State {
            current: self.ses.queue.current().map(|e| e.id),
            playing: self.playing,
            pos: self.shown_pos(),
            dur: if self.air.is_some() { 0.0 } else { self.dur() },
            volume: self.ses.volume,
            muted: self.ses.muted,
            shuffle: self.ses.queue.shuffle,
            repeat: self.ses.queue.repeat,
            index: self.ses.queue.index,
            theme: self.ses.theme.clone(),
            recent: self.ses.recent.clone(),
            a: self.a,
            b: self.b,
            sleep: match self.sleep_at {
                Some(t) => t.saturating_duration_since(Instant::now()).as_secs_f64().max(0.1),
                None if self.sleep_end => -1.0,
                None => 0.0,
            },
            radio: self.air.as_ref().map(|a| a.show.clone()),
            track: self.ses.queue.current().filter(|_| self.air.is_none()).and_then(|e| self.lib.get(e.id)).map(|t| Box::new(t.clone())),
        }));
    }

    /// 界面上的时间：听电台时是听了多久。
    fn shown_pos(&self) -> f64 {
        if self.air.is_some() { self.out.position().unwrap_or(0.0) } else { self.pos() }
    }

    fn send_stations(&mut self) {
        let saved = store::save(&self.dir.join("stations.json"), &self.stations);
        if saved.is_err() {
            (self.emit)(Event::Trouble { what: Trouble::CannotSave, title: String::new() });
        }
        (self.emit)(Event::Stations { stations: self.stations.all.clone() });
    }

    /// 开始听一个电台。设置里没打开联网，就什么都不发。
    fn tune(&mut self, id: u32) {
        let Some(s) = self.stations.all.iter().find(|s| s.id == id).cloned() else { return };
        if !self.prefs.online {
            return (self.emit)(Event::Done { what: "radioOff", n: 0, bad: 0, name: s.name });
        }
        if self.air.is_none() {
            self.finish_listen();
            self.sync_pos();
            (self.a, self.b) = (None, None);
        }
        self.leave_air();
        self.drop_old_sleep();
        self.air = Some(Air { show: OnAir { id, name: s.name, ..OnAir::default() }, url: s.url, live: None, tries: 0, since: Instant::now() });
        self.retune();
    }

    /// 连上（或重连）现在这个电台。连接在别的线程做，界面不用等。
    fn retune(&mut self) {
        self.out.release();
        self.turn += 1;
        let Some(a) = &mut self.air else { return };
        if let Some(l) = a.live.take() {
            l.stop();
        }
        a.show.waiting = true;
        a.since = Instant::now();
        let (url, turn, tx) = (a.url.clone(), self.turn, self.tx.clone());
        std::thread::spawn(move || {
            let got = std::panic::catch_unwind(|| radio::tune(&url)).unwrap_or(Err(radio::Trouble::Unplayable));
            if let Err(std::sync::mpsc::SendError(Cmd::Tuned { got: Ok(live), .. })) = tx.send(Cmd::Tuned { turn, got }) {
                live.stop();
            }
        });
        self.playing = true;
        self.state();
    }

    fn tuned(&mut self, turn: u32, got: Result<Arc<Live>, radio::Trouble>) {
        let wanted = turn == self.turn && self.playing;
        let Some(a) = self.air.as_mut().filter(|_| wanted) else {
            if let Ok(live) = got {
                live.stop(); // 等的时候又不听了
            }
            return;
        };
        match got {
            Ok(live) => {
                a.show.format = live.format.clone();
                a.live = Some(live.clone());
                a.since = Instant::now();
                if self.out.tune(live).is_err() {
                    self.hush();
                    (self.emit)(Event::Trouble { what: Trouble::NoDevice, title: String::new() });
                }
            }
            Err(e) => {
                let name = a.show.name.clone();
                self.hush();
                (self.emit)(Event::Done { what: if e == radio::Trouble::Unreachable { "radioFailed" } else { "radioUnplayable" }, n: 0, bad: 0, name });
            }
        }
        self.state();
    }

    /// 停下，但还留在这个电台，再点播放就重连。直播停久了接不上，所以不留缓冲。
    fn hush(&mut self) {
        self.turn += 1;
        if let Some(a) = &mut self.air {
            if let Some(l) = a.live.take() {
                l.stop();
            }
            a.show.waiting = false;
            a.show.song.clear();
        }
        self.out.release();
        self.playing = false;
        self.settle = 32;
    }

    /// 不听电台了，回到队列。
    fn leave_air(&mut self) {
        if self.air.is_some() {
            self.hush();
            self.air = None;
        }
    }

    fn other_station(&mut self, way: isize) {
        let all = &self.stations.all;
        let at = self.air.as_ref().and_then(|a| all.iter().position(|s| s.id == a.show.id)).unwrap_or(0) as isize;
        if all.len() > 1 {
            let id = all[(at + way).rem_euclid(all.len() as isize) as usize].id;
            self.tune(id);
        }
    }

    fn tick_air(&mut self) {
        if !self.playing {
            return;
        }
        self.check_sleep();
        if self.out.is_broken() {
            if self.out.device_gone() {
                return self.stop_for_unplug();
            }
            return self.retune();
        }
        let Some(a) = &mut self.air else { return };
        let Some(live) = &a.live else { return };
        let (song, waiting) = (live.song(), live.waiting());
        if !waiting && a.since.elapsed() > Duration::from_secs(10) {
            a.tries = 0;
        }
        // 断了，或者很久都没有新的声音：自己重连两次，再不行就说一声
        let stuck = waiting && a.since.elapsed() > Duration::from_secs(20);
        if !waiting {
            a.since = if a.tries > 0 { a.since } else { Instant::now() };
        }
        if live.over() || stuck {
            a.tries += 1;
            if a.tries <= 2 {
                return self.retune();
            }
            let name = a.show.name.clone();
            self.hush();
            (self.emit)(Event::Done { what: "radioLost", n: 0, bad: 0, name });
            return self.state();
        }
        if a.show.song != song || a.show.waiting != waiting {
            (a.show.song, a.show.waiting) = (song, waiting);
            self.state();
        }
    }

    /// 改动后稍等一会儿再写盘，连续操作只写一次。没存下的过一会儿再试，不丢。
    fn save(&mut self, now: bool) {
        let mut ok = true;
        let mut wrote = false;
        let mut keep = |due: &mut Option<Instant>, wait: Duration, save: &mut dyn FnMut() -> bool| {
            if !due.is_some_and(|t| now || t.elapsed() > wait) {
                return;
            }
            let done = save();
            // 盘满了、拔掉了：别一秒试一次
            *due = if done { None } else { Some(Instant::now() + SAVE_AGAIN) };
            ok &= done;
            wrote |= done;
        };
        let dir = &self.dir;
        keep(&mut self.lib_dirty, SAVE_AFTER, &mut || store::save(&dir.join("library.json"), &self.lib).is_ok());
        keep(&mut self.lists_dirty, SAVE_AFTER, &mut || store::save(&dir.join("lists.json"), &self.lists).is_ok());
        keep(&mut self.capsules_dirty, SAVE_AFTER, &mut || store::save(&dir.join("capsules.json"), &self.capsules).is_ok());
        keep(&mut self.pods_dirty, SAVE_AFTER, &mut || store::save(&dir.join("podcasts.json"), &self.shows).is_ok());
        keep(&mut self.prefs_dirty, SAVE_AFTER, &mut || store::save(&dir.join("prefs.json"), &self.prefs).is_ok());
        let sounds = if self.ears { SAVE_SOUNDS } else { Duration::ZERO };
        keep(&mut self.sounds_dirty, sounds, &mut || {
            let heard = Heard { sounds: std::mem::take(&mut self.sounds), words: std::mem::take(&mut self.words) };
            let done = store::save(&dir.join("heard.json"), &heard).is_ok();
            (self.sounds, self.words) = (heard.sounds, heard.words);
            done
        });
        if now || self.ses_dirty.is_some_and(|t| t.elapsed() > SAVE_AFTER) {
            self.sync_pos();
            let done = store::save(&self.dir.join("session.json"), &self.ses).is_ok();
            self.ses_dirty = if done { None } else { Some(Instant::now() + SAVE_AGAIN) };
            ok &= done;
            wrote |= done;
            self.note_place();
        }
        if !ok && !self.warned {
            self.warned = true;
            (self.emit)(Event::Trouble { what: Trouble::CannotSave, title: String::new() });
        } else if ok && wrote {
            // 又能存了；下次再出问题还要说
            self.warned = false;
        }
    }
}

/// 写标签的线程。一件一件按先后做：后改的后写，不会反过来盖掉。
struct Pen {
    jobs: Sender<Vec<(Edit, Track)>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: JoinHandle<()>,
}

impl Pen {
    fn new(tx: Sender<Cmd>, covers: PathBuf) -> Pen {
        let (jobs, rx) = channel::<Vec<(Edit, Track)>>();
        let stop: Arc<std::sync::atomic::AtomicBool> = Arc::default();
        let quit = stop.clone();
        let thread = std::thread::spawn(move || {
            for songs in rx {
                let (mut good, mut bad) = (Vec::new(), Vec::new());
                let tried = songs.iter().map(|(_, t)| t.id).collect();
                for (edit, t) in songs {
                    if quit.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                    match library::write_tags(&t.path, &edit) {
                        Ok(()) => good.push(t),
                        Err(e) => bad.push(format!("{}：{e}", t.title)),
                    }
                }
                let files: Vec<PathBuf> = good.iter().map(|t| t.path.clone()).collect();
                let (mut fresh, _) = library::scan(&files, &covers, |_| {});
                for f in &mut fresh {
                    f.id = good.iter().find(|t| t.path == f.path).map_or(0, |t| t.id);
                }
                if tx.send(Cmd::Tagged { was: good, tried, tracks: fresh, bad }).is_err() {
                    return;
                }
            }
        });
        Pen { jobs, stop, thread }
    }
}

fn guard(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

/// 随手记的位置：哪首、第几秒
fn place(dir: &Path) -> Option<(u32, f64)> {
    let text = std::fs::read_to_string(dir.join("place")).ok()?;
    let (id, pos) = text.trim().split_once(' ')?;
    Some((id.parse().ok()?, pos.parse().ok().filter(|p: &f64| p.is_finite() && *p >= 0.0)?))
}

/// 一首准备好要放的歌。和 `Song` 一样，只是自己拿着路径。
struct Ready {
    path: PathBuf,
    start: f64,
    end: f64,
    at: f64,
    level: f32,
    speed: f64,
    pitch: f64,
}

impl Ready {
    fn lend(&self) -> Song<'_> {
        Song { path: &self.path, start: self.start, end: self.end, at: self.at, level: self.level, speed: self.speed, pitch: self.pitch }
    }
}

fn seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64)
}
