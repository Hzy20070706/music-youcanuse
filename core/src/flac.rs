//! 写 FLAC。边算边写，录音多长都只占几百 KB 内存。
//! 每 4096 个采样一块：先用前面的采样猜后面的，再只记猜错了多少。

use md5::{Digest, Md5};
use std::io::{self, Seek, SeekFrom, Write};

const BLOCK: usize = 4096;
/// 最多用前几个采样来猜
const ORDER: usize = 10;
/// 猜法里每个系数记几位
const PRECISION: u32 = 14;

pub struct Writer<W: Write + Seek> {
    out: W,
    channels: usize,
    bits: u32,
    rate: u32,
    held: Vec<i32>,
    frames: u64,
    total: u64,
    small: usize,
    large: usize,
    window: Vec<f64>,
    /// FLAC 要求在开头记下原始声音的 MD5，别的软件用它检查文件有没有坏
    sum: Md5,
}

impl<W: Write + Seek> Writer<W> {
    /// 只收单声道和立体声
    pub fn new(mut out: W, channels: usize, bits: u32, rate: u32) -> io::Result<Self> {
        out.write_all(b"fLaC\x80\0\0\x22")?;
        out.write_all(&[0; 34])?;
        // 猜的时候中间的采样算得重，两头轻
        let window = (0..BLOCK).map(|i| 1.0 - ((2 * i + 1) as f64 / BLOCK as f64 - 1.0).powi(4)).collect();
        Ok(Writer { out, channels, bits, rate, held: Vec::new(), frames: 0, total: 0, small: usize::MAX, large: 0, window, sum: Md5::new() })
    }

    /// 左右声道交错的采样
    pub fn write(&mut self, x: &[i32]) -> io::Result<()> {
        self.held.extend_from_slice(x);
        let one = BLOCK * self.channels;
        let mut held = std::mem::take(&mut self.held);
        let whole = held.len() / one * one;
        held[..whole].chunks(one).try_for_each(|b| self.block(b))?;
        held.drain(..whole);
        self.held = held;
        Ok(())
    }

    /// 写完最后一块，再回头补上开头的总长。返回一共多少个采样（每个声道）。
    pub fn finish(mut self) -> io::Result<u64> {
        let held = std::mem::take(&mut self.held);
        if !held.is_empty() {
            self.block(&held)?;
        }
        let mut b = Bits::default();
        b.put(BLOCK as u64, 16);
        b.put(BLOCK as u64, 16);
        b.put(if self.frames > 0 { self.small as u64 } else { 0 }, 24);
        b.put(self.large as u64, 24);
        b.put(self.rate as u64, 20);
        b.put(self.channels as u64 - 1, 3);
        b.put(self.bits as u64 - 1, 5);
        b.put(self.total, 36);
        b.bytes.extend(self.sum.finalize());
        self.out.seek(SeekFrom::Start(8))?;
        self.out.write_all(&b.bytes)?;
        self.out.flush()?;
        Ok(self.total)
    }

    fn block(&mut self, x: &[i32]) -> io::Result<()> {
        let n = x.len() / self.channels;
        let each = self.bits as usize / 8;
        let raw: Vec<u8> = x.iter().flat_map(|s| s.to_le_bytes().into_iter().take(each)).collect();
        self.sum.update(&raw);
        // 两个声道多半很像，记“中间”和“差别”常常更省，四种记法挑最短的
        let way = |v: Vec<i32>, bits: u32| Channel::new(v, bits, &self.window);
        let (code, picked) = if self.channels == 1 {
            (0, vec![way(x.to_vec(), self.bits)])
        } else {
            let left: Vec<i32> = x.iter().step_by(2).copied().collect();
            let right: Vec<i32> = x.iter().skip(1).step_by(2).copied().collect();
            let mid = left.iter().zip(&right).map(|(l, r)| (l + r) >> 1).collect();
            let side = left.iter().zip(&right).map(|(l, r)| l - r).collect();
            let (l, r) = (way(left, self.bits), way(right, self.bits));
            let (m, s) = (way(mid, self.bits), way(side, self.bits + 1));
            let costs = [l.cost + r.cost, l.cost + s.cost, s.cost + r.cost, m.cost + s.cost];
            match (0..4).min_by_key(|&i| costs[i]).unwrap_or(0) {
                0 => (1, vec![l, r]),
                1 => (8, vec![l, s]),
                2 => (9, vec![s, r]),
                _ => (10, vec![m, s]),
            }
        };
        let mut b = Bits::default();
        b.put(0xfff8, 16);
        b.put(if n == BLOCK { 12 } else { 7 }, 4);
        b.put(match self.rate { 88200 => 1, 176_400 => 2, 192_000 => 3, 8000 => 4, 16000 => 5, 22050 => 6, 24000 => 7, 32000 => 8, 44100 => 9, 48000 => 10, 96000 => 11, _ => 0 }, 4);
        b.put(code, 4);
        b.put(match self.bits { 16 => 4, 24 => 6, _ => 0 }, 3);
        b.put(0, 1);
        b.number(self.frames);
        if n != BLOCK {
            b.put(n as u64 - 1, 16);
        }
        b.put(b.bytes.iter().fold(0u8, |c, x| (0..8).fold(c ^ x, |c, _| if c & 0x80 != 0 { c << 1 ^ 7 } else { c << 1 })) as u64, 8);
        picked.iter().for_each(|c| c.write(&mut b));
        b.pad();
        let crc = b.bytes.iter().fold(0u16, |c, x| c << 8 ^ CRC[((c >> 8) as u8 ^ x) as usize]);
        b.bytes.extend(crc.to_be_bytes());
        self.out.write_all(&b.bytes)?;
        self.small = self.small.min(b.bytes.len());
        self.large = self.large.max(b.bytes.len());
        self.frames += 1;
        self.total += n as u64;
        Ok(())
    }
}

/// 一个声道的一块，已经挑好了最省的记法
struct Channel {
    x: Vec<i32>,
    bits: u32,
    how: How,
    cost: u64,
}

enum How {
    /// 从头到尾一个数
    Same,
    /// 猜不出规律，原样记
    Plain,
    /// 固定的几种猜法之一
    Fixed(Rest),
    /// 按这一块算出来的猜法
    Fitted(Rest, Vec<i32>, u32),
}

impl Channel {
    fn new(x: Vec<i32>, bits: u32, window: &[f64]) -> Channel {
        if x.iter().all(|s| *s == x[0]) {
            return Channel { x, bits, how: How::Same, cost: 8 + bits as u64 };
        }
        let mut best = Channel { cost: 8 + bits as u64 * x.len() as u64, x, bits, how: How::Plain };
        let x = &best.x;
        // 一阶差、二阶差……哪一阶的数最小就用哪一阶
        let mut d: Vec<i64> = x.iter().map(|s| *s as i64).collect();
        let mut fixed: Option<(u64, usize, Vec<i64>)> = None;
        for o in 0..=4.min(x.len() - 1) {
            if o > 0 {
                for i in (o..d.len()).rev() {
                    d[i] -= d[i - 1];
                }
            }
            let size = d[o..].iter().map(|v| v.unsigned_abs()).sum();
            if fixed.as_ref().is_none_or(|f| size < f.0) {
                fixed = Some((size, o, d[o..].to_vec()));
            }
        }
        let mut found = None;
        if let Some(r) = fixed.and_then(|(_, o, d)| Rest::new(o, d)) {
            let cost = 8 + o_bits(r.order, bits) + r.cost;
            if cost < best.cost {
                found = Some((cost, How::Fixed(r)));
            }
        }
        if let Some((c, shift)) = fit(x, window) {
            let o = c.len();
            let d = (o..x.len())
                .map(|i| x[i] as i64 - (c.iter().zip(x[i - o..i].iter().rev()).map(|(c, s)| *c as i64 * *s as i64).sum::<i64>() >> shift))
                .collect();
            if let Some(r) = Rest::new(o, d) {
                let cost = 8 + o_bits(o, bits) + 9 + (o as u64 * PRECISION as u64) + r.cost;
                if cost < found.as_ref().map_or(best.cost, |f| f.0) {
                    found = Some((cost, How::Fitted(r, c, shift)));
                }
            }
        }
        if let Some((cost, how)) = found {
            (best.cost, best.how) = (cost, how);
        }
        best
    }

    fn write(&self, b: &mut Bits) {
        let raw = |b: &mut Bits, n: usize| self.x[..n].iter().for_each(|s| b.signed(*s as i64, self.bits));
        match &self.how {
            How::Same => {
                b.put(0, 8);
                raw(b, 1);
            }
            How::Plain => {
                b.put(1 << 1, 8);
                raw(b, self.x.len());
            }
            How::Fixed(r) => {
                b.put((8 | r.order as u64) << 1, 8);
                raw(b, r.order);
                r.write(b);
            }
            How::Fitted(r, c, shift) => {
                b.put((32 | (r.order as u64 - 1)) << 1, 8);
                raw(b, r.order);
                b.put(PRECISION as u64 - 1, 4);
                b.put(*shift as u64, 5);
                c.iter().for_each(|c| b.signed(*c as i64, PRECISION));
                r.write(b);
            }
        }
    }
}

fn o_bits(order: usize, bits: u32) -> u64 {
    order as u64 * bits as u64
}

/// 猜错的数。分成几段，每段按自己的大小选记法。
struct Rest {
    order: usize,
    d: Vec<u32>,
    /// 分成 2 的几次方段
    split: u32,
    ks: Vec<u32>,
    cost: u64,
}

impl Rest {
    /// 猜错得太离谱、装不进 32 位的，这种猜法不能用
    fn new(order: usize, d: Vec<i64>) -> Option<Rest> {
        // 正负交错排成 0 1 2 3……，小的数记得短
        let d: Vec<u32> = d.into_iter().map(|v| if v.unsigned_abs() < 1 << 30 { Some((v << 1 ^ v >> 63) as u32) } else { None }).collect::<Option<_>>()?;
        let n = d.len() + order;
        let most = (0..=6).take_while(|s| n.is_multiple_of(1 << s) && n >> s > order.max(16)).last().unwrap_or(0);
        // 最细的分法先求和，粗的两两合并就有了
        let mut sums: Vec<(u64, u64)> = parts(order, n, most).map(|r| (d[r.clone()].iter().map(|v| *v as u64).sum(), r.len() as u64)).collect();
        let mut best: Option<(u64, u32, Vec<u32>)> = None;
        for split in (0..=most).rev() {
            let (mut cost, mut ks) = (6, Vec::with_capacity(sums.len()));
            for &(sum, len) in &sums {
                let near = (sum / len.max(1)).max(1).ilog2();
                let price = |k: u32| len * (k as u64 + 1) + (sum - (sum / 2).min(len * ((1 << k) - 1) / 2) >> k);
                let k = (near.saturating_sub(1)..=(near + 1).min(30)).min_by_key(|k| price(*k)).unwrap_or(0);
                cost += price(k) + 4;
                ks.push(k);
            }
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, split, ks));
            }
            sums = sums.chunks(2).map(|c| c.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))).collect();
        }
        let (_, split, ks) = best?;
        // 选好以后再算一遍准的
        let wide = ks.iter().any(|k| *k > 14);
        let cost = 6 + parts(order, n, split).zip(&ks).map(|(r, k)| if wide { 5 } else { 4 } + d[r].iter().map(|v| (v >> k) as u64 + 1 + *k as u64).sum::<u64>()).sum::<u64>();
        Some(Rest { order, d, split, ks, cost })
    }

    fn write(&self, b: &mut Bits) {
        // 声音很满的 24 位录音，要用能记更大数的那种
        let wide = self.ks.iter().any(|k| *k > 14);
        b.put(wide as u64, 2);
        b.put(self.split as u64, 4);
        for (r, &k) in parts(self.order, self.d.len() + self.order, self.split).zip(&self.ks) {
            b.put(k as u64, if wide { 5 } else { 4 });
            for v in &self.d[r] {
                b.zeros(v >> k);
                b.put(1 << k | (v & ((1u32 << k) - 1)) as u64, k + 1);
            }
        }
    }
}

/// 每一段在数组里的范围。开头 order 个是原样记的，不在里面。
fn parts(order: usize, n: usize, split: u32) -> impl Iterator<Item = std::ops::Range<usize>> {
    let one = n >> split;
    (0..1usize << split).map(move |i| (i * one).max(order) - order..(i + 1) * one - order)
}

/// 照这一块的声音算出最合适的猜法：系数和右移几位。
fn fit(x: &[i32], window: &[f64]) -> Option<(Vec<i32>, u32)> {
    if x.len() < 64 {
        return None;
    }
    let step = window.len() as f64 / x.len() as f64;
    let w: Vec<f64> = x.iter().enumerate().map(|(i, s)| *s as f64 * window[(i as f64 * step) as usize]).collect();
    let r: Vec<f64> = (0..=ORDER).map(|lag| w[lag..].iter().zip(&w).map(|(a, b)| a * b).sum()).collect();
    if r[0] <= 0.0 {
        return None;
    }
    let (mut a, mut err) = (Vec::<f64>::new(), r[0]);
    let mut best = (f64::MAX, Vec::new());
    for o in 0..ORDER {
        let k = (r[o + 1] - a.iter().enumerate().map(|(j, c)| c * r[o - j]).sum::<f64>()) / err;
        let old = a.clone();
        a.iter_mut().enumerate().for_each(|(j, c)| *c -= k * old[o - 1 - j]);
        a.push(k);
        err *= 1.0 - k * k;
        if err.is_nan() || err <= 0.0 {
            break;
        }
        // 每多一个系数要多记几十位，值得才加
        let bits = 0.5 * (err / x.len() as f64).max(0.1).log2() * x.len() as f64 + (o + 1) as f64 * (PRECISION + 20) as f64;
        if bits < best.0 {
            best = (bits, a.clone());
        }
    }
    let a = best.1;
    let top = a.iter().fold(0.0f64, |m, c| m.max(c.abs()));
    if top == 0.0 || !top.is_finite() {
        return None;
    }
    let shift = (PRECISION as i32 - 2 - top.log2().floor() as i32).clamp(0, 15) as u32;
    let most = (1 << (PRECISION - 1)) - 1;
    // 取整剩下的零头带到下一个系数里
    let mut left = 0.0;
    let c = a
        .iter()
        .map(|c| {
            let want = c * (1u32 << shift) as f64 + left;
            let q = (want.round() as i32).clamp(-most, most);
            left = want - q as f64;
            q
        })
        .collect();
    Some((c, shift))
}

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    held: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u64, n: u32) {
        if n > 32 {
            self.put(v >> 32, n - 32);
            return self.put(v & 0xffff_ffff, 32);
        }
        self.held = self.held << n | v;
        self.n += n;
        while self.n >= 8 {
            self.n -= 8;
            self.bytes.push((self.held >> self.n) as u8);
        }
    }

    fn signed(&mut self, v: i64, n: u32) {
        self.put(v as u64 & ((1 << n) - 1), n);
    }

    fn zeros(&mut self, mut n: u32) {
        while n > 24 {
            self.put(0, 24);
            n -= 24;
        }
        self.put(0, n);
    }

    fn pad(&mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }

    /// 第几块，写法和 UTF-8 一样，数越大越长
    fn number(&mut self, v: u64) {
        if v < 0x80 {
            return self.put(v, 8);
        }
        let more = (1..=6).find(|m| v < 1 << (6 * m + 6 - m)).unwrap_or(6);
        self.put((0xff00u64 >> (more + 1)) & 0xff | v >> (6 * more), 8);
        (0..more).rev().for_each(|i| self.put(0x80 | (v >> (6 * i) & 0x3f), 8));
    }
}

const CRC: [u16; 256] = {
    let mut t = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = (i as u16) << 8;
        let mut k = 0;
        while k < 8 {
            c = if c & 0x8000 != 0 { c << 1 ^ 0x8005 } else { c << 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_look_like_utf8() {
        for v in [0x7f, 0x80, 0x7ff, 0x800, 0xffff, 0x10000, 0x10ffff] {
            let mut b = Bits::default();
            b.number(v);
            assert_eq!(b.bytes, char::from_u32(v as u32).unwrap().to_string().as_bytes());
        }
    }
}
