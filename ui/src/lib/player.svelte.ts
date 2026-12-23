// 界面这边的状态。真正的播放、队列、存储都在 Rust 核心里，这里只收事件、发命令。
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { events } from './events';
import { nudge } from './press';
import { collate, speech, t as say, table, type Key } from './lang.svelte';

export type Track = {
  id: number;
  path: string;
  title: string;
  artist: string;
  album: string;
  disc: number;
  no: number;
  secs: number;
  cover: string | null;
  format: string;
  loved: boolean;
  genre: string;
  year: number;
  /** 时间都是 1970 年以来的秒数，0 是没有 */
  added: number;
  rating: number;
  plays: number;
  skips: number;
  last: number;
  /** 到什么时候之前先不放；-1 是一直 */
  snooze: number;
  /** 是听腻了才收起来的 */
  tired: boolean;
  /** 这首歌让我想起……自己写的一句 */
  memo: string;
  start: number;
  end: number;
  /** 只在陶音里改过，没写进文件 */
  mine: boolean;
  /** 播客的一集 */
  talk: boolean;
};
export type Tone = { on: boolean; eq: number[]; preamp: number; width: number; balance: number; karaoke: boolean; room: number };
export type Prefs = {
  language: string;
  tone: Tone;
  level: 'off' | 'track' | 'album';
  fade: number;
  trim: boolean;
  speed: number;
  talkSpeed: number;
  tidy: boolean;
  pitch: number;
  autoplay: boolean;
  resume: boolean;
  device: string;
  listen: boolean;
  history: boolean;
  online: boolean;
  lyricSize: number;
  lyricScript: 'as' | 'hans' | 'hant';
  lyricAlso: boolean;
  zoom: number;
  accent: string;
  face: string;
  notify: boolean;
  global: boolean;
  tray: boolean;
  /** 哪年出生，0 是没填 */
  born: number;
  keys: Record<string, string>;
};
export type Why =
  | { why: 'like'; id: number }
  | { why: 'tempo'; bpm: number }
  | { why: 'artist' | 'genre'; name: string }
  | { why: 'era'; year: number }
  | { why: 'forgot'; days: number }
  | { why: 'hour'; part: number }
  | { why: 'same' | 'timbre' | 'mood' | 'key' | 'together' | 'loved' | 'unheard' };
export type Pick = { id: number; why: Why[] };
export type Mix = { kind: 'around' | 'calm' | 'lively' | 'forgot' | 'fresh' | 'day' | 'teens' | 'capsule'; seed: number; ids: number[]; note: string };
export type Test = { field: string; op: string; value: string };
export type Rule = { all: boolean; tests: Test[]; limit: number; sort: string };
export type List = { id: number; name: string; folder: string; ids: number[]; rule: Rule | null };
export type Found = {
  q: string;
  ids: number[];
  artists: { name: string; n: number }[];
  albums: { name: string; artist: string; id: number }[];
  words: { id: number; line: string }[];
  close: string | null;
};
export type Lyrics = { id: number; lines: { t: number; text: string; also: string }[]; timed: boolean; shift: number; raw: string };
export type Stats = {
  secs: number;
  plays: number;
  songs: number;
  days: number;
  tracks: [number, number][];
  artists: [number, number, number][];
  albums: [number, number, number][];
  hours: number[];
  bars: number[];
  step: 'day' | 'month';
  streak: number;
};
export type Sound = { bpm: number; lufs: number; key: number; minor: boolean };
export type Station = { id: number; name: string; url: string };
export type Show = { id: number; url: string; title: string; author: string; about: string; cover: string | null; count: number; fresh: number; date: number };
export type Episode = { id: number; show: number; title: string; date: number; secs: number; about: string; done: boolean; at: number; fresh: boolean; track: number };
export type OnAir = { id: number; name: string; song: string; format: string; waiting: boolean };
export type Entry = { key: number; id: number };
export type Theme = 'system' | 'light' | 'dark';
type State = {
  current: number | null;
  playing: boolean;
  pos: number;
  dur: number;
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: 'off' | 'all' | 'one';
  index: number;
  theme: Theme;
  recent: number[];
  a: number | null;
  b: number | null;
  sleep: number;
  /** 正在听电台 */
  radio: OnAir | null;
};
type Core =
  | { kind: 'library'; tracks: Track[] }
  | { kind: 'queue'; entries: Entry[] }
  | ({ kind: 'state' } & State)
  | { kind: 'frame'; pos: number; bands: number[] }
  | { kind: 'scanning'; done: number; total: number }
  | { kind: 'scanned'; added: number; known: number; bad: number }
  | { kind: 'looked'; added: number; gone: number[]; asked: boolean }
  | ({ kind: 'prefs' } & Prefs)
  | { kind: 'tracks'; tracks: Track[] }
  | { kind: 'lists'; lists: List[] }
  | ({ kind: 'found' } & Found)
  | { kind: 'similar'; id: number; picks: Pick[] }
  | { kind: 'discover'; turn: number; guess: Pick[]; mixes: Mix[]; ask: number | null }
  | { kind: 'lately'; id: number; ids: number[] }
  | ({ kind: 'lyrics' } & Lyrics)
  | { kind: 'stats'; days: number; stats: Stats }
  | { kind: 'devices'; list: [string, string][] }
  | { kind: 'folders'; folders: string[] }
  | { kind: 'detail'; id: number; sound: Sound | null }
  | { kind: 'stations'; stations: Station[] }
  | { kind: 'pods'; shows: Show[]; kept: Episode[]; talks: Track[]; getting: number[] }
  | { kind: 'episodes'; show: number; list: Episode[] }
  | { kind: 'getting'; id: number; part: number }
  | { kind: 'podFound'; q: string; found: [string, string, string][] }
  | { kind: 'ears'; done: number; total: number }
  | { kind: 'done'; what: string; n: number; bad: number; name: string }
  | { kind: 'trouble'; what: 'missing' | 'offline' | 'unplayable' | 'noDevice' | 'cannotSave' | 'unplugged'; title: string };

export const send = (cmd: { do: string; [k: string]: unknown }) =>
  void invoke('send', { cmd }).catch((e) => {
    // 核心没听懂这条命令，别让人以为做成了
    console.error(cmd, e);
    player.say(say('这一步没做成，请再试一次'));
  });
/** 填的数字：空着、写了负数或小数，都收成核心认的整数 */
export const whole = (v: unknown) => Math.min(1e6, Math.max(0, Math.floor(Number(v) || 0)));
export const pick = (folder: boolean) => void invoke('pick', { what: folder ? 'folder' : 'files' });
/** 选一个文件，把路径拿回来 */
export const choose = (what: 'image' | 'list' | 'into' | 'opml') => invoke<string | null>('pick', { what });

export const byAlbum = (a: Track, b: Track) =>
  collate(a.artist || '\uffff', b.artist || '\uffff') || collate(a.album, b.album) || a.disc - b.disc || a.no - b.no || collate(a.title, b.title);

/** 菜单栏、托盘和选择框里的词，交给窗口外壳 */
const OUTSIDE: Key[] = [
  '陶音', '关于陶音', '隐藏陶音', '隐藏其他', '全部显示', '退出陶音', '编辑', '撤销', '重做', '剪切', '拷贝', '粘贴', '全选', '窗口', '最小化', '进入全屏', '关闭窗口',
  '选择图片', '选择歌单文件', '选择音乐文件夹', '选择音乐文件', '音乐', '导出歌单', '播放、暂停', '下一首', '上一首', '打开陶音', '选择存放的文件夹', '存成图片', '选择订阅列表', '存一份订阅列表',
];
export const DEFAULTS: Prefs = {
  language: 'system', tone: { on: false, eq: Array(10).fill(0), preamp: 0, width: 1, balance: 0, karaoke: false, room: 0 }, level: 'off', fade: 0, trim: false, speed: 1, talkSpeed: 1, tidy: false, pitch: 0,
  autoplay: false, resume: true, device: '', listen: true, history: true, online: false, lyricSize: 1, lyricScript: 'as', lyricAlso: true, zoom: 1, accent: 'clay', face: 'rings',
  notify: false, global: false, tray: false, born: 0, keys: {},
};

/** 把电台写成一首歌的样子 */
const air = (r: OnAir): Track => ({
  id: -1, path: '', title: r.song || r.name, artist: r.waiting ? say('正在连…') : r.song ? r.name : say('电台'), album: r.name, disc: 0, no: 0, secs: 0, cover: null, format: r.format, loved: false,
  genre: '', year: 0, added: 0, rating: 0, plays: 0, skips: 0, last: 0, snooze: 0, tired: false, memo: '', start: 0, end: 0, mine: false, talk: false,
});

class Player {
  tracks = $state.raw<Track[]>([]);
  queue = $state.raw<Entry[]>([]);
  s = $state.raw<State>({
    current: null, playing: false, pos: 0, dur: 0, volume: 0.7, muted: false, shuffle: false, repeat: 'off', index: 0, theme: 'system', recent: [], a: null, b: null, sleep: 0, radio: null,
  });
  prefs = $state.raw<Prefs>(DEFAULTS);
  lists = $state.raw<List[]>([]);
  stations = $state.raw<Station[]>([]);
  /** 订的播客，下载好的几集，正排着队下载的 */
  shows = $state.raw<Show[]>([]);
  kept = $state.raw<Episode[]>([]);
  talks = $state.raw<Track[]>([]);
  getting = $state.raw<number[]>([]);
  /** 正在下载的那一集到几成了 */
  part = $state.raw({ id: 0, part: 0 });
  /** 翻开的节目和它的每一集 */
  pod = $state(0);
  episodes = $state.raw<{ show: number; list: Episode[] } | null>(null);
  podFound = $state.raw<{ q: string; found: [string, string, string][] } | null>(null);
  folders = $state.raw<string[]>([]);
  found = $state.raw<Found | null>(null);
  similar = $state.raw<{ id: number; picks: Pick[] } | null>(null);
  discover = $state.raw<{ turn: number; guess: Pick[]; mixes: Mix[]; ask: number | null } | null>(null);
  /** 最近一个月还听过的别的歌 */
  lately = $state.raw<{ id: number; ids: number[] } | null>(null);
  lyrics = $state.raw<Lyrics | null>(null);
  stats = $state.raw<{ days: number; stats: Stats } | null>(null);
  devices = $state.raw<[string, string][]>([]);
  detail = $state.raw<{ id: number; sound: Sound | null } | null>(null);
  ears = $state.raw({ done: 0, total: 0 });
  /** 睡眠定时到点的时刻，按本机时钟 */
  sleepAt = $state(0);
  /** 每一帧都更新的位置，不触发界面，歌词掐时间用 */
  live = 0;
  pos = $state(0);
  loaded = $state(false);
  scan = $state.raw<{ done: number; total: number } | null>(null);
  toast = $state.raw<{ text: string; id: number; undo: boolean } | null>(null);
  /** 文件已经不在原处的歌，行里标出来 */
  gone = $state.raw(new Set<number>());
  covers = '';
  /** “正在播放”盖住了列表，列表里的小动画就不用画 */
  covered = false;
  /** “正在播放”正被往下拉，底下的曲库要露出来 */
  peek = $state(false);
  /** 桌面歌词开没开着 */
  strip = $state(false);
  /** 由主界面填上：去看某张专辑或某位艺人 */
  visit: (to: { album?: string; artist?: string; genre?: string; list?: number }) => void = () => {};
  /** 由主界面填上：打开歌曲信息、加到歌单这些小窗 */
  ask: (what: 'edit' | 'list' | 'tired', ids: number[]) => void = () => {};
  /** 用键盘或滚轮调音量时加一，让滑块亮一下数值 */
  nudge = $state(0);

  byId = $derived(new Map([...this.tracks, ...this.talks].map((t) => [t.id, t])));
  /** 正在放的那首歌；听电台时没有 */
  song = $derived(this.s.current === null ? undefined : this.byId.get(this.s.current));
  /** 正在放的东西。听电台时照着歌的样子拼一个，播放条和大图就都能用 */
  current = $derived(this.s.radio ? air(this.s.radio) : this.song);

  /** 正在放的东西用的快慢：听播客和听歌分开记 */
  speed = $derived(this.song?.talk ? this.prefs.talkSpeed : this.prefs.speed);

  #frames = new Set<(bands: number[], beat: number) => void>();
  #hold = 0;
  #beat = 0;
  #timer = 0;

  async start() {
    this.covers = (await invoke<string | null>('covers')) ?? '';
    await events<Core>((e) => this.#on(e));
    // 窗口自己关掉时会来说一声
    void listen<boolean>('strip', (e) => (this.strip = e.payload));
    send({ do: 'hello', zone: -new Date().getTimezoneOffset() });
    // 看不见就不推画面；看得见但在用别的程序，就降到每秒 8 格
    const watch = () => send({ do: 'watch', on: !document.hidden, front: document.hasFocus() });
    document.addEventListener('visibilitychange', watch);
    addEventListener('focus', watch);
    addEventListener('blur', watch);
  }

  #on(e: Core) {
    switch (e.kind) {
      case 'library':
        this.tracks = e.tracks.sort(byAlbum);
        break;
      case 'queue':
        this.queue = e.entries;
        break;
      case 'tracks': {
        if (!this.tracks.length) break;
        const fresh = new Map(e.tracks.map((t) => [t.id, t]));
        let moved = false;
        const next = this.tracks.map((t) => {
          const f = fresh.get(t.id);
          moved ||= !!f && (f.artist !== t.artist || f.album !== t.album || f.no !== t.no || f.title !== t.title);
          return f ?? t;
        });
        this.tracks = moved ? next.sort(byAlbum) : next;
        break;
      }
      case 'prefs':
        this.#prefs(e);
        break;
      case 'lists':
        this.lists = e.lists;
        break;
      case 'folders':
        this.folders = e.folders;
        break;
      case 'found':
        this.found = e;
        break;
      case 'similar':
        this.similar = e;
        break;
      case 'discover':
        this.discover = e;
        break;
      case 'lately':
        this.lately = e;
        break;
      case 'lyrics':
        // 晚到的别的歌的词（存完、找完时已经换了歌）不要盖掉眼前这首的
        if (e.id === this.s.current) this.lyrics = e;
        break;
      case 'stats':
        this.stats = e;
        break;
      case 'devices':
        this.devices = e.list;
        break;
      case 'detail':
        this.detail = e;
        break;
      case 'stations':
        this.stations = e.stations;
        break;
      case 'pods':
        this.shows = e.shows;
        this.kept = e.kept;
        this.talks = e.talks;
        this.getting = e.getting;
        if (this.pod && !e.shows.some((s) => s.id === this.pod)) this.pod = 0;
        break;
      case 'episodes':
        this.episodes = e;
        break;
      case 'getting':
        this.part = e;
        break;
      case 'podFound':
        this.podFound = e;
        this.busy = '';
        break;
      case 'ears':
        this.ears = e;
        break;
      case 'done':
        this.#done(e);
        break;
      case 'state':
        // 听电台时，队列里那首只是停着等，不算正在放
        this.s = e.radio ? { ...e, current: null } : e;
        this.pos = this.live = e.pos;
        this.sleepAt = e.sleep > 0 ? Date.now() + e.sleep * 1000 : 0;
        this.#hold = 0;
        this.loaded = true;
        break;
      case 'frame':
        // 所有会动的东西都跟着这一拍走，一拍只重绘一次
        this.#beat++;
        this.live = e.pos;
        // 进度条和小频谱踩同一拍；走不满一个像素、秒数也没变，就先不动它
        if (performance.now() > this.#hold && (this.#beat % 3 === 0 || !document.hasFocus())) {
          const px = (Math.abs(e.pos - this.pos) / (this.s.dur || 1)) * 800 * devicePixelRatio;
          if (px >= 1 || Math.floor(e.pos) !== Math.floor(this.pos)) this.pos = e.pos;
        }
        this.#frames.forEach((f) => f(e.bands, this.#beat));
        break;
      case 'scanning':
        this.scan = e;
        break;
      case 'scanned': {
        this.scan = null;
        const parts = [];
        if (e.added) parts.push(say('加入了 {0} 首', e.added));
        if (e.known) parts.push(say('{0} 首本来就在', e.known));
        if (e.bad) parts.push(say('{0} 个文件读不了', e.bad));
        this.say(parts.join(say('，')) || say('这里没有找到能播放的音乐'));
        break;
      }
      case 'looked':
        this.gone = new Set(e.gone);
        if (e.added) this.say(say('文件夹里多了 {0} 首歌，已经加进来了', e.added));
        else if (e.asked) this.say(say('文件夹里没有新歌'));
        break;
      case 'trouble':
        this.say(
          {
            missing: () => say('找不到《{0}》的文件，可能被移动或删除了', e.title),
            offline: () => say('连着几首都找不到文件，是不是移动硬盘没接上？'),
            unplayable: () => say('《{0}》放不了，文件可能损坏或有版权保护', e.title),
            noDevice: () => say('没有找到可用的声音输出设备'),
            unplugged: () => say('输出设备断开了，先帮你暂停'),
            cannotSave: () => say('曲库没能存到磁盘，请看看空间是否够用'),
          }[e.what](),
        );
    }
  }

  #done(e: { what: string; n: number; bad: number; name: string }) {
    const text: Record<string, () => string> = {
      listMade: () => say('新建了歌单“{0}”', e.name),
      listPut: () => (e.n ? say('有 {0} 首加进了“{1}”', e.n, e.name) : say('“{0}”里已经有了', e.name)),
      listRead: () => (e.bad ? say('读进了歌单“{0}”，共 {1} 首，还有 {2} 首没找到文件', e.name, e.n, e.bad) : say('读进了歌单“{0}”，共 {1} 首', e.name, e.n)),
      listEmpty: () => say('“{0}”里没有找到能播放的文件', e.name),
      listSaved: () => say('歌单存成了 {0}', e.name),
      listNotSaved: () => say('歌单没能存下来，换个位置试试'),
      tagged: () => (e.bad ? say('有 {0} 首没能写进文件：{1}', e.bad, e.name) : say('改好了 {0} 首', e.n)),
      tagParts: () => say('有 {0} 首是整轨里的一段，只改在陶音里，没写进文件', e.n),
      undone: () => say('已放回原处'),
      busy: () => say('正在读文件夹，读完再试一次'),
      reread: () => (e.n ? say('重读了标签，{0} 首有变化', e.n) : say('重读了标签，没有变化')),
      gotLyrics: () => say('找到歌词了'),
      noLyrics: () => say('网上没有找到这首的歌词'),
      gotCover: () => say('找到封面了'),
      noCover: () => say('网上没有找到这张封面'),
      converted: () => (e.bad ? say('转好了 {0} 首，有 {1} 首没转成', e.n, e.bad) : say('转好了 {0} 首', e.n)),
      badStation: () => say('这个地址不对，要用 http 或 https 开头'),
      radioOff: () => say('听电台要联网，先在设置里打开'),
      radioFailed: () => say('“{0}”连不上，可能是地址变了或者没网', e.name),
      radioUnplayable: () => say('“{0}”用的格式陶音放不了', e.name),
      radioLost: () => say('“{0}”断了，点播放再连一次', e.name),
      lost: () => say('曲库或歌单文件坏了，备份也读不了。坏的那份还留在数据文件夹里'),
      restored: () => say('曲库文件坏了，已用上次打开时的备份恢复'),
      podOff: () => say('播客要联网，先在设置里打开'),
      badPod: () => say('这个地址不对，要用 http 或 https 开头'),
      notPod: () => say('这个地址里没有找到播客'),
      podHad: () => say('已经订过“{0}”了', e.name),
      podAdded: () => (e.n > 1 ? say('订好了 {0} 个播客', e.n) + (e.bad ? say('，') + say('有 {0} 个没读到', e.bad) : '') : say('订好了“{0}”', e.name)),
      podLooked: () => (e.n ? say('有 {0} 集新的', e.n) : say('没有新的一集')) + (e.bad ? say('，') + say('有 {0} 个没读到', e.bad) : ''),
      podsEmpty: () => say('这个文件里没有找到订阅'),
      podsSaved: () => say('订阅列表存成了 {0}', e.name),
      podFailed: () => say('“{0}”没下载完，再点一次会接着下', e.name),
      podNoRoom: () => say('“{0}”存不下来，看看空间够不够', e.name),
      podUnplayable: () => say('“{0}”用的格式陶音放不了', e.name),
      cameBack: () => (e.n > 1 ? say('《{0}》和另外 {1} 首回来了', e.name, e.n - 1) : say('《{0}》回来了，再听听看', e.name)),
      netFailed: () => say('连不上网，稍后再试'),
    };
    this.busy = '';
    // 新订的那个，订好就翻开它
    if (e.what === 'podHad' || (e.what === 'podAdded' && e.n === 1)) this.openPod(e.bad);
    this.say(text[e.what]?.() ?? '');
  }

  /** 正在上网找什么，按钮上转圈用 */
  busy = $state('');

  #prefs(p: Prefs) {
    const was = this.prefs;
    this.prefs = p;
    if (p.language !== was.language || this.#first) {
      speech.set(p.language);
      void invoke('speak', { words: table(OUTSIDE) });
      this.tracks = [...this.tracks].sort(byAlbum);
    }
    if (p.global !== was.global) void invoke('global', { on: p.global });
    if (p.zoom !== was.zoom) void invoke('zoom', { to: p.zoom });
    document.documentElement.dataset.accent = p.accent;
    this.#first = false;
  }
  #first = true;

  /** 改几项设置。界面先变，核心随后跟上 */
  set(change: Partial<Prefs>) {
    this.prefs = { ...this.prefs, ...change, language: this.prefs.language, global: this.prefs.global, zoom: this.prefs.zoom };
    send({ do: 'set', prefs: change });
  }

  /** 翻开一个节目，0 是回到全部 */
  openPod(id: number) {
    this.pod = id;
    if (this.episodes?.show !== id) this.episodes = null;
    send({ do: 'podOpen', id });
  }

  /** 猜你想听再算一次：歌收起来了、收听记录清空了 */
  guessAgain() {
    if (this.discover) send({ do: 'discover', turn: this.discover.turn });
  }

  setSpeed(v: number) {
    this.set(this.song?.talk ? { talkSpeed: v } : { speed: v });
  }

  say(text: string, undo = false) {
    clearTimeout(this.#timer);
    this.toast = { text, id: Math.random(), undo };
    this.#timer = window.setTimeout(() => (this.toast = null), undo ? 7000 : 4200);
  }

  /** 撤销刚才的移出或清空。提示不见了也管用，没有可撤销的就什么也不发生 */
  undo() {
    send({ do: 'undo' });
  }

  /** 频谱帧直接交给画布和文字频谱，不经过组件更新。 */
  onFrame(f: (bands: number[], beat: number) => void) {
    this.#frames.add(f);
    return () => void this.#frames.delete(f);
  }

  /** 切歌。队列到头了就只给个手感，不发命令。 */
  step(dir: 1 | -1) {
    if (this.s.radio) {
      if (this.stations.length < 2) nudge(dir > 0 ? 'next' : 'previous', dir);
      else send({ do: dir > 0 ? 'next' : 'previous' });
      return this.stations.length > 1;
    }
    const s = this.s;
    // 开了“放完接着放”，到头了核心会接上新的
    const more = this.prefs.autoplay && !this.song?.talk;
    const end = s.repeat === 'off' && (dir > 0 ? s.index + 1 >= this.queue.length && !more : s.index === 0 && this.pos <= 3);
    if (end) nudge(dir > 0 ? 'next' : 'previous', dir);
    if (!end || dir < 0) send({ do: dir > 0 ? 'next' : 'previous' });
    return !end;
  }

  /** 喜欢，或不再喜欢 */
  love(t = this.song) {
    if (t && !t.talk) send({ do: 'love', id: t.id });
  }

  volumeBy(by: number) {
    this.nudge++;
    send({ do: 'volume', to: Math.min(1, Math.max(0, this.s.volume + by)) });
  }

  seek(to: number) {
    this.pos = to;
    // 命令生效前的一两帧还是旧位置，先不理会，免得滑块往回跳
    this.#hold = performance.now() + 400;
    send({ do: 'seek', to });
  }

  play(list: Track[], start = 0) {
    send({ do: 'play', ids: list.map((t) => t.id), start });
  }

  art(cover: string, small: boolean) {
    return convertFileSrc(`${this.covers}${cover}${small ? '-s' : ''}.jpg`);
  }
}

export const player = new Player();

export function clock(secs: number) {
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600);
  const mm = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, '0');
  return h ? `${h}:${String(mm).padStart(2, '0')}:${ss}` : `${mm}:${ss}`;
}

export function span(secs: number) {
  if (secs > 0 && secs < 60) return say('{0} 秒', Math.max(1, Math.round(secs)));
  const m = Math.round(secs / 60);
  return m >= 60 ? say('{0} 小时 {1} 分', Math.floor(m / 60), m % 60) : say('{0} 分钟', m);
}

/** 推荐的理由写成一句话 */
export function reason(w: Why): string {
  switch (w.why) {
    case 'like':
      return say('像你常听的《{0}》', player.byId.get(w.id)?.title ?? '');
    case 'tempo':
      return say('节奏一样，每分钟 {0} 拍', w.bpm);
    case 'artist':
      return say('你常听{0}', w.name);
    case 'genre':
      return say('都是{0}', w.name);
    case 'era':
      return say('都是 {0} 年代的', w.year);
    case 'forgot':
      return say('以前常听，{0} 天没放了', w.days);
    case 'hour':
      return say((['你常在半夜听这类', '你常在上午听这类', '你常在下午听这类', '你常在晚上听这类'] as const)[w.part]);
    default:
      return say(({ same: '同一位艺人', timbre: '音色很像', mood: '气氛接近', key: '调性相同', together: '你常把它们连着听', loved: '你喜欢的歌', unheard: '还没听过' } as const)[w.why]);
  }
}

export function hash(text: string) {
  let h = 2166136261;
  for (const c of text) h = Math.imul(h ^ c.codePointAt(0)!, 16777619);
  return h >>> 0;
}

const calm = matchMedia('(prefers-reduced-motion: reduce)');
/** 现在收着，不推荐也不随机到 */
export const away = (x: Track) => x.snooze !== 0 && (x.snooze < 0 || x.snooze * 1000 > Date.now());

/** 系统里开了“减弱动态效果”：会动的都停住 */
export const still = () => calm.matches;

const BARS = '▁▂▃▄▅▆▇█';
/** 正在放的那一行，封面上跳四格小频谱 */
export const pulse = (el: HTMLElement) =>
  player.onFrame((b, beat) => {
    if (beat % 6 || player.covered) return; // 一秒 4 格，硬切；再快就要多费不少处理器
    if (still()) return void (el.textContent !== '▃▆▅▃' && (el.textContent = '▃▆▅▃')); // 停着不动，但还看得出是这一首
    el.textContent = [2, 9, 15, 23].map((i) => BARS[Math.round((Math.max(b[i], b[i + 1]) / 255) * 7)]).join('');
  });
