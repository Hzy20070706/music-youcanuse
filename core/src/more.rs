//! 常用解码库不认的几种格式：Opus、APE、WavPack、DSD（DSF、DFF）。
//! 每种都做成“一次给一小段”的样子，交给 decode.rs 用。

use crate::decode::OpenError;
use ape_decoder::ApeDecoder;
use opus_pure::{OggOpusReader, OggPacket};
use oxideav_wavpack::{decode_range, StreamIndex};
use std::{
    fs::File,
    io::{BufReader, Cursor, Read, Seek, SeekFrom},
    path::Path,
    sync::{
        mpsc::{sync_channel, Receiver},
        Mutex,
    },
};

/// 扩展名归这里管的
pub const EXTENSIONS: &[&str] = &["opus", "ape", "wv", "dsf", "dff"];

pub trait Blocks: Send {
    /// 再解一段，左右交错地写进 `out`。返回 false 是放完了。
    fn more(&mut self, out: &mut Vec<f32>) -> bool;
}

/// 这几种一段可能有好几秒，解一段要几十毫秒，放在声卡那条线程里会断音。所以另开一条线程提前解好。
struct Ahead {
    first: Option<Vec<f32>>,
    rest: Mutex<Receiver<Vec<f32>>>,
}

impl Blocks for Ahead {
    fn more(&mut self, out: &mut Vec<f32>) -> bool {
        let Some(next) = self.first.take().or_else(|| self.rest.get_mut().ok()?.recv().ok()) else { return false };
        *out = next;
        true
    }
}

impl Opened {
    /// 第一段现场等着解好，一开始就不会断；一段都解不出来就是坏文件
    fn ahead(mut self) -> Option<Opened> {
        let (tx, rx) = sync_channel(3);
        let mut blocks = self.blocks;
        let size = self.channels * (1 << 16);
        let work = move || loop {
            let mut out = Vec::new();
            if !blocks.more(&mut out) {
                break;
            }
            // 太长的切短，免得占太多内存；对面不要了就停
            if out.chunks(size).any(|c| tx.send(c.to_vec()).is_err()) {
                break;
            }
        };
        let _ = std::thread::Builder::new().name("ahead".into()).spawn(move || std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)));
        self.blocks = Box::new(Ahead { first: Some(rx.recv().ok()?), rest: Mutex::new(rx) });
        Some(self)
    }
}

/// 整个文件多少秒。标签库不认 DFF，靠这个。
pub fn secs(path: &Path) -> Option<f64> {
    let mut f = BufReader::new(File::open(path).ok()?);
    let mut head = [0u8; 4];
    f.read_exact(&mut head).ok()?;
    let (rate, _, _, bytes, ..) = if &head == b"DSD " { dsf(&mut f)? } else { dff(&mut f, &head)? };
    Some(bytes as f64 * 8.0 / rate as f64)
}

pub struct Opened {
    pub blocks: Box<dyn Blocks>,
    pub rate: u32,
    pub channels: usize,
    /// 真正从第几秒开始
    pub at: f64,
}

/// 不归这里管的返回 None。`.ogg` 里装的也可能是 Opus，看一眼开头才知道。
pub fn open(path: &Path, from: f64) -> Option<Result<Opened, OpenError>> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let made = match ext.as_str() {
        "opus" => opus(path, from),
        "ogg" | "oga" if is_opus(path) => opus(path, from),
        "ape" => ape(path, from),
        "wv" => wavpack(path, from),
        "dsf" | "dff" => dsd(path, from),
        _ => return None,
    };
    Some(made.and_then(Opened::ahead).ok_or(if path.exists() { OpenError::Unplayable } else { OpenError::Missing }))
}

fn is_opus(path: &Path) -> bool {
    let mut b = [0u8; 80];
    File::open(path).and_then(|mut f| f.read(&mut b)).is_ok_and(|n| b[..n].windows(8).any(|w| w == b"OpusHead"))
}

// ---- Opus

struct Opus {
    reader: OggOpusReader<Cursor<Vec<u8>>>,
    decoder: opus_pure::OpusDecoder,
    packet: OggPacket,
    channels: usize,
    gain: f32,
    /// 还要扔掉多少帧才到想要的地方
    skip: u64,
    /// 还剩多少帧，超出的是编码时补的空白
    left: u64,
    pcm: Vec<f32>,
}

/// 解码器要先听一小会儿才准，所以从前面 80 毫秒开始解
const WARM: u64 = 3840;

/// Ogg 的一页：在文件里从哪到哪，结束时一共多少帧，是不是接着上一页没写完的包
struct Page {
    start: usize,
    end: usize,
    granule: i64,
    open: bool,
}

fn pages(b: &[u8]) -> Vec<Page> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 27 <= b.len() && &b[i..i + 4] == b"OggS" {
        let n = b[i + 26] as usize;
        let Some(table) = b.get(i + 27..i + 27 + n) else { break };
        let end = i + 27 + n + table.iter().map(|&x| x as usize).sum::<usize>();
        if end > b.len() {
            break;
        }
        let granule = i64::from_le_bytes(b[i + 6..i + 14].try_into().unwrap_or_default());
        out.push(Page { start: i, end, granule, open: b[i + 5] & 1 == 1 });
        i = end;
    }
    out
}

fn opus(path: &Path, from: f64) -> Option<Opened> {
    let bytes = std::fs::read(path).ok()?;
    let pages = pages(&bytes);
    let last = pages.iter().map(|p| p.granule).max()?.max(0) as u64;
    let head = OggOpusReader::new(Cursor::new(&bytes[..])).ok()?.head().clone();
    let channels = head.channel_count as usize;
    if !(1..=2).contains(&channels) {
        return None;
    }
    let pre = head.pre_skip as u64;
    let total = last.saturating_sub(pre);
    let want = ((from * 48000.0) as u64).min(total);
    // 头两页（有时更多）是说明，之后找到目标前面最近的一页，中间的整段剪掉
    let intro = pages.iter().position(|p| p.granule > 0).unwrap_or(pages.len());
    let goal = (want + pre).saturating_sub(WARM) as i64;
    let mut begin = 0;
    let mut data = bytes;
    if want > 0 {
        let cut = pages.iter().enumerate().skip(intro).filter(|(i, p)| p.granule <= goal && p.granule >= 0 && pages.get(i + 1).is_some_and(|n| !n.open)).map(|(i, _)| i).last();
        if let Some(i) = cut {
            begin = pages[i].granule as u64;
            let from = pages.get(intro)?.start;
            data.drain(from..pages[i].end);
        }
    }
    let reader = OggOpusReader::new(Cursor::new(data)).ok()?;
    let decoder = opus_pure::OpusDecoder::new(48000, channels).ok()?;
    Some(Opened {
        blocks: Box::new(Opus {
            reader,
            decoder,
            packet: OggPacket::default(),
            channels,
            gain: 10f32.powf(head.output_gain_q8 as f32 / 256.0 / 20.0),
            skip: want + pre - begin,
            left: total - want,
            pcm: vec![0.0; 5760 * channels],
        }),
        rate: 48000,
        channels,
        at: want as f64 / 48000.0,
    })
}

impl Blocks for Opus {
    fn more(&mut self, out: &mut Vec<f32>) -> bool {
        while self.left > 0 {
            if !matches!(self.reader.read_packet_into(&mut self.packet), Ok(true)) {
                return false;
            }
            // 坏掉的一小包跳过去，后面照放
            let Ok(n) = self.decoder.decode(&self.packet.data, 5760, &mut self.pcm) else { continue };
            let skip = self.skip.min(n as u64);
            self.skip -= skip;
            let take = (n as u64 - skip).min(self.left);
            if take > 0 {
                self.left -= take;
                let (a, b) = (skip as usize * self.channels, (skip + take) as usize * self.channels);
                out.extend(self.pcm[a..b].iter().map(|x| x * self.gain));
                return true;
            }
        }
        false
    }
}

// ---- APE

struct Ape {
    decoder: ApeDecoder<BufReader<File>>,
    frame: u32,
    skip: usize,
    bits: u16,
    channels: usize,
}

fn ape(path: &Path, from: f64) -> Option<Opened> {
    let mut decoder = ApeDecoder::new(BufReader::with_capacity(1 << 18, File::open(path).ok()?)).ok()?;
    let i = decoder.info().clone();
    if i.is_floating_point || i.is_big_endian || i.is_signed_8bit || i.channels == 0 || i.sample_rate == 0 {
        return None;
    }
    let pos = decoder.seek((from * i.sample_rate as f64) as u64).ok()?;
    Some(Opened {
        rate: i.sample_rate,
        channels: i.channels as usize,
        at: pos.actual_sample as f64 / i.sample_rate as f64,
        blocks: Box::new(Ape { decoder, frame: pos.frame_index, skip: pos.skip_samples as usize, bits: i.bits_per_sample, channels: i.channels as usize }),
    })
}

impl Blocks for Ape {
    fn more(&mut self, out: &mut Vec<f32>) -> bool {
        if self.frame >= self.decoder.total_frames() {
            return false;
        }
        let Ok(b) = self.decoder.decode_frame(self.frame) else { return false };
        self.frame += 1;
        let size = self.bits as usize / 8;
        let b = &b[(std::mem::take(&mut self.skip) * self.channels * size).min(b.len())..];
        match size {
            1 => out.extend(b.iter().map(|&x| (x as f32 - 128.0) / 128.0)),
            2 => out.extend(b.chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]]) as f32 / 32768.0)),
            3 => out.extend(b.chunks_exact(3).map(|x| (i32::from_le_bytes([0, x[0], x[1], x[2]]) >> 8) as f32 / 8_388_608.0)),
            4 => out.extend(b.chunks_exact(4).map(|x| i32::from_le_bytes([x[0], x[1], x[2], x[3]]) as f32 / 2_147_483_648.0)),
            _ => return false,
        }
        true
    }
}

// ---- WavPack

struct Wave {
    bytes: Vec<u8>,
    index: StreamIndex,
    at: u64,
    scale: f32,
    float: bool,
}

fn wavpack(path: &Path, from: f64) -> Option<Opened> {
    let bytes = std::fs::read(path).ok()?;
    let index = StreamIndex::scan(&bytes).ok()?;
    let rate = oxideav_wavpack::StreamReader::with_index(&bytes, index.clone()).ok()?.sample_rate().ok()??;
    // 每个样本占几个字节，写在第一块的标记里
    let first = bytes.windows(4).position(|w| w == b"wvpk")?;
    let flags = u32::from_le_bytes(bytes.get(first + 24..first + 28)?.try_into().ok()?);
    if flags >> 31 == 1 || !index.is_seekable() {
        return None; // 里面装的是 DSD
    }
    let size = (flags & 3) + 1;
    let at = (index.first_frame() + (from * rate as f64) as u64).min(index.end_frame());
    Some(Opened {
        rate,
        channels: index.channels(),
        at: (at - index.first_frame()) as f64 / rate as f64,
        blocks: Box::new(Wave { scale: 1.0 / (1u64 << (size * 8 - 1)) as f32, float: flags & 0x80 != 0, bytes, index, at }),
    })
}

impl Blocks for Wave {
    fn more(&mut self, out: &mut Vec<f32>) -> bool {
        // 按文件自己的分块走，每块只解一次
        let Some(set) = self.index.set_for_frame(self.at) else { return false };
        let n = set.end_frame() - self.at;
        let Ok(pcm) = decode_range(&self.bytes, &self.index, self.at, n) else { return false };
        self.at += n;
        match self.float {
            true => out.extend(pcm.iter().map(|&x| f32::from_bits(x as u32))),
            false => out.extend(pcm.iter().map(|&x| x as f32 * self.scale)),
        }
        n > 0
    }
}

// ---- DSD：一秒几百万个 0 和 1，低通滤波后变成 88.2 kHz 的普通声音

struct Dsd {
    file: BufReader<File>,
    /// 每个输出帧用掉几个字节
    step: usize,
    /// 滤波器按字节查表：第几个字节、这个字节是什么 → 加多少
    table: Vec<[f32; 256]>,
    channels: usize,
    /// 每个声道连着放这么多字节再换下一个声道
    run: usize,
    /// 每个声道还没用完的字节
    held: Vec<Vec<u8>>,
    left: u64,
}

/// 滤波器长度，按 88.2 kHz 的帧数算
const SPAN: usize = 32;

fn dsd(path: &Path, from: f64) -> Option<Opened> {
    let mut f = BufReader::with_capacity(1 << 17, File::open(path).ok()?);
    let mut head = [0u8; 4];
    f.read_exact(&mut head).ok()?;
    // (每秒几个 0/1，几个声道，声音从哪开始，每个声道多少字节，一段多长，低位在前吗)
    let (rate, channels, start, bytes, run, low_first) = if &head == b"DSD " { dsf(&mut f)? } else { dff(&mut f, &head)? };
    if !(1..=6).contains(&channels) || rate % 88200 != 0 || rate / 88200 < 32 {
        return None;
    }
    let step = rate as usize / 88200 / 8;
    let total = bytes / step as u64;
    // 对齐到一整段，再往前退一点给滤波器热身
    let want = ((from * 88200.0) as u64).min(total);
    let block = want.saturating_sub(2 * SPAN as u64) * step as u64 / run as u64;
    // 每个声道的字节数要是 step 的整数倍，后面才对得齐
    let block = if run % step == 0 { block } else { block - block % step as u64 };
    let at = block * run as u64 / step as u64;
    f.seek(SeekFrom::Start(start + block * (run * channels) as u64)).ok()?;
    Some(Opened {
        blocks: Box::new(Dsd { file: f, step, table: table(step, low_first), channels, run, held: vec![vec![0x69; SPAN * step - step]; channels], left: bytes - block * run as u64 }),
        rate: 88200,
        channels,
        at: at as f64 / 88200.0,
    })
}

type Layout = (u32, usize, u64, u64, usize, bool);

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap_or_default())
}

fn dsf(f: &mut BufReader<File>) -> Option<Layout> {
    let mut b = [0u8; 92];
    f.seek(SeekFrom::Start(0)).ok()?;
    f.read_exact(&mut b).ok()?;
    if &b[28..32] != b"fmt " || &b[80..84] != b"data" || u32_at(&b, 44) != 0 {
        return None;
    }
    let samples = u64::from_le_bytes(b[64..72].try_into().ok()?);
    let (channels, run) = (u32_at(&b, 52) as usize, u32_at(&b, 72) as usize);
    // 文件头写的长度不能全信：不会比文件本身还长，一段也不会有几 GB
    if !(1..=8).contains(&channels) || !(1..=1 << 20).contains(&run) {
        return None;
    }
    let most = f.get_ref().metadata().ok()?.len().saturating_sub(92) / channels as u64;
    Some((u32_at(&b, 56), channels, 92, (samples / 8).min(most), run, u32_at(&b, 60) == 1))
}

fn dff(f: &mut BufReader<File>, head: &[u8; 4]) -> Option<Layout> {
    if head != b"FRM8" {
        return None;
    }
    let (mut rate, mut channels) = (0u32, 0usize);
    let mut at = 16u64;
    loop {
        let mut h = [0u8; 12];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut h).ok()?;
        let size = u64::from_be_bytes(h[4..12].try_into().ok()?);
        match &h[..4] {
            b"PROP" => {
                let mut b = vec![0; size.min(1 << 16) as usize];
                f.read_exact(&mut b).ok()?;
                let mut i = 4;
                while i + 12 <= b.len() {
                    let n = u64::from_be_bytes(b[i + 4..i + 12].try_into().ok()?) as usize;
                    let body = b.get(i + 12..(i + 12).checked_add(n)?)?;
                    match &b[i..i + 4] {
                        b"FS  " => rate = u32::from_be_bytes(body.get(..4)?.try_into().ok()?),
                        b"CHNL" => channels = u16::from_be_bytes(body.get(..2)?.try_into().ok()?) as usize,
                        // 压缩过的（DST）放不了
                        b"CMPR" if body.get(..4)? != b"DSD " => return None,
                        _ => {}
                    }
                    i += 12 + n + n % 2;
                }
            }
            b"DSD " if (1..=8).contains(&channels) => {
                let most = f.get_ref().metadata().ok()?.len().saturating_sub(at + 12);
                return Some((rate, channels, at + 12, size.min(most) / channels as u64, 1, false));
            }
            _ => {}
        }
        at = at.checked_add(12 + size % 2)?.checked_add(size)?;
    }
}

/// 加窗的低通滤波器，20 kHz 以内平直，把 DSD 带来的高频噪声滤掉。
fn table(step: usize, low_first: bool) -> Vec<[f32; 256]> {
    let taps = SPAN * step * 8;
    let cut = 26_000.0 / 88_200.0 / (step * 8) as f64;
    let mid = (taps - 1) as f64 / 2.0;
    let h: Vec<f64> = (0..taps)
        .map(|i| {
            let x = i as f64 - mid;
            let sinc = if x == 0.0 { 2.0 * cut } else { (std::f64::consts::TAU * cut * x).sin() / (std::f64::consts::PI * x) };
            let t = std::f64::consts::TAU * i as f64 / (taps - 1) as f64;
            // 布莱克曼-哈里斯窗，旁瓣压到 -92 dB
            sinc * (0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos())
        })
        .collect();
    // DSD 的满幅是调制度的一半，乘 2 才和普通唱片一样响
    let gain = 2.0 / h.iter().sum::<f64>();
    h.chunks_exact(8)
        .map(|c| {
            std::array::from_fn(|byte| {
                let bit = |k: usize| if low_first { byte >> k & 1 } else { byte >> (7 - k) & 1 };
                (0..8).map(|k| if bit(k) == 1 { c[k] } else { -c[k] }).sum::<f64>() as f32 * gain as f32
            })
        })
        .collect()
}

impl Blocks for Dsd {
    fn more(&mut self, out: &mut Vec<f32>) -> bool {
        // 凑够约 4 KB 再算
        let runs = 4096usize.div_ceil(self.run);
        let mut raw = vec![0u8; self.run * self.channels * runs];
        let mut got = 0;
        while got < raw.len() {
            match self.file.read(&mut raw[got..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
        }
        let each = ((got / self.channels) as u64).min(self.left) as usize;
        if each == 0 {
            return false;
        }
        self.left -= each as u64;
        for (c, held) in self.held.iter_mut().enumerate() {
            let mine = raw.chunks(self.run * self.channels).flat_map(|r| r.chunks(self.run).nth(c).unwrap_or(&[]));
            held.extend(mine.take(each));
        }
        let need = self.table.len();
        let frames = (self.held[0].len() + 1).saturating_sub(need).div_ceil(self.step);
        let base = out.len();
        out.resize(base + frames * self.channels, 0.0);
        for (c, held) in self.held.iter_mut().enumerate() {
            for i in 0..frames {
                let w = &held[i * self.step..i * self.step + need];
                out[base + i * self.channels + c] = w.iter().zip(&self.table).map(|(&b, t)| t[b as usize]).sum();
            }
            held.drain(..frames * self.step);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Frames;

    fn wave(n: usize) -> Vec<f32> {
        (0..n).map(|i| (i as f32 * 0.03).sin() * 0.5 * (1.0 + (i as f32 * 0.0007).sin()) * 0.5).collect()
    }
    fn all(p: &Path, from: f64) -> (f64, Vec<f32>) {
        let mut f = Frames::open(p, from, 0.0).unwrap();
        let at = f.secs();
        (at, std::iter::from_fn(|| f.frame()).map(|x| x[0]).collect())
    }

    #[test]
    fn opus_seeks_to_the_exact_frame() {
        use opus_pure::{Application, OggOpusWriter, OpusEncoder, OpusHead};
        let p = std::env::temp_dir().join(format!("taoyin-{}.ogg", std::process::id()));
        let mut e = OpusEncoder::new(48000, 1, Application::Audio).unwrap();
        let mut w = OggOpusWriter::new(File::create(&p).unwrap(), OpusHead::for_encoder(&e, 48000)).unwrap();
        let mut b = vec![0u8; opus_pure::MAX_PACKET_BYTES];
        for c in wave(48000 * 9).chunks_exact(960) {
            let n = e.encode(c, 960, &mut b).unwrap();
            w.write_packet(&b[..n]).unwrap();
        }
        w.finish().unwrap();
        let (_, whole) = all(&p, 0.0);
        for from in [0.7, 4.321, 8.5] {
            let (at, part) = all(&p, from);
            let i = (at * 48000.0).round() as usize;
            assert!((at - from).abs() < 1e-3 && part.len() == whole.len() - i);
            assert!(part.iter().zip(&whole[i..]).all(|(a, b)| (a - b).abs() < 1e-3));
        }
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn dsd_becomes_sound_and_seeks() {
        // 一秒 1 kHz 的声音，用最简单的办法变成 0 和 1
        let n: usize = 2_822_400 / 8;
        let (mut a, mut b, mut last) = (0.0f64, 0.0f64, 0.0f64);
        let mut data = Vec::new();
        for i in 0..n {
            let mut byte = 0u8;
            for k in 0..8 {
                let x = 0.25 * (std::f64::consts::TAU * 1000.0 * (i * 8 + k) as f64 / 2_822_400.0).sin();
                a += x - last;
                b += a - 1.5 * last;
                last = if b >= 0.0 { 1.0 } else { -1.0 };
                byte |= u8::from(last > 0.0) << k;
            }
            data.push(byte);
        }
        data.resize(n.div_ceil(4096) * 4096, 0x69);
        let mut f = b"DSD ".to_vec();
        [28u64, 92 + data.len() as u64, 0].iter().for_each(|x| f.extend(x.to_le_bytes()));
        f.extend(b"fmt ");
        f.extend(52u64.to_le_bytes());
        [1u32, 0, 1, 1, 2_822_400, 1].iter().for_each(|x| f.extend(x.to_le_bytes()));
        f.extend((n as u64 * 8).to_le_bytes());
        [4096u32, 0].iter().for_each(|x| f.extend(x.to_le_bytes()));
        f.extend(b"data");
        f.extend((12 + data.len() as u64).to_le_bytes());
        f.extend(data);
        let p = std::env::temp_dir().join(format!("taoyin-{}.dsf", std::process::id()));
        std::fs::write(&p, f).unwrap();
        assert!((secs(&p).unwrap() - 1.0).abs() < 1e-3);
        let (_, whole) = all(&p, 0.0);
        let mid = &whole[20_000..64_100];
        let peak = mid.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((peak - 0.5).abs() < 0.02, "响度 {peak}");
        let (at, part) = all(&p, 0.4);
        let i = (at * 88200.0).round() as usize;
        assert!(part[..5000].iter().zip(&whole[i..]).all(|(a, b)| (a - b).abs() < 1e-4));
        std::fs::remove_file(p).unwrap();
    }
}
