//! 歌词：读同名的 .lrc，或者音乐文件里带的。认时间、翻译和逐字标记。

use encoding_rs::GBK;
use lofty::{file::TaggedFileExt, prelude::ItemKey};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Line {
    /// 第几秒开始唱；没有时间的歌词是 -1
    pub t: f64,
    pub text: String,
    /// 翻译，没有就是空的
    pub also: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub timed: bool,
}

/// 按顺序找：自己改过或从网上取回的、同名文件、标签里的。
pub fn raw(own: &Path, song: &Path, whole_file: bool) -> Option<String> {
    let read = |p: &Path| fs::read(p).ok().map(|b| decode(&b)).filter(|s| !s.trim().is_empty());
    if let Some(s) = read(own) {
        return Some(s);
    }
    if !whole_file {
        return None; // CUE 分轨共用一个文件，旁边的歌词对不上
    }
    if let Some(s) = ["lrc", "LRC", "txt"].iter().find_map(|e| read(&song.with_extension(e))) {
        return Some(s);
    }
    let file = std::panic::catch_unwind(|| crate::library::open_tags(song)).ok()??;
    file.tags()
        .iter()
        .flat_map(|t| [ItemKey::Lyrics, ItemKey::UnsyncLyrics].map(|k| t.get_string(k).map(str::to_string)))
        .flatten()
        .find(|s| !s.trim().is_empty())
}

/// 要读哪首的歌词
pub struct Ask {
    pub id: u32,
    pub own: PathBuf,
    pub song: PathBuf,
    /// 旁边没有歌词文件的，要不要去翻音乐文件
    pub all: bool,
}

/// 一批歌的歌词里的字。
pub fn gather(songs: &[Ask]) -> Vec<(u32, String)> {
    let mut dirs: HashMap<&Path, HashSet<PathBuf>> = HashMap::new();
    let mut out = Vec::new();
    for Ask { id, own, song, all } in songs {
        let dir = song.parent().unwrap_or(Path::new(""));
        let beside = dirs.entry(dir).or_insert_with(|| {
            let files = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
            files.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lrc") || e.eq_ignore_ascii_case("txt"))).map(|p| p.with_extension("")).collect()
        });
        if !*all && !beside.contains(&song.with_extension("")) && !own.exists() {
            continue;
        }
        let got = std::panic::catch_unwind(|| raw(own, song, true)).ok().flatten().map(|r| words(&parse(&r))).unwrap_or_default();
        if !got.is_empty() {
            out.push((*id, got));
        }
    }
    out
}

fn decode(b: &[u8]) -> String {
    if let Some((enc, _)) = encoding_rs::Encoding::for_bom(b) {
        return enc.decode(b).0.into_owned();
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => japanese(b).or_else(|| taiwanese(b)).unwrap_or_else(|| GBK.decode(b).0.into_owned()),
    }
}

/// Shift-JIS：解得开，而且假名够多。中文按它解，会冒出一堆半角片假名。
fn japanese(b: &[u8]) -> Option<String> {
    let (s, _, bad) = encoding_rs::SHIFT_JIS.decode(b);
    let count = |r: std::ops::RangeInclusive<char>| s.chars().filter(|c| r.contains(c)).count();
    let (kana, half, all) = (count('ぁ'..='ヶ'), count('｡'..='ﾟ'), s.chars().filter(|c| !c.is_ascii()).count());
    (!bad && kana * 5 >= all && half * 10 <= all).then(|| s.into_owned())
}

/// Big5：常用字的第一个字节都在 A4–C6，后一个字节有四成落在字母那一段；GBK 的繁体字不会两样都占。
fn taiwanese(b: &[u8]) -> Option<String> {
    let (mut all, mut low, mut usual) = (0, 0, 0);
    let mut i = 0;
    while i < b.len() {
        if b[i] >= 0x80 {
            all += 1;
            low += b.get(i + 1).is_some_and(|c| (0x40..=0x7e).contains(c)) as usize;
            usual += (0xa1..=0xc6).contains(&b[i]) as usize;
            i += 1;
        }
        i += 1;
    }
    let (s, _, bad) = encoding_rs::BIG5.decode(b);
    (!bad && low * 100 >= all * 15 && usual * 100 >= all * 85).then(|| s.into_owned())
}

pub fn parse(raw: &str) -> Lyrics {
    let mut offset = 0.0;
    let mut lines: Vec<Line> = Vec::new();
    let mut loose: Vec<Line> = Vec::new();
    for row in raw.lines() {
        let mut rest = row.trim();
        let mut times = Vec::new();
        while let Some(body) = rest.strip_prefix('[') {
            let Some(end) = body.find(']') else { break };
            let tag = &body[..end];
            if let Some(t) = time(tag) {
                times.push(t);
            } else if let Some(ms) = tag.to_ascii_lowercase().strip_prefix("offset:") {
                offset = ms.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
            } else if !tag.contains(':') {
                break; // [副歌] 这种是歌词自己的内容
            }
            rest = body[end + 1..].trim_start();
        }
        let text = without_marks(rest);
        if times.is_empty() {
            if !rest.is_empty() || !row.trim().starts_with('[') {
                loose.push(Line { t: -1.0, text, also: String::new() });
            }
            continue;
        }
        for t in times {
            lines.push(Line { t, text: text.clone(), also: String::new() });
        }
    }
    if lines.is_empty() {
        while loose.last().is_some_and(|l| l.text.is_empty()) {
            loose.pop();
        }
        return Lyrics { lines: loose, timed: false };
    }
    // offset 为正表示歌词要早一点出来
    lines.iter_mut().for_each(|l| l.t = (l.t - offset).max(0.0));
    lines.sort_by(|a, b| a.t.total_cmp(&b.t));
    // 同一时间的第二行是翻译
    let mut out: Vec<Line> = Vec::with_capacity(lines.len());
    for l in lines {
        match out.last_mut() {
            Some(last) if (last.t - l.t).abs() < 0.02 && !last.text.is_empty() => {
                // 日文歌常有三行：原文、罗马字、中文
                if !l.text.is_empty() && l.text != last.text {
                    last.also = if last.also.is_empty() { l.text } else { format!("{} / {}", last.also, l.text) };
                }
            }
            _ => out.push(l),
        }
    }
    Lyrics { lines: out, timed: true }
}

/// "01:23.45" → 83.45
fn time(s: &str) -> Option<f64> {
    let (m, s) = s.split_once(':')?;
    let s = s.replacen(':', ".", 1);
    let t = m.trim().parse::<u32>().ok()? as f64 * 60.0 + s.trim().parse::<f64>().ok()?;
    t.is_finite().then_some(t)
}

/// 去掉逐字歌词里的 <00:12.34> 和 [00:12.34]。
fn without_marks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(['<', '[']) {
        out.push_str(&rest[..i]);
        let (open, close) = if rest[i..].starts_with('<') { ('<', '>') } else { ('[', ']') };
        match rest[i + 1..].find(close) {
            Some(end) if time(&rest[i + 1..i + 1 + end]).is_some() => rest = &rest[i + end + 2..],
            _ => {
                out.push(open);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// 只要字，搜索用。
pub fn words(l: &Lyrics) -> String {
    let mut out = String::new();
    for x in l.lines.iter().filter(|x| !x.text.is_empty()) {
        out.push_str(&x.text);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lrc() {
        let l = parse("[ti:测试]\n[offset:500]\n[00:01.50][00:10.50]副歌\n[00:05.00]<00:05.00>你<00:05.40>好\n[00:05.00]hello\n[00:08]\n");
        assert!(l.timed);
        let got: Vec<_> = l.lines.iter().map(|x| (x.t, x.text.as_str(), x.also.as_str())).collect();
        assert_eq!(got, [(1.0, "副歌", ""), (4.5, "你好", "hello"), (7.5, "", ""), (10.0, "副歌", "")]);
        let p = parse("第一行\n[副歌]\n a < b\n\n");
        assert!(!p.timed);
        assert_eq!(p.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["第一行", "[副歌]", "a < b"]);
        let (gbk, _, _) = GBK.encode("[00:01.00]晴天");
        assert_eq!(parse(&decode(&gbk)).lines[0].text, "晴天");
    }
}
