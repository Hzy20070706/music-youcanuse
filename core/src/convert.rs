//! 转成 FLAC 或 WAV。原文件不动，新文件放进用户选的文件夹，标签和封面带过去。

use crate::{decode::Frames, flac, library::Track};
use lofty::{file::{AudioFile, TaggedFileExt}, tag::{Accessor, ItemKey, Tag, TagExt, TagType}};
use std::{
    fs,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};

fn safe(name: &str) -> String {
    let s: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
    // 文件名最长 255 个字节，一个汉字占 3 个，留出后面的编号和扩展名
    let mut end = s.len().min(200);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    let s = s[..end].trim().trim_end_matches(['.', ' ']);
    // 这几个名字 Windows 留给了设备，不能用来存文件
    let first = s.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let taken = matches!(&*first, "CON" | "PRN" | "AUX" | "NUL")
        || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT")) && first.as_bytes()[3].is_ascii_digit();
    format!("{}{s}", if taken { "_" } else { "" })
}

/// 同名的不覆盖，后面加个数字。
fn free(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    (1..).map(|n| dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") })).find(|p| !p.exists()).unwrap()
}

pub fn one(t: &Track, dir: &Path, flac: bool) -> Result<PathBuf, String> {
    let info = crate::library::open_tags(&t.path);
    // 有损的文件转过来也不会变好，16 位足够
    let dsd = t.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dsf") || e.eq_ignore_ascii_case("dff"));
    let deep = info.as_ref().and_then(|i| i.properties().bit_depth()).is_some_and(|b| b > 16);
    let bits = if deep || dsd { 24u32 } else { 16 };
    let mut frames = Frames::open(&t.path, t.start, t.end).map_err(|e| format!("{e:?}"))?;
    let (rate, channels) = (frames.rate, frames.channels.min(2));
    let top = (1i64 << (bits - 1)) as f64;
    // 边解边写，几小时的录音也不会占满内存
    let mut got = 0u64;
    let take = |n: usize, out: &mut Vec<i32>| {
        for x in std::iter::from_fn(|| frames.frame()).take(n) {
            got += 1;
            out.extend(x[..channels].iter().map(|&s| (s as f64 * top).round().clamp(-top, top - 1.0) as i32));
        }
    };
    let src = Feed { take, channels, bits, rate, held: Vec::new() };
    let stem = safe(&if t.artist.is_empty() { t.title.clone() } else { format!("{} - {}", t.artist, t.title) });
    let ext = if flac { "flac" } else { "wav" };
    // 先写成另一个名字，中途出错不留下半个文件；同时转好几批时也不会写到一起
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let part = dir.join(format!("taoyin-{}-{}.part", std::process::id(), COUNT.fetch_add(1, Relaxed)));
    let done = if flac { flac_to(src, &part) } else { wav_to(src, &part) };
    // 中间有坏块、转到一半硬盘拔了，解码只会说“放完了”。短了一截就不算转好。
    // MP3 和裸 AAC 的总长可能是估的，不拿来比
    let guess = t.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3") || e.eq_ignore_ascii_case("aac"));
    let short = t.secs - got as f64 / rate as f64;
    let done = done.and_then(|_| if !guess && short > (t.secs * 0.01).max(0.5) { Err("没有读全".into()) } else { Ok(()) });
    let to = free(dir, if stem.is_empty() { "track" } else { &stem }, ext);
    if let Err(e) = done.and_then(|_| fs::rename(&part, &to).map_err(|e| e.to_string())) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    let kind = if flac { TagType::VorbisComments } else { TagType::Id3v2 };
    let mut tag = info.and_then(|i| i.primary_tag().or_else(|| i.first_tag()).cloned()).unwrap_or_else(|| Tag::new(kind));
    tag.re_map(kind);
    // CUE 分轨、在陶音里改过名的，以曲库里写的为准
    tag.set_title(t.title.clone());
    for (v, set) in [(&t.artist, Tag::set_artist as fn(&mut Tag, String)), (&t.album, Tag::set_album), (&t.genre, Tag::set_genre)] {
        if !v.is_empty() {
            set(&mut tag, v.clone());
        }
    }
    if t.no > 0 {
        tag.set_track(t.no as u32);
    }
    if t.disc > 0 {
        tag.set_disk(t.disc);
    }
    if t.year > 0 {
        tag.remove_key(ItemKey::Year);
        tag.remove_key(ItemKey::RecordingDate);
        tag.insert_text(ItemKey::RecordingDate, t.year.to_string());
    }
    let _ = tag.save_to_path(&to, lofty::config::WriteOptions::default());
    Ok(to)
}

/// 要多少给多少的一串采样，左右声道交错
struct Feed<F> {
    take: F,
    channels: usize,
    bits: u32,
    rate: u32,
    held: Vec<i32>,
}

fn flac_to(mut src: Feed<impl FnMut(usize, &mut Vec<i32>)>, to: &Path) -> Result<(), String> {
    let mut run = || {
        let mut w = flac::Writer::new(BufWriter::new(fs::File::create(to)?), src.channels, src.bits, src.rate)?;
        loop {
            src.held.clear();
            (src.take)(4096, &mut src.held);
            if src.held.is_empty() {
                return w.finish();
            }
            w.write(&src.held)?;
        }
    };
    match run() {
        Ok(0) => Err("空".into()),
        Ok(_) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

fn wav_to(mut src: Feed<impl FnMut(usize, &mut Vec<i32>)>, to: &Path) -> Result<(), String> {
    let each = src.bits as usize / 8;
    let mut f = BufWriter::new(fs::File::create(to).map_err(|e| e.to_string())?);
    let mut len = 0u64;
    let mut write = || -> std::io::Result<()> {
        f.write_all(&[0; 44])?;
        loop {
            src.held.clear();
            (src.take)(4096, &mut src.held);
            if src.held.is_empty() {
                break;
            }
            for x in &src.held {
                f.write_all(&x.to_le_bytes()[..each])?;
            }
            len += (src.held.len() * each) as u64;
        }
        if len % 2 == 1 {
            f.write_all(&[0])?;
        }
        f.seek(SeekFrom::Start(0))?;
        f.write_all(&head(len as u32, src.channels, src.bits, src.rate))?;
        f.flush()
    };
    write().map_err(|e| e.to_string())?;
    match len {
        0 => Err("空".into()),
        // WAV 的长度只有 32 位，再长就写不下了
        n if n > u32::MAX as u64 - 64 => Err("太长".into()),
        _ => Ok(()),
    }
}

fn head(len: u32, channels: usize, bits: u32, rate: u32) -> Vec<u8> {
    let each = channels as u32 * bits / 8;
    let mut b = Vec::with_capacity(44);
    b.extend(b"RIFF");
    b.extend(len.wrapping_add(36 + len % 2).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend((channels as u16).to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * each).to_le_bytes());
    b.extend((each as u16).to_le_bytes());
    b.extend((bits as u16).to_le_bytes());
    b.extend(b"data");
    b.extend(len.to_le_bytes());
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_keep_every_sample() {
        let dir = std::env::temp_dir().join(format!("taoyin-convert-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for bits in [16u32, 24] {
            let top = (1i64 << (bits - 1)) as f64 * 0.8;
            let s: Vec<i32> = (0..30_001).map(|i| ((i as f64 * 0.05).sin() * top * if i % 7 == 0 { 0.3 } else { 1.0 }) as i32).collect();
            for name in ["a.wav", "a.flac"] {
                let p = dir.join(name);
                let mut at = 0;
                let take = |n: usize, out: &mut Vec<i32>| {
                    let to = (at + n).min(s.len());
                    out.extend(&s[at..to]);
                    at = to;
                };
                let src = Feed { take, channels: 1, bits, rate: 44100, held: Vec::new() };
                if name == "a.wav" { wav_to(src, &p) } else { flac_to(src, &p) }.unwrap();
                let mut f = Frames::open(&p, 0.0, 0.0).unwrap_or_else(|_| panic!("打不开 {name} {bits}"));
                let full = (1i64 << (bits - 1)) as f64;
                let mut n = 0;
                while let Some(x) = f.frame() {
                    assert_eq!((x[0] as f64 * full).round() as i32, s[n], "{name} {bits} 位第 {n} 个");
                    n += 1;
                }
                assert_eq!((n, f.rate, f.channels), (s.len(), 44100, 1));
            }
        }
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(safe("a/b: c?."), "a b  c");
        assert_eq!(safe("nul"), "_nul");
        assert_eq!(safe("Con.正式版"), "_Con.正式版");
        assert_eq!(safe("Connie"), "Connie");
        assert_eq!(safe(&"长".repeat(100)).len(), 198);
    }
}
