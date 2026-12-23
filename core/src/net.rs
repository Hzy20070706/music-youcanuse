//! 唯一会联网的地方。设置里默认关着；打开之后，也只在点“上网找”时才发一次请求。
//! 找歌词和封面发出去的只有歌名、艺人和专辑名；播客和电台只连用户自己填的地址。

use serde::Deserialize;
use std::{
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};

/// 测试时可以指到本机
fn host(var: &str, real: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| real.into())
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .user_agent("taoyin/0.4")
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
        .build()
        .into()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Hit {
    duration: f64,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

/// 到 LRCLIB 找歌词，它不用账号。长度对不上的不要，宁可说没找到。
pub fn lyrics(title: &str, artist: &str, secs: f64) -> Result<Option<String>, String> {
    let url = format!("{}/api/search", host("TAOYIN_LRCLIB", "https://lrclib.net"));
    let hits: Vec<Hit> = agent()
        .get(&url)
        .query("track_name", title)
        .query("artist_name", artist)
        .call()
        .and_then(|mut r| r.body_mut().read_json())
        .map_err(|e| e.to_string())?;
    let near = |h: &&Hit| (h.duration - secs).abs() <= 4.0;
    let text = |s: &Option<String>| s.clone().filter(|s| !s.trim().is_empty());
    let timed = hits.iter().filter(near).min_by(|a, b| (a.duration - secs).abs().total_cmp(&(b.duration - secs).abs()).then(b.synced_lyrics.is_some().cmp(&a.synced_lyrics.is_some())));
    Ok(hits
        .iter()
        .filter(near)
        .find_map(|h| text(&h.synced_lyrics))
        .or_else(|| timed.and_then(|h| text(&h.plain_lyrics))))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Releases {
    releases: Vec<Release>,
}
#[derive(Deserialize)]
struct Release {
    id: String,
    #[serde(default)]
    score: u32,
}

/// 到 MusicBrainz 认出专辑，再从 Cover Art Archive 取封面。两处都不用账号。
pub fn cover(album: &str, artist: &str) -> Result<Option<Vec<u8>>, String> {
    let quote = |s: &str| s.replace(['"', '\\'], " ");
    let mut q = format!("release:\"{}\"", quote(album));
    if !artist.is_empty() {
        q += &format!(" AND artist:\"{}\"", quote(artist));
    }
    let web = agent();
    let found: Releases = web
        .get(format!("{}/ws/2/release", host("TAOYIN_MUSICBRAINZ", "https://musicbrainz.org")))
        .query("query", q)
        .query("fmt", "json")
        .query("limit", "5")
        .call()
        .and_then(|mut r| r.body_mut().read_json())
        .map_err(|e| e.to_string())?;
    let base = host("TAOYIN_COVERART", "https://coverartarchive.org");
    for r in found.releases.iter().filter(|r| r.score >= 90 && r.id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')) {
        if let Ok(mut got) = web.get(format!("{base}/release/{}/front-500", r.id)).call() {
            if let Ok(bytes) = got.body_mut().with_config().limit(12 << 20).read_to_vec() {
                return Ok(Some(bytes));
            }
        }
    }
    Ok(None)
}

/// 连着不断的一条声音。`every` 是每隔多少字节夹一段歌名，0 是没有。
pub struct Stream {
    pub body: Box<dyn std::io::Read + Send + Sync>,
    pub kind: String,
    pub every: usize,
}

/// 要传很久的东西用：只限连上的时间，不限传完的时间
fn patient() -> ureq::Agent {
    let wait = Some(Duration::from_secs(15));
    ureq::Agent::config_builder()
        .timeout_resolve(wait)
        .timeout_connect(wait)
        .timeout_recv_response(wait)
        .user_agent("taoyin/0.4")
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
        .build()
        .into()
}

/// 取一份不大的东西：播客的节目单、封面
pub fn get(url: &str, most: u64) -> Result<Vec<u8>, String> {
    let mut got = agent().get(url).call().map_err(|e| e.to_string())?;
    got.body_mut().with_config().limit(most).read_to_vec().map_err(|e| e.to_string())
}

/// 这么久没有新数据，就当断了
const SILENT: Duration = Duration::from_secs(45);

/// 把一个文件存到 `to`，断过的接着传。`part` 每隔一会儿收到进度，返回 false 就停下。返回对方说的格式。
pub fn save(url: &str, to: &Path, part: impl Fn(f32) -> bool) -> Result<String, String> {
    // 旁边记着对方给这份文件的记号。记号变了（节目里插的广告换过），对方会从头给，不会前后接错；没有记号就从头下
    let mark = to.with_extension("mark");
    let old = std::fs::read_to_string(&mark).unwrap_or_default();
    let have = if old.is_empty() { 0 } else { to.metadata().map_or(0, |m| m.len()) };
    let mut ask = patient().get(url);
    if have > 0 {
        ask = ask.header("Range", format!("bytes={have}-")).header("If-Range", &old);
    }
    let got = match ask.call() {
        // 上次其实已经传完了，或者对方不认，从头来
        Err(ureq::Error::StatusCode(416)) => {
            std::fs::remove_file(to).map_err(|e| e.to_string())?;
            return save(url, to, part);
        }
        r => r.map_err(|e| e.to_string())?,
    };
    let head = |k: &str| got.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let on = got.status().as_u16() == 206;
    if on && !head("content-range").trim_start().strip_prefix("bytes").is_some_and(|r| r.trim_start().starts_with(&format!("{have}-"))) {
        let _ = std::fs::remove_file(to);
        return Err("接不上".into());
    }
    let (kind, size) = (head("content-type"), head("content-length").parse::<u64>().unwrap_or(0));
    if kind.starts_with("text/html") {
        return Err("不是声音".into());
    }
    // 等对方回话的时候，可能已经不要了
    if !part(0.0) {
        return Err("停下了".into());
    }
    if !on {
        let tag = Some(head("etag")).filter(|t| t.starts_with('"')).unwrap_or_else(|| head("last-modified"));
        let _ = if tag.is_empty() { std::fs::remove_file(&mark) } else { std::fs::write(&mark, tag) };
    }
    let mut done = if on { have } else { 0 };
    let all = done + size;
    let mut file = std::fs::OpenOptions::new().create(true).write(true).append(on).truncate(!on).open(to).map_err(|e| e.to_string())?;
    let mut body = got.into_body().into_reader();
    // 网断了（合上盖子、换了 Wi-Fi）时，读会一直等下去。放到另一条线程里读，这边才能说停就停
    let (tx, rx) = std::sync::mpsc::sync_channel(4);
    std::thread::spawn(move || loop {
        let mut buf = vec![0u8; 1 << 16];
        let got = body.read(&mut buf).map(|n| {
            buf.truncate(n);
            buf
        });
        let last = got.as_ref().map_or(true, |b| b.is_empty());
        if tx.send(got).is_err() || last {
            break;
        }
    });
    let mut told = Instant::now();
    let mut heard = Instant::now();
    loop {
        let buf = match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(b) => b.map_err(|e| e.to_string())?,
            Err(_) if heard.elapsed() > SILENT => return Err("没动静了".into()),
            Err(_) => {
                if !part(if size > 0 { done as f32 / all as f32 } else { 0.0 }) {
                    return Err("停下了".into());
                }
                continue;
            }
        };
        if buf.is_empty() {
            break;
        }
        heard = Instant::now();
        file.write_all(&buf).map_err(|e| e.to_string())?;
        done += buf.len() as u64;
        if told.elapsed() > Duration::from_millis(200) {
            told = Instant::now();
            if !part(if size > 0 { done as f32 / all as f32 } else { 0.0 }) {
                return Err("停下了".into());
            }
        }
    }
    if size > 0 && done < all {
        return Err("没传完".into());
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&mark);
    Ok(kind)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Shelf {
    results: Vec<Entry>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    collection_name: String,
    artist_name: String,
    feed_url: String,
}

/// 按名字找播客，用苹果公开的播客目录，不用账号。只发出去填的那几个字。返回名字、作者和节目单地址。
pub fn podcasts(name: &str) -> Result<Vec<(String, String, String)>, String> {
    let got: Shelf = agent()
        .get(format!("{}/search", host("TAOYIN_PODCASTS", "https://itunes.apple.com")))
        .query("media", "podcast")
        .query("limit", "12")
        .query("term", name)
        .call()
        .and_then(|mut r| r.body_mut().read_json())
        .map_err(|e| e.to_string())?;
    Ok(got.results.into_iter().filter(|e| crate::podcast::web(&e.feed_url)).map(|e| (e.collection_name, e.artist_name, e.feed_url)).collect())
}

/// 连上用户自己填的电台地址。除了地址本身，什么都不发。
pub fn stream(url: &str) -> Result<Stream, String> {
    let got = patient().get(url).header("Icy-MetaData", "1").call().map_err(|e| e.to_string())?;
    let head = |k: &str| got.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let (kind, every) = (head("content-type"), head("icy-metaint").parse().unwrap_or(0));
    Ok(Stream { body: Box::new(Shared(std::sync::Mutex::new(got.into_body().into_reader()))), kind, every })
}

/// 解码库要求读的东西能在线程间共用，其实只有一条线程在读。
struct Shared<R>(std::sync::Mutex<R>);
impl<R: std::io::Read> std::io::Read for Shared<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.get_mut().map_err(|_| std::io::ErrorKind::Other)?.read(buf)
    }
}
