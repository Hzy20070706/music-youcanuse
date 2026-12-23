//! 文字上的事：繁简互转、拼音、搜索和联想。

use crate::library::Track;
use pinyin::{ToPinyin, ToPinyinMulti};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

/// 繁简对照来自 OpenCC：第一行繁到简，第二行简到繁，第三行是要按词转的
const TABLE: &str = include_str!("hanzi.txt");

struct Hanzi {
    simple: HashMap<char, char>,
    full: HashMap<char, char>,
    words: HashMap<[char; 2], [char; 2]>,
}

fn hanzi() -> &'static Hanzi {
    static H: OnceLock<Hanzi> = OnceLock::new();
    H.get_or_init(|| {
        let mut lines = TABLE.lines();
        let mut pairs = || {
            let c: Vec<char> = lines.next().unwrap_or("").chars().collect();
            c.chunks_exact(2).map(|p| (p[0], p[1])).collect::<HashMap<_, _>>()
        };
        let (simple, full) = (pairs(), pairs());
        let words = lines
            .next()
            .unwrap_or("")
            .split(' ')
            .filter_map(|w| <[char; 4]>::try_from(w.chars().collect::<Vec<_>>()).ok())
            .map(|[a, b, c, d]| ([a, b], [c, d]))
            .collect();
        Hanzi { simple, full, words }
    })
}

pub fn to_simple(s: &str) -> String {
    let h = hanzi();
    s.chars().map(|c| *h.simple.get(&c).unwrap_or(&c)).collect()
}

pub fn to_full(s: &str) -> String {
    let h = hanzi();
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        if let Some(w) = c.get(i + 1).and_then(|&b| h.words.get(&[c[i], b])) {
            out.extend(w);
            i += 2;
        } else {
            out.push(*h.full.get(&c[i]).unwrap_or(&c[i]));
            i += 1;
        }
    }
    out
}

/// 比较用的写法：小写、半角、简体，标点当空格。
pub fn plain(s: &str) -> String {
    let h = hanzi();
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let c = match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            _ => c,
        };
        let c = *h.simple.get(&c).unwrap_or(&c);
        // Mac 的文件名把 é 拆成 e 加一个记号，が 拆成 か 加两点，这里合回去
        if matches!(c, '\'' | '’' | '\u{300}'..='\u{36f}') {
            continue;
        }
        if let ('\u{3099}' | '\u{309a}', Some(last)) = (c, out.chars().last()) {
            out.pop();
            out.push(char::from_u32(last as u32 + c as u32 - 0x3098).unwrap_or(last));
            continue;
        }
        // 片假名当平假名，两种写法都能搜到
        let c = if ('ァ'..='ヶ').contains(&c) { char::from_u32(c as u32 - 0x60).unwrap_or(c) } else { c };
        if let Some(two) = [('ß', "ss"), ('æ', "ae"), ('Æ', "ae"), ('œ', "oe"), ('Œ', "oe")].iter().find(|x| x.0 == c) {
            out.push_str(two.1);
            continue;
        }
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase().map(fold));
        } else if !out.ends_with(' ') && !out.is_empty() {
            out.push(' ');
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// 去掉常见西文的音标：é 当 e
fn fold(c: char) -> char {
    match c {
        'à'..='å' | 'ā' => 'a',
        'è'..='ë' | 'ē' => 'e',
        'ì'..='ï' => 'i',
        'ò'..='ö' | 'ō' | 'ø' => 'o',
        'ù'..='ü' | 'ū' => 'u',
        'ç' | 'ć' | 'č' => 'c',
        'ñ' | 'ń' | 'ň' => 'n',
        'ý' | 'ÿ' => 'y',
        'š' | 'ś' | 'ş' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ł' => 'l',
        'ğ' => 'g',
        'ı' => 'i',
        'đ' | 'ð' => 'd',
        'ą' | 'ă' => 'a',
        'ę' | 'ě' => 'e',
        'ő' => 'o',
        'ű' | 'ů' => 'u',
        _ => c,
    }
}

/// 一段可以搜的文字：比较用的写法，和每个字的拼音。
#[derive(Default)]
struct Field {
    plain: String,
    /// 一个汉字一节，连着的字母数字一节。多音字几种读法用斜线隔开。全是字母的不用存
    sound: Vec<String>,
    /// 带点的缩写连起来的样子：S.H.E 是 she，R.E.M. 是 rem
    short: String,
}

impl Field {
    fn new(s: &str) -> Field {
        let plain = plain(s);
        let mut sound: Vec<String> = Vec::new();
        if !plain.is_ascii() {
            let mut open = false;
            // 小っ 让后面的音多一个字母
            let mut twice = false;
            for c in plain.chars() {
                if let Some(p) = c.to_pinyin() {
                    let mut all = p.plain().replace('ü', "v");
                    for other in c.to_pinyin_multi().into_iter().flatten().map(|p| p.plain().replace('ü', "v")) {
                        if !all.split('/').any(|x| x == other) {
                            all.push('/');
                            all.push_str(&other);
                        }
                    }
                    sound.push(all);
                    open = false;
                } else if ('ぁ'..='ゖ').contains(&c) || c == 'ー' {
                    open = false;
                    match c {
                        'ー' => {}
                        'っ' => twice = true,
                        'ゃ' | 'ゅ' | 'ょ' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' if sound.last().is_some_and(|l| l.len() > 1) => {
                            let last = sound.pop().unwrap_or_default();
                            sound.push(squeeze(&last, c));
                        }
                        _ => {
                            let one = romaji(c);
                            let twin = |s: &str| format!("{}{s}/{s}", &s[..1]);
                            sound.push(if std::mem::take(&mut twice) && !one.is_empty() { one.split('/').map(twin).collect::<Vec<_>>().join("/") } else { one.to_string() });
                        }
                    }
                } else if c == ' ' {
                    open = false;
                } else if open {
                    sound.last_mut().unwrap().push(c);
                } else {
                    sound.push(c.to_string());
                    open = true;
                }
            }
        }
        let mut short = String::new();
        if plain.contains(' ') {
            let letters: Vec<&str> = plain.split(' ').take_while(|w| w.len() == 1).collect();
            if letters.len() > 1 {
                short = letters.concat();
            }
        }
        Field { plain, sound, short }
    }

    /// 有多像：0 是不像。
    fn hit(&self, q: &str) -> f32 {
        if self.plain.is_empty() {
            return 0.0;
        }
        if let Some(i) = self.plain.find(q) {
            let whole = self.plain.len() == q.len();
            let word = i == 0 || self.plain.as_bytes()[i - 1] == b' ';
            return if whole { 1.2 } else if i == 0 { 1.0 } else if word { 0.85 } else { 0.7 };
        }
        if q.len() > 1 && self.short.starts_with(q) {
            return if self.short.len() == q.len() { 1.1 } else { 0.8 };
        }
        // 去掉空格再比一次：搜 abroad way 也能找到 Abroadway
        if q.contains(' ') || self.plain.contains(' ') && q.len() > 3 {
            let tight = self.plain.replace(' ', "");
            if tight.contains(&q.replace(' ', "")) {
                return 0.65;
            }
        }
        if self.sound.is_empty() || !q.is_ascii() {
            return 0.0;
        }
        let q = q.replace(' ', "");
        (0..self.sound.len())
            .find(|&i| spells(&self.sound[i..], &q))
            .map_or(0.0, |i| if i == 0 { 0.8 } else if q.len() > 1 { 0.6 } else { 0.0 })
    }
}

/// `q` 能不能从头拼出这几个字：每个字可以写全拼、前几个字母或首字母。zjl、zhoujl 都是周杰伦。
fn spells(sound: &[String], q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let Some((first, rest)) = sound.split_first() else { return false };
    first.split('/').any(|one| {
        let same = one.bytes().zip(q.bytes()).take_while(|(a, b)| a == b).count();
        (1..=same).rev().any(|n| spells(rest, &q[n..]))
    })
}

/// 一个假名用罗马字怎么写，有两种写法的都给。
fn romaji(c: char) -> &'static str {
    const KANA: &str = "あa いi うu えe おo かka きki くku けke こko がga ぎgi ぐgu げge ごgo さsa しshi/si すsu せse そso ざza じji/zi ずzu ぜze ぞzo たta ちchi/ti つtsu/tu てte とto だda ぢji/di づzu/du でde どdo なna にni ぬnu ねne のno はha ひhi ふfu/hu へhe ほho ばba びbi ぶbu べbe ぼbo ぱpa ぴpi ぷpu ぺpe ぽpo まma みmi むmu めme もmo やya ゆyu よyo らra りri るru れre ろro わwa をo/wo んn/nn/m ゔvu ぁa ぃi ぅu ぇe ぉo ゃya ゅyu ょyo";
    static MAP: OnceLock<HashMap<char, &str>> = OnceLock::new();
    let map = MAP.get_or_init(|| KANA.split(' ').filter_map(|x| x.chars().next().map(|c| (c, &x[c.len_utf8()..]))).collect());
    map.get(&c).copied().unwrap_or("")
}

/// 后面跟着小字的合成一个音：き 加 ゃ 是 kya，し 加 ゃ 是 sha，て 加 ぃ 是 ti。
fn squeeze(last: &str, small: char) -> String {
    let end = romaji(small);
    let all = last.split('/').flat_map(|s| {
        // 前面不是假名、拼音（没有读音的字、别国字母），没法合，照样接在后面
        if s.len() < 2 || !s.is_ascii() {
            return vec![format!("{s}{end}")];
        }
        let head = &s[..s.len() - 1];
        let short = end.trim_start_matches('y');
        if matches!(head, "sh" | "ch" | "j") || !end.starts_with('y') { vec![format!("{head}{short}")] } else { vec![format!("{head}{end}")] }
    });
    all.collect::<Vec<_>>().join("/")
}

struct Line {
    id: u32,
    name: String,
    title: Field,
    artist: Field,
    album: Field,
    genre: String,
    /// 听得多的、喜欢的往前排一点
    warm: f32,
}

#[derive(Default)]
pub struct Index {
    lines: Vec<Line>,
    names: Vec<(String, Field, usize, f32)>,
    records: Vec<(String, String, u32, Field, f32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Found {
    pub q: String,
    /// 全部有关的歌，最像的在前
    pub ids: Vec<u32>,
    pub artists: Vec<ArtistHit>,
    pub albums: Vec<AlbumHit>,
    /// 歌词里有这句
    pub words: Vec<WordHit>,
    /// 一首都没有时：是不是想找这个
    pub close: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ArtistHit {
    pub name: String,
    pub n: usize,
    pub id: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlbumHit {
    pub name: String,
    pub artist: String,
    pub id: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WordHit {
    pub id: u32,
    pub line: String,
}

impl Index {
    pub fn new(tracks: &[Track]) -> Index {
        let mut names: HashMap<&str, (usize, f32, u32)> = HashMap::new();
        let mut records: HashMap<&str, (&Track, f32)> = HashMap::new();
        let lines = tracks
            .iter()
            .map(|t| {
                let warm = (t.plays as f32).ln_1p() * 0.03 + if t.loved { 0.05 } else { 0.0 };
                if !t.artist.is_empty() {
                    let n = names.entry(&t.artist).or_insert((0, 0.0, t.id));
                    (n.0, n.1) = (n.0 + 1, n.1.max(warm));
                }
                if !t.album.is_empty() {
                    let r = records.entry(&t.album).or_insert((t, 0.0));
                    r.1 = r.1.max(warm);
                }
                Line { id: t.id, name: t.title.clone(), title: Field::new(&t.title), artist: Field::new(&t.artist), album: Field::new(&t.album), genre: plain(&t.genre), warm }
            })
            .collect();
        Index {
            lines,
            names: names.into_iter().map(|(s, (n, w, _))| (s.to_string(), Field::new(s), n, w)).collect(),
            records: records.into_iter().map(|(s, (t, w))| (s.to_string(), t.artist.clone(), t.id, Field::new(s), w)).collect(),
        }
    }

    pub fn find(&self, raw: &str, words: &HashMap<u32, String>) -> Found {
        let q = plain(raw);
        let mut out = Found { q: raw.to_string(), ..Found::default() };
        if q.is_empty() {
            return out;
        }
        let parts: Vec<&str> = q.split(' ').collect();
        let score = |l: &Line| {
            let one = |q: &str| {
                (l.title.hit(q) * 1.1)
                    .max(l.artist.hit(q))
                    .max(l.album.hit(q) * 0.85)
                    .max(if !l.genre.is_empty() && l.genre.starts_with(q) { 0.5 } else { 0.0 })
            };
            let whole = one(&q);
            if parts.len() == 1 || whole > 0.0 {
                return whole;
            }
            // 几个词各在各处也行：周杰伦 晴天
            let each: Vec<f32> = parts.iter().map(|p| one(p)).collect();
            if each.contains(&0.0) { 0.0 } else { each.iter().sum::<f32>() / each.len() as f32 }
        };
        let mut hits: Vec<(f32, u32)> = self.lines.iter().filter_map(|l| { let s = score(l); (s > 0.0).then_some((s + l.warm, l.id)) }).collect();
        if hits.is_empty() {
            hits = self.joined(&q);
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        out.ids = hits.iter().map(|h| h.1).collect();

        let mut names: Vec<_> = self.names.iter().map(|n| (n.1.hit(&q) + n.3, n)).filter(|(s, n)| *s > n.3).collect();
        names.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1 .0.cmp(&b.1 .0)));
        out.artists = names.iter().take(3).map(|(_, n)| ArtistHit { name: n.0.clone(), n: n.2, id: 0 }).collect();
        let mut records: Vec<_> = self.records.iter().map(|r| (r.3.hit(&q) + r.4, r)).filter(|(s, r)| *s > r.4).collect();
        records.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1 .0.cmp(&b.1 .0)));
        out.albums = records.iter().take(3).map(|(_, r)| AlbumHit { name: r.0.clone(), artist: r.1.clone(), id: r.2 }).collect();

        // 一个字母、一个字就去翻歌词没有意义
        if q.chars().count() > 1 {
            let known: HashSet<u32> = out.ids.iter().take(6).copied().collect();
            let look = |part: &[Line]| -> Vec<WordHit> {
                part.iter()
                    .filter(|l| !known.contains(&l.id))
                    .filter_map(|l| {
                        let text = words.get(&l.id)?;
                        let line = text.lines().find(|s| plain(s).contains(&q))?;
                        Some(WordHit { id: l.id, line: line.trim().chars().take(60).collect() })
                    })
                    .take(4)
                    .collect()
            };
            // 几千首歌的歌词分给几条线程一起翻
            out.words = crate::spread(&self.lines, 500, look).into_iter().flatten().take(4).collect();
        }
        if out.ids.is_empty() && out.words.is_empty() {
            out.close = self.close(&q);
        }
        out
    }

    /// 艺人和歌名连着写、中间没空格：周杰伦晴天、zjlqt。试着从每个地方断开。
    fn joined(&self, q: &str) -> Vec<(f32, u32)> {
        let n = q.chars().count();
        if n < if q.is_ascii() { 4 } else { 3 } || n > 40 {
            return Vec::new();
        }
        let cuts: Vec<(&str, &str)> = q.char_indices().skip(1).map(|(i, _)| (q[..i].trim_end(), q[i..].trim_start())).collect();
        // 先看哪些艺人对得上，再看他们的歌，两万首也只要几毫秒
        let mut out: HashMap<u32, f32> = HashMap::new();
        for (name, field, ..) in &self.names {
            let fits: Vec<(f32, &str)> = cuts
                .iter()
                .flat_map(|(a, b)| [(a, b), (b, a)])
                .filter_map(|(who, what)| Some((field.hit(who), *what)).filter(|(s, _)| *s >= 0.8))
                .collect();
            if fits.is_empty() {
                continue;
            }
            for l in self.lines.iter().filter(|l| l.artist.plain == field.plain) {
                for (s, what) in &fits {
                    let t = l.title.hit(what).max(l.album.hit(what) * 0.85);
                    if t >= 0.65 {
                        let best = out.entry(l.id).or_insert(0.0);
                        *best = best.max((s + t) / 2.0 + l.warm);
                    }
                }
            }
            let _ = name;
        }
        out.into_iter().map(|(id, s)| (s, id)).collect()
    }

    /// 打错一两个字母时，猜最接近的歌名、艺人或专辑。
    fn close(&self, q: &str) -> Option<String> {
        let n = q.chars().count();
        if n < 3 {
            return None;
        }
        let allow = if n < 5 { 1 } else { 2 };
        let all = self.names.iter().map(|x| (&x.1, &x.0)).chain(self.lines.iter().map(|l| (&l.title, &l.name))).chain(self.records.iter().map(|r| (&r.3, &r.0)));
        let q: Vec<char> = q.chars().collect();
        all.filter_map(|(f, name)| {
            let whole: Vec<char> = f.plain.chars().collect();
            let spelled: Vec<char> = f.sound.iter().flat_map(|s| s.split('/').next().unwrap_or("").chars()).collect();
            let mut d = [&whole, &spelled].iter().filter(|w| !w.is_empty()).map(|w| apart(&q, w)).min()?;
            // 只打了开头几个字，里面错了一个
            if n > 4 {
                let start = [&whole, &spelled].iter().flat_map(|w| (n - 1..=n + 1).filter_map(|k| w.get(..k))).map(|w| apart(&q, w)).min();
                d = d.min(start.map_or(9, |s| if s <= 1 { 2 } else { 9 }));
            }
            (d <= allow).then_some((d, name))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)))
        .map(|(_, s)| s.clone())
    }
}

/// 两段文字差几处改动。
fn apart(a: &[char], b: &[char]) -> usize {
    if a.len().abs_diff(b.len()) > 2 {
        return 9;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut diag = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let up = row[j];
            row[j] = (diag + (a[i - 1] != b[j - 1]) as usize).min(up + 1).min(row[j - 1] + 1);
            diag = up;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> Vec<Track> {
        [("晴天", "周杰伦", "叶惠美"), ("七里香", "周杰伦", "七里香"), ("後來", "劉若英", "我等你"), ("Halo", "Beyoncé", "I Am"), ("平凡之路", "朴树", "猎户星座"), ("Don't Stop Me Now", "Queen", "Jazz")]
            .iter()
            .enumerate()
            .map(|(i, (t, a, b))| Track { id: i as u32 + 1, title: (*t).into(), artist: (*a).into(), album: (*b).into(), ..Default::default() })
            .collect()
    }

    #[test]
    fn finds_by_pinyin_script_and_parts() {
        let ix = Index::new(&lib());
        let mut words = HashMap::new();
        words.insert(5, "我曾经跨过山和大海\n也穿过人山人海".to_string());
        let ids = |q: &str| ix.find(q, &words).ids;
        assert_eq!(ids("晴天"), [1]);
        assert_eq!(ids("qt"), [1]);
        assert_eq!(ids("qingt"), [1]);
        assert_eq!(ids("zjl"), [1, 2]);
        assert_eq!(ids("zhoujielun"), [1, 2]);
        assert_eq!(ids("后来"), [3]);
        assert_eq!(ids("劉若英"), [3]);
        assert_eq!(ids("beyonce"), [4]);
        assert_eq!(ids("周杰伦 七里"), [2]);
        assert_eq!(ids("dont stop"), [6]);
        assert_eq!(ids("没有这个"), [] as [u32; 0]);
        let f = ix.find("人山人海", &words);
        assert_eq!((f.words[0].id, f.words[0].line.as_str()), (5, "也穿过人山人海"));
        assert_eq!(ix.find("zjl", &words).artists[0].name, "周杰伦");
        assert_eq!(ix.find("qwean", &words).close.as_deref(), Some("Queen"));
        assert_eq!(ix.find("zhoujeilun", &words).close.as_deref(), Some("周杰伦"));
        assert_eq!(ix.find("dont stip me", &words).close.as_deref(), Some("Don't Stop Me Now"));
        for q in ["周杰伦晴天", "晴天周杰伦", "zhoujielunqingtian", "zjlqt"] {
            assert_eq!(ids(q), [1], "{q}");
        }
    }

    #[test]
    fn sounds_with_two_readings_and_kana() {
        let hit = |name: &str, q: &str| Field::new(name).hit(&plain(q)) > 0.0;
        for (name, q) in [("重庆", "chongqing"), ("重庆", "cq"), ("重要", "zhongyao"), ("长大", "zhangda"), ("乐队", "yuedui"), ("さくら", "sakura"), ("アイドル", "あいどる"), ("アイドル", "aidoru")] {
            assert!(hit(name, q), "{name} {q}");
        }
        for (name, q) in [("きゃりー", "kyari"), ("ずっと", "zutto"), ("しゃぼん", "shabon"), ("ジャズ", "jazu"), ("か\u{3099}らす", "ガラス"), ("e\u{301}te\u{301}", "ete"), ("Straße", "strasse"), ("はっぴー", "happi")] {
            assert!(hit(name, q), "{name} {q}");
        }
        assert!(!hit("さくら", "sakuro") && !hit("重庆", "zq2"));
    }

    #[test]
    fn converts_script_both_ways() {
        assert_eq!(to_simple("愛過的人說後來"), "爱过的人说后来");
        assert_eq!(to_full("后来我们说爱"), "後來我們說愛");
        assert_eq!(to_full("头发 出发 皇后"), "頭髮 出發 皇后");
    }
}
