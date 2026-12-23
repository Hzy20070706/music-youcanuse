//! 播客：订阅源怎么读、订了哪些、下载到哪。联网的部分在 net.rs，这里只认内容。

use quick_xml::{escape::resolve_predefined_entity, events::Event as Xml, Reader};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 一个节目最多留这么多集，新的在前
const MOST: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Episode {
    pub id: u32,
    pub guid: String,
    pub title: String,
    /// 哪天出的，1970 年以来的秒数；0 是没说
    pub date: u64,
    pub secs: f64,
    pub url: String,
    pub about: String,
    pub done: bool,
    /// 上次听到第几秒
    pub at: f64,
    /// 更新时才出现、还没看过一眼的
    pub fresh: bool,
    /// 下载好之后在曲库里的编号，0 是没下载
    pub track: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Show {
    pub id: u32,
    pub url: String,
    pub title: String,
    pub author: String,
    pub about: String,
    pub cover: Option<String>,
    /// 节目封面在网上的地址，换了才重新取
    pub art: String,
    pub episodes: Vec<Episode>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Shows {
    pub next: u32,
    pub all: Vec<Show>,
}

impl Shows {
    pub fn show(&self, id: u32) -> Option<&Show> {
        self.all.iter().find(|s| s.id == id)
    }

    pub fn episode(&self, id: u32) -> Option<(&Show, &Episode)> {
        self.all.iter().find_map(|s| s.episodes.iter().find(|e| e.id == id).map(|e| (s, e)))
    }

    pub fn episode_mut(&mut self, id: u32) -> Option<&mut Episode> {
        self.all.iter_mut().flat_map(|s| &mut s.episodes).find(|e| e.id == id)
    }

    /// 曲库里的这一条是哪一集
    pub fn by_track(&mut self, track: u32) -> Option<&mut Episode> {
        self.all.iter_mut().flat_map(|s| &mut s.episodes).find(|e| e.track == track && track != 0)
    }

    /// 读到了一份节目单：没订过的加上，订过的把新的几集补进去。返回节目编号和多了几集。
    pub fn take(&mut self, url: &str, feed: Show) -> (u32, usize) {
        let mut next = self.next;
        let mut number = || {
            next += 1;
            next
        };
        let i = match self.all.iter().position(|s| s.url == url) {
            Some(i) => i,
            None => {
                self.all.push(Show { id: number(), url: url.into(), ..Show::default() });
                self.all.len() - 1
            }
        };
        let show = &mut self.all[i];
        let first = show.episodes.is_empty();
        let mut old = std::mem::take(&mut show.episodes);
        let mut added = 0;
        for e in feed.episodes {
            let kept = old.iter().position(|o| o.guid == e.guid).map(|i| old.swap_remove(i));
            show.episodes.push(match kept {
                Some(o) => Episode { id: o.id, done: o.done, at: o.at, fresh: o.fresh, track: o.track, ..e },
                None => {
                    added += 1;
                    Episode { id: number(), fresh: !first, ..e }
                }
            });
        }
        // 节目单里已经撤掉、但下载过的，留着
        show.episodes.extend(old.into_iter().filter(|o| o.track != 0));
        show.episodes.sort_by_key(|e| std::cmp::Reverse(e.date));
        let mut n = 0;
        show.episodes.retain(|e| {
            n += 1;
            n <= MOST || e.track != 0
        });
        (show.title, show.author, show.about) = (feed.title, feed.author, feed.about);
        show.cover = feed.cover.or(show.cover.take());
        show.art = feed.art;
        let id = show.id;
        self.next = next;
        (id, added)
    }
}

/// 读一份节目单（RSS 2.0，带 iTunes 的几个字段）。不是节目单、或者一集能听的都没有，就是空的。
pub fn feed(bytes: &[u8]) -> Option<Show> {
    let text = decode(bytes);
    let mut r = Reader::from_str(&text);
    r.config_mut().check_end_names = false;
    let mut show = Show::default();
    let mut now: Option<Episode> = None;
    let (mut path, mut words): (Vec<String>, String) = (Vec::new(), String::new());
    let mut rss = false;
    let attr = |e: &quick_xml::events::BytesStart, k: &str| {
        e.attributes().with_checks(false).flatten().find(|a| a.key.as_ref() == k).map(|a| plain(&a.value))
    };
    loop {
        let event = match r.read_event() {
            // 写坏了的节目单，读到哪算哪
            Err(_) | Ok(Xml::Eof) => break,
            Ok(e) => e,
        };
        match event {
            Xml::Start(ref e) | Xml::Empty(ref e) => {
                let name = e.name().as_ref().to_lowercase();
                match (name.as_str(), &mut now) {
                    ("rss" | "rdf:rdf", _) => rss = true,
                    ("item", _) => now = Some(Episode::default()),
                    ("enclosure", Some(ep)) if ep.url.is_empty() => {
                        let (url, kind) = (attr(e, "url").unwrap_or_default(), attr(e, "type").unwrap_or_default());
                        let sound = kind.starts_with("audio") || !kind.starts_with("video") && !kind.starts_with("image") && ext(&url).is_some();
                        if sound && web(url.trim()) {
                            ep.url = url.trim().into();
                        }
                    }
                    ("itunes:image", None) => show.art = attr(e, "href").filter(|u| web(u)).unwrap_or_default(),
                    _ => {}
                }
                if matches!(event, Xml::Start(_)) {
                    path.push(name);
                    words.clear();
                }
            }
            Xml::Text(t) => words += &t,
            Xml::CData(t) => words += &t,
            Xml::GeneralRef(t) => match t.resolve_char_ref() {
                Ok(Some(c)) => words.push(c),
                _ => words += resolve_predefined_entity(&t).unwrap_or(" "),
            },
            Xml::End(_) => {
                let Some(name) = path.pop() else { continue };
                let parent = path.last().map_or("", |s| s.as_str());
                let text = std::mem::take(&mut words);
                match (&mut now, name.as_str()) {
                    (Some(_), "item") => {
                        let mut ep = now.take().unwrap_or_default();
                        if ep.url.is_empty() {
                            continue;
                        }
                        if ep.guid.is_empty() {
                            ep.guid = ep.url.clone();
                        }
                        if ep.title.is_empty() {
                            ep.title = "—".into();
                        }
                        if !show.episodes.iter().any(|x| x.guid == ep.guid) {
                            show.episodes.push(ep);
                        }
                    }
                    (Some(_), _) if parent != "item" => {}
                    (Some(ep), "title") => ep.title = line(&text),
                    (Some(ep), "guid") => ep.guid = text.trim().into(),
                    (Some(ep), "pubdate") => ep.date = date(&text).unwrap_or(0),
                    (Some(ep), "itunes:duration") => ep.secs = length(&text).unwrap_or(0.0),
                    (Some(ep), "description" | "itunes:summary" | "content:encoded") => {
                        let t = strip(&text, 1500);
                        if t.len() > ep.about.len() {
                            ep.about = t;
                        }
                    }
                    (None, "title") if parent == "channel" => show.title = line(&text),
                    (None, "itunes:author") if parent == "channel" => show.author = line(&text),
                    (None, "description") if parent == "channel" => show.about = strip(&text, 1500),
                    (None, "url") if parent == "image" && show.art.is_empty() && web(text.trim()) => show.art = text.trim().into(),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    (rss && !show.episodes.is_empty()).then(|| {
        if show.title.is_empty() {
            show.title = show.episodes[0].title.clone();
        }
        show
    })
}

/// 填的是网站而不是节目单时，网页里常写着节目单在哪。
pub fn hint(page: &[u8], base: &str) -> Option<String> {
    let text = String::from_utf8_lossy(page);
    let low = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find("<link").map(|i| i + from) {
        let end = low[i..].find('>')? + i;
        from = end;
        if !low[i..end].contains("application/rss+xml") {
            continue;
        }
        let at = low[i..end].find("href=")? + i + 5;
        let quote = text[at..].chars().next().filter(|c| "\"'".contains(*c))?;
        let url = plain(text[at + 1..end].split(quote).next()?);
        if web(&url) {
            return Some(url);
        }
        let host = base.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
        return url.starts_with('/').then(|| if url.starts_with("//") { format!("https:{url}") } else { host + &url });
    }
    None
}

/// 从别的播客软件导出的订阅列表（OPML）里取出地址。
pub fn list(bytes: &[u8]) -> Vec<String> {
    let text = decode(bytes);
    let mut r = Reader::from_str(&text);
    r.config_mut().check_end_names = false;
    let mut urls: Vec<String> = Vec::new();
    while let Ok(e) = r.read_event() {
        match e {
            Xml::Eof => break,
            Xml::Start(e) | Xml::Empty(e) => {
                let url = e.attributes().with_checks(false).flatten().find(|a| a.key.as_ref().eq_ignore_ascii_case("xmlurl"));
                urls.extend(url.map(|a| plain(&a.value).trim().to_string()).filter(|u| web(u)));
            }
            _ => {}
        }
    }
    let mut seen = std::collections::HashSet::new();
    urls.retain(|u| seen.insert(u.clone()));
    urls
}

pub fn write_list(shows: &Shows) -> String {
    let esc = |s: &str| quick_xml::escape::escape(s).into_owned();
    let rows: String = shows.all.iter().map(|s| format!("    <outline type=\"rss\" text=\"{}\" xmlUrl=\"{}\"/>\n", esc(&s.title), esc(&s.url))).collect();
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head><title>陶音</title></head>\n  <body>\n{rows}  </body>\n</opml>\n")
}

pub fn web(url: &str) -> bool {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/')) && !url.contains(char::is_whitespace)
}

/// 地址末尾写着的格式，认得才算
fn ext(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let e = path.rsplit('/').next()?.rsplit_once('.')?.1.to_lowercase();
    crate::library::EXTENSIONS.contains(&e.as_str()).then_some(e)
}

/// 下载下来存成什么名字：看地址，再看对方说是什么
pub fn file(dir: &Path, show: u32, episode: u32, url: &str, kind: &str) -> PathBuf {
    let e = ext(url).unwrap_or_else(|| {
        match kind.split(';').next().unwrap_or_default().trim() {
            "audio/mp4" | "audio/x-m4a" | "audio/m4a" | "audio/aac" => "m4a",
            "audio/ogg" => "ogg",
            "audio/opus" => "opus",
            "audio/flac" | "audio/x-flac" => "flac",
            "audio/wav" | "audio/x-wav" => "wav",
            _ => "mp3",
        }
        .into()
    });
    dir.join(show.to_string()).join(format!("{episode}.{e}"))
}

/// 节目单不一定是 UTF-8
fn decode(bytes: &[u8]) -> String {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_lowercase();
    let named = head.split("encoding=").nth(1).and_then(|s| s.get(1..)?.split(['"', '\'']).next().map(String::from));
    let enc = named.and_then(|n| encoding_rs::Encoding::for_label(n.as_bytes())).unwrap_or(encoding_rs::UTF_8);
    enc.decode(bytes).0.into_owned()
}

/// 把 `&amp;`、`&#39;` 还原。认不出的照原样留着
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out += &rest[..i];
        rest = &rest[i..];
        let known = rest.find(';').filter(|e| *e < 12).and_then(|e| {
            let name = &rest[1..e];
            let c = match name.strip_prefix('#') {
                Some(n) => n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32)?.to_string(),
                None => match name {
                    "nbsp" => " ".into(),
                    "mdash" => "—".into(),
                    "ndash" => "–".into(),
                    "hellip" => "…".into(),
                    "ldquo" => "“".into(),
                    "rdquo" => "”".into(),
                    "lsquo" => "‘".into(),
                    "rsquo" => "’".into(),
                    "middot" => "·".into(),
                    _ => resolve_predefined_entity(name)?.to_string(),
                },
            };
            Some((c, e + 1))
        });
        let (c, n) = known.unwrap_or(("&".into(), 1));
        out += &c;
        rest = &rest[n..];
    }
    out + rest
}

fn line(s: &str) -> String {
    plain(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 去掉网页标签，段落换成换行，太长就截断
fn strip(s: &str, most: usize) -> String {
    let mut out = String::new();
    for (i, part) in s.split('<').enumerate() {
        let (tag, words) = if i == 0 { ("", part) } else { part.split_once('>').unwrap_or(("", part)) };
        let tag = tag.trim_start_matches('/').to_ascii_lowercase();
        if ["p", "br", "li", "div", "h"].iter().any(|t| tag.starts_with(t)) {
            out.push('\n');
        }
        out += words;
    }
    let lines: Vec<String> = plain(&out).lines().map(line).filter(|l| !l.is_empty()).collect();
    let all = lines.join("\n");
    match all.char_indices().nth(most) {
        Some((i, _)) => all[..i].to_string() + "…",
        None => all,
    }
}

/// "3723"、"62:03"、"1:02:03"
fn length(s: &str) -> Option<f64> {
    s.trim().split(':').try_fold(0.0, |all, p| p.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).map(|v| all * 60.0 + v)).filter(|v| *v < 7.0 * 86400.0)
}

/// "Tue, 02 Dec 2025 08:00:00 +0800"。星期可以没有，时区可以写字母
fn date(s: &str) -> Option<u64> {
    let s = s.split_once(',').map_or(s, |(_, r)| r);
    let mut p = s.split_whitespace();
    let day: i64 = p.next()?.parse().ok()?;
    let month = p.next()?.get(..3)?.to_lowercase();
    let month = "janfebmaraprmayjunjulaugsepoctnovdec".match_indices(&month).find(|(i, _)| i % 3 == 0)?.0 as i64 / 3 + 1;
    let year: i64 = p.next()?.parse().ok()?;
    let year = if year < 100 { year + 2000 } else { year };
    let clock: Vec<i64> = p.next().unwrap_or("0:0").split(':').map(|x| x.parse().unwrap_or(0)).collect();
    let zone = p.next().unwrap_or("+0000");
    let off = match zone {
        "EST" | "CDT" => -300,
        "EDT" => -240,
        "CST" | "MDT" => -360,
        "MST" | "PDT" => -420,
        "PST" => -480,
        z => z.parse::<i64>().map_or(0, |n| n / 100 * 60 + n % 100),
    };
    // 从公历算天数
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 719_468;
    let secs = days * 86400 + clock.first()? * 3600 + (clock.get(1).unwrap_or(&0) - off) * 60 + clock.get(2).unwrap_or(&0);
    u64::try_from(secs).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel>
<title>夜里 &amp; 白天</title><itunes:author>小陶</itunes:author><description><![CDATA[<p>聊&nbsp;天</p><p>第二段</p>]]></description>
<image><url>http://x.test/a.jpg?a=1&amp;b=2</url><title>别的标题</title></image>
<item><title><![CDATA[第二集 &amp; 尾巴]]></title><guid>b</guid><pubDate>Tue, 02 Dec 2025 08:00:00 +0800</pubDate>
<itunes:duration>1:02:03</itunes:duration><enclosure url="https://x.test/2.mp3?k=1&amp;z=2" type="audio/mpeg" length="9"/></item>
<item><title>录像</title><enclosure url="https://x.test/v.mp4" type="video/mp4"/></item>
<item><title>第一集</title><pubDate>1 Dec 2025 00:00 GMT</pubDate><itunes:duration>90</itunes:duration><enclosure url="https://x.test/1.m4a"/></item>
</channel></rss>"#;

    #[test]
    fn reads_a_feed() {
        let s = feed(FEED.as_bytes()).unwrap();
        assert_eq!((s.title.as_str(), s.author.as_str(), s.about.as_str()), ("夜里 & 白天", "小陶", "聊 天\n第二段"));
        assert_eq!(s.art, "http://x.test/a.jpg?a=1&b=2");
        assert_eq!(s.episodes.len(), 2);
        let e = &s.episodes[0];
        assert_eq!((e.title.as_str(), e.secs, e.url.as_str(), e.date), ("第二集 & 尾巴", 3723.0, "https://x.test/2.mp3?k=1&z=2", 1_764_633_600));
        assert_eq!((s.episodes[1].guid.as_str(), s.episodes[1].date), ("https://x.test/1.m4a", 1_764_547_200));
        assert!(feed(b"<html><body>hi</body></html>").is_none() && feed(b"").is_none() && feed(b"<rss><channel><item><enclosure").is_none());
    }

    #[test]
    fn keeps_what_was_heard_and_kept() {
        let mut all = Shows::default();
        let (id, n) = all.take("u", feed(FEED.as_bytes()).unwrap());
        assert_eq!(n, 2);
        let first = all.show(id).unwrap().episodes[0].id;
        assert!(!all.episode(first).unwrap().1.fresh);
        let e = all.episode_mut(first).unwrap();
        (e.done, e.track) = (true, 7);
        let old = all.show(id).unwrap().episodes[1].id;
        // 第一集撤掉，多了第三集
        let mut next = feed(FEED.as_bytes()).unwrap();
        next.episodes[0].guid = "c".into();
        next.episodes[0].date += 9;
        assert_eq!(all.take("u", next), (id, 1));
        let s = all.show(id).unwrap();
        assert_eq!(s.episodes.len(), 3);
        assert!(s.episodes[0].fresh && s.episodes[1].id == first && s.episodes[1].done && s.episodes[1].track == 7);
        assert!(s.episodes[2].id == old && all.all.len() == 1 && all.by_track(7).is_some() && all.by_track(0).is_none());
    }

    #[test]
    fn lists_and_pages() {
        let mut all = Shows::default();
        all.take("https://x.test/f?a=1&b=2", feed(FEED.as_bytes()).unwrap());
        assert_eq!(list(write_list(&all).as_bytes()), ["https://x.test/f?a=1&b=2"]);
        let page = br#"<html><head><LINK rel="alternate" type="application/rss+xml" title="x" href="/feed.xml"></head>"#;
        assert_eq!(hint(page, "https://x.test/shows/1").as_deref(), Some("https://x.test/feed.xml"));
        assert!(hint(b"<link rel=icon href=x>", "https://x.test").is_none());
        assert!(web("https://a.b/c") && !web("file:///etc/passwd") && !web("https://") && !web("http://a b"));
        assert_eq!(file(Path::new("d"), 1, 2, "https://x/y", "audio/x-m4a"), Path::new("d/1/2.m4a"));
        assert_eq!(length("62:03"), Some(3723.0));
        assert!(length("一小时").is_none());
    }
}
