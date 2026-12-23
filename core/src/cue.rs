//! CUE 分轨：一整张 CD 一个文件，旁边的 .cue 写着每首从哪里开始。

use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub file: PathBuf,
    pub no: u32,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: u32,
    pub start: f64,
    /// 0 表示到文件结尾
    pub end: f64,
}

pub fn read(path: &Path) -> Vec<Part> {
    let Ok(bytes) = fs::read(path) else { return Vec::new() };
    let text = match std::str::from_utf8(&bytes) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
        Err(_) => encoding_rs::GBK.decode(&bytes).0.into_owned(),
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    parse(&text).into_iter().filter_map(|p| Some(Part { file: locate(dir, &p.file)?, ..p })).collect()
}

/// CUE 里写的常是 xx.wav，实际压成了 xx.flac，换个扩展名再找。
fn locate(dir: &Path, name: &Path) -> Option<PathBuf> {
    let there = dir.join(name.file_name()?);
    if there.exists() {
        return Some(there);
    }
    ["flac", "wav", "m4a", "mp3", "ogg", "aiff"].iter().map(|e| there.with_extension(e)).find(|p| p.exists())
}

fn parse(text: &str) -> Vec<Part> {
    let (mut album, mut artist, mut genre, mut year, mut file) = (String::new(), String::new(), String::new(), 0, PathBuf::new());
    let mut out: Vec<Part> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let quoted = || rest.trim_matches('"').to_string();
        match word.to_ascii_uppercase().as_str() {
            "FILE" => file = PathBuf::from(rest.rsplit_once(char::is_whitespace).map_or(rest, |x| x.0).trim().trim_matches('"')),
            "REM" => match rest.split_once(' ') {
                Some(("GENRE", g)) => genre = g.trim_matches('"').into(),
                Some(("DATE", y)) => year = y.trim_matches('"').chars().take(4).collect::<String>().parse().unwrap_or(0),
                _ => {}
            },
            "TRACK" => {
                inside = true;
                let no = rest.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
                out.push(Part { file: file.clone(), no, artist: artist.clone(), album: album.clone(), genre: genre.clone(), year, start: -1.0, ..Default::default() });
            }
            "TITLE" if inside => out.last_mut().unwrap().title = quoted(),
            "TITLE" => album = quoted(),
            "PERFORMER" if inside => out.last_mut().unwrap().artist = quoted(),
            "PERFORMER" => artist = quoted(),
            "INDEX" if inside && rest.starts_with("01") => {
                // 只认整数：写坏的（inf、1e999）会变成存不回去的数，把整个曲库带坏
                let mut n = rest[2..].trim().split(':').map(|x| x.parse::<u16>().unwrap_or(0));
                let mut next = || n.next().map_or(0.0, f64::from);
                // 分:秒:帧，一秒 75 帧
                out.last_mut().unwrap().start = next() * 60.0 + next() + next() / 75.0;
            }
            _ => {}
        }
    }
    out.retain(|p| p.start >= 0.0);
    for i in 1..out.len() {
        if out[i].file == out[i - 1].file {
            out[i - 1].end = out[i].start;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_tracks() {
        let p = parse("REM DATE 2003\nREM GENRE Pop\nPERFORMER \"周杰伦\"\nTITLE \"叶惠美\"\nFILE \"a b.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"以父之名\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"懦夫\"\n    PERFORMER \"别人\"\n    INDEX 00 05:40:00\n    INDEX 01 05:42:30\n");
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].title.as_str(), p[0].start, p[0].end, p[0].year), ("以父之名", 0.0, 342.4, 2003));
        assert_eq!((p[1].artist.as_str(), p[1].album.as_str(), p[1].end), ("别人", "叶惠美", 0.0));
        assert_eq!(p[0].file, PathBuf::from("a b.wav"));
    }
}
