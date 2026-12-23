//! 频谱：一块无锁的采样环形缓冲，加一个小 FFT。

use std::sync::OnceLock;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

pub const BANDS: usize = 32;
const N: usize = 2048;

/// 音频线程往里写，引擎线程往外读。读到半新半旧的数据只影响一帧画面，所以不加锁。
pub struct Tap {
    ring: Box<[AtomicU32]>,
    at: AtomicUsize,
    rate: AtomicU32,
}

impl Default for Tap {
    fn default() -> Self {
        Tap {
            ring: (0..N).map(|_| AtomicU32::new(0)).collect(),
            at: AtomicUsize::new(0),
            rate: AtomicU32::new(44_100),
        }
    }
}

impl Tap {
    pub fn push(&self, mono: f32) {
        let i = self.at.load(Relaxed);
        self.ring[i % N].store(mono.to_bits(), Relaxed);
        self.at.store(i.wrapping_add(1), Relaxed);
    }

    pub fn set_rate(&self, rate: u32) {
        self.rate.store(rate, Relaxed);
    }

    pub fn clear(&self) {
        self.ring.iter().for_each(|s| s.store(0, Relaxed));
    }
}

pub struct Spectrum {
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    level: [f32; BANDS],
}

impl Default for Spectrum {
    fn default() -> Self {
        Spectrum {
            window: (0..N).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / N as f32).cos()).collect(),
            re: vec![0.0; N],
            im: vec![0.0; N],
            level: [0.0; BANDS],
        }
    }
}

impl Spectrum {
    /// 算一帧。每个频段 0 到 255，起得快、落得慢；`secs` 是离上一帧多久，帧率变了手感不变。
    pub fn frame(&mut self, tap: &Tap, live: bool, secs: f32) -> [u8; BANDS] {
        let mut target = [0.0f32; BANDS];
        if live {
            let start = tap.at.load(Relaxed);
            for i in 0..N {
                let s = f32::from_bits(tap.ring[(start + i) % N].load(Relaxed));
                self.re[i] = s * self.window[i];
                self.im[i] = 0.0;
            }
            fft(&mut self.re, &mut self.im);
            let hz = tap.rate.load(Relaxed) as f32 / N as f32;
            for (b, out) in target.iter_mut().enumerate() {
                let mag = |i: usize| self.re[i].hypot(self.im[i]);
                let (lo, hi) = (edge(b) / hz, edge(b + 1) / hz);
                let peak = if hi - lo < 2.0 {
                    // 低音每段还不到两个频点，取两点之间的插值，相邻几根才不会一样高
                    let mid = (lo + hi) / 2.0;
                    let i = mid as usize;
                    mag(i) + (mag(i + 1) - mag(i)) * mid.fract()
                } else {
                    (lo as usize..(hi as usize).min(N / 2)).map(mag).fold(0.0, f32::max)
                };
                // 高频天然弱一些，稍微抬一点
                let db = 20.0 * (peak * 4.0 / N as f32 + 1e-6).log10() + b as f32 * 0.55;
                *out = ((db + 58.0) / 58.0).clamp(0.0, 1.0).powf(1.25);
            }
        }
        // 每个音向两侧铺开一点：独奏和人声也是连着的山形，而不是几根孤零零的柱子
        let raw = target;
        for (b, out) in target.iter_mut().enumerate() {
            for (d, k) in [(1, 0.74), (2, 0.5), (3, 0.28)] {
                let left = b.checked_sub(d).map_or(0.0, |i| raw[i]);
                let right = raw.get(b + d).copied().unwrap_or(0.0);
                *out = out.max(left.max(right) * k);
            }
        }
        let mut frame = [0; BANDS];
        for b in 0..BANDS {
            let pace = if target[b] > self.level[b] { 29.0 } else { 6.8 };
            let rate = 1.0 - (-pace * secs.min(0.2)).exp();
            self.level[b] += (target[b] - self.level[b]) * rate;
            frame[b] = (self.level[b] * 255.0) as u8;
        }
        frame
    }
}

fn edge(b: usize) -> f32 {
    45.0 * (15_000.0f32 / 45.0).powf(b as f32 / BANDS as f32)
}

/// 原地基 2 FFT，最多 8192 点。
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    // 每一级要转的角度先算好排成一列，处理器才能一次算好几个
    static TURNS: OnceLock<(Vec<f32>, Vec<f32>)> = OnceLock::new();
    let (cos, sin) = TURNS.get_or_init(|| {
        let turn = |i: usize| -std::f64::consts::PI * (i - (1 << i.ilog2())) as f64 / (1 << i.ilog2()) as f64;
        (1..8192usize).map(|i| (turn(i).cos() as f32, turn(i).sin() as f32)).unzip()
    });
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        let (cos, sin) = (&cos[half - 1..2 * half - 1], &sin[half - 1..2 * half - 1]);
        for (re, im) in re.chunks_exact_mut(half * 2).zip(im.chunks_exact_mut(half * 2)) {
            let ((r0, r1), (i0, i1)) = (re.split_at_mut(half), im.split_at_mut(half));
            for (((r0, r1), (i0, i1)), (c, s)) in r0.iter_mut().zip(r1).zip(i0.iter_mut().zip(i1)).zip(cos.iter().zip(sin)) {
                let (tr, ti) = (*r1 * c - *i1 * s, *r1 * s + *i1 * c);
                (*r1, *i1) = (*r0 - tr, *i0 - ti);
                *r0 += tr;
                *i0 += ti;
            }
        }
        half *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_lands_in_its_band() {
        for hz in [110.0f32, 440.0, 3000.0] {
            let tap = Tap::default();
            for i in 0..N {
                tap.push((2.0 * PI * hz * i as f32 / 44_100.0).sin() * 0.5);
            }
            let mut s = Spectrum::default();
            let mut f = [0; BANDS];
            for _ in 0..20 {
                f = s.frame(&tap, true, 0.033);
            }
            let top = (0..BANDS).max_by_key(|&b| f[b]).unwrap();
            assert!(edge(top) <= hz * 1.35 && edge(top + 1) >= hz / 1.35, "{hz} -> {top} {f:?}");
            for _ in 0..60 {
                f = s.frame(&tap, false, 0.033);
            }
            assert_eq!(f, [0; BANDS]);
        }
    }
}
