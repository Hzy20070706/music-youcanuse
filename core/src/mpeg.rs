//! 没写总长的 MP3。开头有 Xing、Info 或 VBRI 的，长度写在里面；没有的只能一帧一帧数。

use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

/// 一帧有多少字节、多少采样、采样率
fn frame(h: [u8; 4]) -> Option<(u64, u64, u64)> {
    const V1: [[u64; 15]; 3] = [
        [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
        [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
    ];
    const V2: [[u64; 15]; 2] = [
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ];
    if h[0] != 0xff || h[1] & 0xe0 != 0xe0 {
        return None;
    }
    let (ver, layer) = (h[1] >> 3 & 3, 4 - (h[1] >> 1 & 3) as usize);
    let (kbps, hz) = ((h[2] >> 4) as usize, (h[2] >> 2 & 3) as usize);
    if ver == 1 || layer == 4 || kbps == 0 || kbps == 15 || hz == 3 {
        return None;
    }
    let kbps = if ver == 3 { V1[layer - 1][kbps] } else { V2[usize::from(layer > 1)][kbps] };
    let rate = [44100, 48000, 32000][hz] >> match ver { 3 => 0, 2 => 1, _ => 2 };
    let pad = (h[2] >> 1 & 1) as u64;
    Some(match layer {
        1 => ((12_000 * kbps / rate + pad) * 4, 384, rate),
        3 if ver != 3 => (72_000 * kbps / rate + pad, 576, rate),
        _ => (144_000 * kbps / rate + pad, 1152, rate),
    })
}

/// 开头的 ID3 标签有多长
pub fn skip(f: &mut (impl Read + Seek)) -> std::io::Result<u64> {
    let mut at = 0;
    loop {
        f.seek(SeekFrom::Start(at))?;
        let mut h = [0u8; 10];
        if f.read_exact(&mut h).is_err() || &h[..3] != b"ID3" {
            f.seek(SeekFrom::Start(at))?;
            return Ok(at);
        }
        let len = h[6..].iter().fold(0u64, |n, b| n << 7 | (b & 0x7f) as u64);
        at += 10 + len + if h[5] & 0x10 != 0 { 10 } else { 0 };
    }
}

/// 开头写没写总长。找不到第一帧的当写了，不去管它。
pub fn told(f: &mut (impl Read + Seek)) -> bool {
    let mut look = || -> std::io::Result<bool> {
        skip(f)?;
        let mut head = Vec::new();
        f.by_ref().take(1 << 16).read_to_end(&mut head)?;
        let at = (0..head.len().saturating_sub(4)).find(|&i| {
            let next = frame([head[i], head[i + 1], head[i + 2], head[i + 3]]).map(|x| i + x.0 as usize);
            next.is_some_and(|n| n + 4 <= head.len() && frame([head[n], head[n + 1], head[n + 2], head[n + 3]]).is_some())
        });
        let Some(at) = at else { return Ok(true) };
        let first = &head[at..(at + 200).min(head.len())];
        Ok([b"Xing", b"Info", b"VBRI"].iter().any(|m| first.windows(4).any(|w| w == *m)))
    };
    look().unwrap_or(true)
}

/// 没写总长的，数出一共多少秒；写了的返回 None。
pub fn count(path: &Path) -> Option<f64> {
    let mut f = BufReader::with_capacity(1 << 16, File::open(path).ok()?);
    if told(&mut f) {
        return None;
    }
    walk(&mut f, |_, _| true)
}

/// 不管写没写，从头数一遍。标签坏得什么都读不出来时用。
pub fn measure(path: &Path) -> Option<f64> {
    walk(&mut BufReader::with_capacity(1 << 16, File::open(path).ok()?), |_, _| true)
}

/// 没写总长的，第 `to` 秒在文件的哪个字节。解码库自己找会照着猜的长度算错地方。
/// 往前多退十帧：后面的帧要借用前面几帧里存的数据，才解得出完整的声音。返回字节和那里是第几秒。
pub fn find(file: &File, to: f64) -> Option<(u64, f64)> {
    let mut f = BufReader::with_capacity(1 << 16, file);
    let mut last = std::collections::VecDeque::with_capacity(12);
    walk(&mut f, |at, secs| {
        if last.len() > 10 {
            last.pop_front();
        }
        last.push_back((at, secs));
        secs < to
    })?;
    last.front().copied()
}

/// 一帧一帧往后走，每到一帧说一声它在哪、是第几秒，返回 false 就停。最后返回走了多少秒。
fn walk(f: &mut BufReader<impl std::borrow::Borrow<File> + Read + Seek>, mut each: impl FnMut(u64, f64) -> bool) -> Option<f64> {
    let mut at = skip(f).ok()?;
    let len = f.get_ref().borrow().metadata().ok()?.len();
    // 刚开头也当作没对上
    let (mut secs, mut lost) = (0.0, 1);
    while at + 4 <= len {
        let mut h = [0u8; 4];
        f.read_exact(&mut h).ok()?;
        // 封面、标签里也有凑巧像帧头的字节：没对上的时候，要后面紧跟着同样采样率的一帧才算
        let mut found = frame(h);
        if let Some((size, _, rate)) = found.filter(|_| lost > 0) {
            let mut n = [0u8; 4];
            f.seek_relative(size as i64 - 4).ok()?;
            let next = f.read_exact(&mut n).is_ok() && frame(n).is_some_and(|x| x.2 == rate);
            f.seek(SeekFrom::Start(at + 4)).ok()?;
            if !next && at + size < len {
                found = None;
            }
        }
        match found {
            Some((size, samples, rate)) if at + size <= len + 4 => {
                if !each(at, secs) {
                    break;
                }
                secs += samples as f64 / rate as f64;
                at += size;
                f.seek_relative(size as i64 - 4).ok()?;
                lost = 0;
            }
            _ => {
                // 结尾的标签，或者中间有坏数据：往后找下一帧
                lost += 1;
                if lost > 1 << 20 {
                    break;
                }
                at += 1;
                f.seek_relative(-3).ok()?;
            }
        }
    }
    (secs > 0.0).then_some(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_frames_nobody_wrote_down() {
        let one = |i: u8, kbps: usize| {
            let mut b = vec![0u8; 144_000 * kbps / 44100];
            b[..4].copy_from_slice(&[0xff, 0xfb, i << 4, 0]);
            b
        };
        let p = std::env::temp_dir().join(format!("taoyin-mpeg-{}.mp3", std::process::id()));
        let mut b = one(14, 320).repeat(40);
        b.extend(one(5, 64).repeat(3000));
        std::fs::write(&p, &b).unwrap();
        let want = 3040.0 * 1152.0 / 44100.0;
        assert!((count(&p).unwrap() - want).abs() < 0.05);
        // 能一直放到头
        let mut f = crate::decode::Frames::open(&p, 0.0, 0.0).unwrap();
        while f.frame().is_some() {}
        assert!((f.secs() - want).abs() < 0.2, "{} {want}", f.secs());
        // 跳到中间，剩下的长度也要对
        let mut f = crate::decode::Frames::open(&p, 40.0, 0.0).unwrap();
        assert!((f.secs() - 40.0).abs() < 0.01);
        let n = std::iter::from_fn(|| f.frame()).count();
        assert!((n as f64 / 44100.0 - (want - 40.0)).abs() < 0.2, "{n}");
        // 写了总长的不用数
        b[36..40].copy_from_slice(b"Xing");
        std::fs::write(&p, &b).unwrap();
        assert_eq!(count(&p), None);
        let _ = std::fs::remove_file(&p);
    }
}
