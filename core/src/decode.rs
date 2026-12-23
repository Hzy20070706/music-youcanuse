//! 打开一个文件并解码，统一成双声道。CUE 分轨和跳过首尾静音，都是在这里截一段。

use crate::{
    more::{self, Blocks},
    radio::{Ear, Live},
};
use rodio::{decoder::DecoderBuilder, Decoder, Source};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
    time::Duration,
};

#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    Missing,
    Unplayable,
    NoDevice,
}

enum Raw {
    File(Box<Decoder<BufReader<Plain>>>, Vec<f32>, usize),
    Live(Ear),
    /// 一段一段解的：解好的、用到哪了
    Blocks(Box<dyn Blocks>, Vec<f32>, usize),
}

/// 一次解多少帧
const AT_ONCE: usize = 512;

/// 一段双声道的声音，每次给一帧。
pub struct Frames {
    raw: Raw,
    pub channels: usize,
    pub rate: u32,
    /// 现在读到文件里的哪一帧
    at: u64,
    end: u64,
}

impl Frames {
    /// 从文件里 `from` 秒读到 `to` 秒；`to` 是 0 就读到底。定位不了的文件会从头开始，看 `secs()` 就知道实际在哪。
    pub fn open(path: &Path, from: f64, to: f64) -> Result<Frames, OpenError> {
        let made = std::panic::catch_unwind(|| more::open(path, from)).map_err(|_| OpenError::Unplayable)?;
        if let Some(o) = made {
            let o = o?;
            let frame = |s: f64| (s * o.rate as f64).round() as u64;
            let (at, want) = (frame(o.at), frame(from));
            let mut f = Frames { channels: o.channels, rate: o.rate, raw: Raw::Blocks(o.blocks, Vec::new(), 0), at, end: if to > 0.0 { frame(to) } else { u64::MAX } };
            // 有的只能定位到附近，差的一点点解出来扔掉
            while f.at < want && f.frame().is_some() {}
            return Ok(f);
        }
        let file = File::open(path).map_err(|_| OpenError::Missing)?;
        let len = file.metadata().map_err(|_| OpenError::Missing)?.len();
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        // 没写总长的 MP3，解码库按开头几帧猜一个长度，再照着把“多出来的”剪掉，变码率的会被剪掉一大截
        let mut file = file;
        let whole = ext != "mp3" || crate::mpeg::told(&mut file);
        let skip = if whole || from <= 0.05 { None } else { crate::mpeg::find(&file, from) };
        let build = || {
            let from_byte = skip.map_or(0, |s| s.0);
            let mut raw = DecoderBuilder::new()
                .with_data(BufReader::with_capacity(256 * 1024, Plain::new(file, &ext, from_byte)))
                .with_byte_len(len - from_byte)
                .with_seekable(true)
                .with_gapless(whole)
                .with_hint(&ext)
                .build()
                .ok()?;
            let base = if let Some((_, secs)) = skip { secs } else if from > 0.05 && raw.try_seek(Duration::from_secs_f64(from)).is_ok() { from } else { 0.0 };
            Some((raw, base))
        };
        // 个别坏文件会让解码库 panic，隔离开
        let (raw, base) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build)).ok().flatten().ok_or(OpenError::Unplayable)?;
        let rate = raw.sample_rate().get();
        let frame = |s: f64| (s * rate as f64).round() as u64;
        let mut f = Frames { channels: raw.channels().get() as usize, raw: Raw::File(Box::new(raw), Vec::with_capacity(AT_ONCE * 2), 0), rate, at: frame(base), end: if to > 0.0 { frame(to) } else { u64::MAX } };
        if skip.is_some() {
            while f.at < frame(from) && f.frame().is_some() {}
        }
        Ok(f)
    }

    /// 网络电台：没有头尾，也不能跳。
    pub fn live(live: Arc<Live>) -> Frames {
        Frames { channels: 2, rate: live.rate, raw: Raw::Live(Ear::new(live)), at: 0, end: u64::MAX }
    }

    pub fn secs(&self) -> f64 {
        self.at as f64 / self.rate as f64
    }

    #[inline]
    pub fn frame(&mut self) -> Option<[f32; 2]> {
        if self.at >= self.end {
            return None;
        }
        self.at += 1;
        let (held, at) = match &mut self.raw {
            Raw::Live(ear) => return ear.frame(),
            Raw::File(_, held, at) | Raw::Blocks(_, held, at) => (held, at),
        };
        let n = self.channels;
        if *at + n > held.len() && !self.fill() {
            self.end = self.at;
            return None;
        }
        let (Raw::File(_, held, at) | Raw::Blocks(_, held, at)) = &mut self.raw else { return None };
        let x = &held[*at..*at + n];
        *at += n;
        Some(match x {
            [m] => [*m; 2],
            [l, r] => [*l, *r],
            _ => mix(n, |i| x[i]),
        })
    }

    /// 解出下一小段。这在声卡的线程里跑，坏文件让解码库 panic 时在这里拦住，当它放完了；
    /// 坏数据里也会冒出大得离谱的数，压回来，免得伤耳朵。
    #[cold]
    fn fill(&mut self) -> bool {
        let want = AT_ONCE * self.channels;
        let raw = &mut self.raw;
        let more = std::panic::AssertUnwindSafe(|| match raw {
            Raw::File(raw, held, at) => {
                held.clear();
                *at = 0;
                held.extend(raw.by_ref().take(want));
                true
            }
            Raw::Blocks(blocks, held, at) => {
                held.clear();
                *at = 0;
                blocks.more(held)
            }
            Raw::Live(_) => false,
        });
        let ok = std::panic::catch_unwind(more).unwrap_or(false);
        let (Raw::File(_, held, _) | Raw::Blocks(_, held, _)) = raw else { return false };
        for x in held.iter_mut() {
            *x = if x.is_finite() { x.clamp(-4.0, 4.0) } else { 0.0 };
        }
        ok && held.len() >= self.channels
    }
}

/// 把 FLAC 开头的标签和封面盖成空白再交给解码库。解码用不着它们，打开也更快；
/// 更要紧的是，标签坏了时库会照着写坏的长度去要几个 GB 内存，整个程序跟着倒下。
struct Plain {
    file: File,
    /// 前面这么多字节当作不存在
    base: u64,
    at: u64,
    /// 从小到大：这些位置上的一个字节，读到时要改
    cover: Vec<u64>,
    /// 怎么改
    turn: fn(u8) -> u8,
}

impl Plain {
    fn new(mut file: File, ext: &str, base: u64) -> Plain {
        let (cover, turn): (Vec<u64>, fn(u8) -> u8) = match ext {
            // 这一块是什么：改说是空白
            "flac" => (labels(&mut file).unwrap_or_default(), |b| b & 0x80 | 1),
            // 标成 MPEG-2 的 AAC，和 MPEG-4 的内容一样，解码库只认后一种写法
            "aac" => (older(&file).unwrap_or_default(), |b| b & !8),
            _ => (Vec::new(), |b| b),
        };
        let _ = file.seek(SeekFrom::Start(base));
        Plain { file, base, at: base, cover, turn }
    }
}

/// FLAC 里除了基本参数和定位表，其余每一块的开头在哪
fn labels(f: &mut File) -> std::io::Result<Vec<u64>> {
    // 前面可能有别的东西（ID3 标签、坏数据），解码库会往后找，这里也找
    let mut head = Vec::new();
    f.take(1 << 20).read_to_end(&mut head)?;
    let mut out = Vec::new();
    let Some(i) = head.windows(4).position(|w| w == b"fLaC") else { return Ok(out) };
    let mut at = i as u64 + 4;
    for _ in 0..1000 {
        f.seek(SeekFrom::Start(at))?;
        let mut b = [0u8; 4];
        if f.read_exact(&mut b).is_err() {
            break;
        }
        if !matches!(b[0] & 0x7f, 0 | 1 | 3) {
            out.push(at);
        }
        if b[0] & 0x80 != 0 {
            break;
        }
        at += 4 + u32::from_be_bytes([0, b[1], b[2], b[3]]) as u64;
    }
    Ok(out)
}

/// 标成 MPEG-2 的 AAC（苹果的转换工具写出来就是），每一帧的那个字节在哪
fn older(file: &File) -> std::io::Result<Vec<u64>> {
    let mut f = BufReader::with_capacity(1 << 16, file);
    let mut at = crate::mpeg::skip(&mut f)?;
    let mut out = Vec::new();
    let mut h = [0u8; 6];
    while f.read_exact(&mut h).is_ok() && h[0] == 0xff && h[1] & 0xf6 == 0xf0 {
        let len = ((h[3] & 3) as u64) << 11 | (h[4] as u64) << 3 | (h[5] >> 5) as u64;
        if len < 7 {
            break;
        }
        if h[1] & 8 != 0 {
            out.push(at + 1);
        }
        at += len;
        f.seek_relative(len as i64 - 6)?;
    }
    Ok(out)
}

impl Read for Plain {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        let first = self.cover.partition_point(|c| *c < self.at);
        for c in self.cover[first..].iter().take_while(|c| **c < self.at + n as u64) {
            let b = &mut buf[(c - self.at) as usize];
            *b = (self.turn)(*b);
        }
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Plain {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let to = if let SeekFrom::Start(n) = to { SeekFrom::Start(n + self.base) } else { to };
        self.at = self.file.seek(to)?;
        Ok(self.at.saturating_sub(self.base))
    }
}

/// 几个声道合成两个。环绕声的中置和后置各分一点到左右。
#[inline]
fn mix(channels: usize, at: impl Fn(usize) -> f32) -> [f32; 2] {
    match channels {
        1 => [at(0); 2],
        2 => [at(0), at(1)],
        _ => {
            let (mut l, mut r) = (at(0), at(1));
            for c in 2..channels {
                let s = at(c);
                match c {
                    2 => (l, r) = (l + s * 0.7, r + s * 0.7),
                    3 => {}
                    _ if c % 2 == 0 => l += s * 0.5,
                    _ => r += s * 0.5,
                }
            }
            [l * 0.6, r * 0.6]
        }
    }
}
