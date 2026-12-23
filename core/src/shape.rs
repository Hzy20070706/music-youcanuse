//! 声音的加工：均衡器、响度对齐、声场，以及变速不变调。全都没开的时候，声音原样通过。

use crate::ears::Biquad;
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicU32, Ordering::Relaxed},
    Mutex,
};

pub const EQ_BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tone {
    pub on: bool,
    /// 每个频段抬高或压低多少分贝
    pub eq: [f32; 10],
    pub preamp: f32,
    /// 声场宽窄：1 是原样，0 是单声道，2 是最宽
    pub width: f32,
    /// 左右平衡，-1 全左，1 全右
    pub balance: f32,
    /// 压低人声，跟着唱用
    pub karaoke: bool,
    /// 房间感，0 到 1
    pub room: f32,
}

impl Default for Tone {
    fn default() -> Self {
        Tone { on: false, eq: [0.0; 10], preamp: 0.0, width: 1.0, balance: 0.0, karaoke: false, room: 0.0 }
    }
}

/// 界面改了设置，音频线程过一会儿就会看到。
#[derive(Default)]
pub struct Knobs {
    version: AtomicU32,
    tone: Mutex<Tone>,
}

impl Knobs {
    pub fn set(&self, tone: &Tone) {
        let mut now = self.tone.lock().unwrap_or_else(|e| e.into_inner());
        if *now != *tone {
            *now = tone.clone();
            self.version.fetch_add(1, Relaxed);
        }
    }
}

/// 设置变了，新旧两种声音叠着换这么多秒，听不到咔嗒
const BLEND: f32 = 0.02;

pub struct Shaper {
    knobs: std::sync::Arc<Knobs>,
    rate: f32,
    /// 响度对齐要乘的倍数
    level: f32,
    seen: u32,
    until: u32,
    now: Chain,
    /// 正在换掉的那一套，和还剩几帧
    old: Option<(Chain, u32)>,
}

/// 一套加工的步骤
#[derive(Clone)]
struct Chain {
    active: bool,
    gain: [f32; 2],
    width: f32,
    bands: Vec<[Biquad; 2]>,
    /// 压人声时保住低音
    low: Option<Biquad>,
    room: Option<Room>,
}

impl Shaper {
    pub fn new(knobs: std::sync::Arc<Knobs>, rate: u32, level: f32) -> Shaper {
        let now = Chain { active: false, gain: [1.0; 2], width: 1.0, bands: Vec::new(), low: None, room: None };
        let mut s = Shaper { knobs, rate: rate as f32, level, seen: u32::MAX, until: 0, now, old: None };
        s.refresh();
        s.old = None;
        s
    }

    fn refresh(&mut self) {
        let version = self.knobs.version.load(Relaxed);
        // 上一次还没换完就等一等
        if version == self.seen || self.old.is_some() {
            return;
        }
        // 音频线程不等锁，拿不到就下一轮再看
        let knobs = self.knobs.clone();
        let Ok(tone) = knobs.tone.try_lock() else { return };
        self.seen = version;
        let on = tone.on;
        let flat = tone.eq.iter().all(|g| g.abs() < 0.05);
        let pre = if on { 10f32.powf(tone.preamp.clamp(-12.0, 12.0) / 20.0) } else { 1.0 };
        let b = if on { tone.balance.clamp(-1.0, 1.0) } else { 0.0 };
        let mut new = self.now.clone();
        new.gain = [self.level * pre * (1.0 - b).min(1.0), self.level * pre * (1.0 + b).min(1.0)];
        new.width = if on { tone.width.clamp(0.0, 2.0) } else { 1.0 };
        new.bands.clear();
        if on && !flat {
            for (i, (&hz, &db)) in EQ_BANDS.iter().zip(&tone.eq).enumerate() {
                let band = Biquad::peak(self.rate, hz, 1.41, if hz < self.rate * 0.45 { db.clamp(-15.0, 15.0) } else { 0.0 });
                // 只换系数，记忆接着用
                let mut pair = self.now.bands.get(i).copied().unwrap_or([band; 2]);
                pair.iter_mut().for_each(|p| p.c = band.c);
                new.bands.push(pair);
            }
        }
        new.low = (on && tone.karaoke).then(|| new.low.take().unwrap_or_else(|| Biquad::low_pass(self.rate, 160.0, 0.7)));
        let room = if on { tone.room.clamp(0.0, 1.0) } else { 0.0 };
        if room < 0.01 {
            new.room = None;
        } else {
            new.room.get_or_insert_with(|| Room::new(self.rate)).wet = room;
        }
        new.active = new.gain != [1.0, 1.0] || new.width != 1.0 || !new.bands.is_empty() || new.low.is_some() || new.room.is_some();
        self.old = Some((std::mem::replace(&mut self.now, new), (self.rate * BLEND) as u32));
    }

    #[inline]
    pub fn run(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.until += 1;
        if self.until >= 512 {
            self.until = 0;
            self.refresh();
        }
        let y = self.now.run(x);
        let Some((old, left)) = &mut self.old else { return y };
        let k = *left as f32 / (self.rate * BLEND);
        let o = old.run(x);
        *left -= 1;
        if *left == 0 {
            self.old = None;
        }
        [y[0] + (o[0] - y[0]) * k, y[1] + (o[1] - y[1]) * k]
    }
}

impl Chain {
    #[inline]
    fn run(&mut self, mut x: [f32; 2]) -> [f32; 2] {
        if !self.active {
            return x;
        }
        for pair in &mut self.bands {
            x = [pair[0].run(x[0]), pair[1].run(x[1])];
        }
        if let Some(low) = &mut self.low {
            // 人声大多在正中间，左右相减就没了；低音也在中间，单独留下
            let mid = low.run((x[0] + x[1]) * 0.5);
            let side = (x[0] - x[1]) * 0.7;
            x = [mid + side, mid - side];
        }
        if self.width != 1.0 {
            let (m, s) = ((x[0] + x[1]) * 0.5, (x[0] - x[1]) * 0.5 * self.width);
            x = [m + s, m - s];
        }
        if let Some(room) = &mut self.room {
            x = room.run(x);
        }
        [x[0] * self.gain[0], x[1] * self.gain[1]]
    }
}

/// 提前看多少帧
pub const AHEAD: usize = 64;
/// 最响到这里
const TOP: f32 = 0.985;

/// 送去声卡前的最后一道：快要超过满幅时，提前一点点把整体音量轻轻带下来，过后再慢慢放回去。
/// 不超的时候一个数都不改。
pub struct Limiter {
    line: [[f32; 2]; AHEAD],
    gains: [f32; AHEAD],
    at: usize,
    gain: f32,
    hold: u32,
    /// 按住多久再放回，和每帧放回多少
    keep: u32,
    back: f32,
    /// 还有几帧要管，0 就是原样通过
    busy: u32,
}

impl Limiter {
    pub fn new(rate: u32) -> Limiter {
        Limiter {
            line: [[0.0; 2]; AHEAD],
            gains: [1.0; AHEAD],
            at: 0,
            gain: 1.0,
            hold: 0,
            // 12 毫秒够低音走完半个来回，音量不会跟着低音抖
            keep: rate * 12 / 1000 + AHEAD as u32,
            back: 1.0 / (rate as f32 * 0.09),
            busy: 0,
        }
    }

    /// 进去一帧，出来的是 `AHEAD` 帧以前的那一帧。
    #[inline]
    pub fn run(&mut self, x: [f32; 2]) -> [f32; 2] {
        let out = std::mem::replace(&mut self.line[self.at], x);
        let peak = x[0].abs().max(x[1].abs());
        if peak <= TOP && self.busy == 0 {
            self.at = (self.at + 1) % AHEAD;
            return out;
        }
        let need = TOP / peak.max(TOP);
        if need <= self.gain {
            (self.gain, self.hold) = (need, self.keep);
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            // 末尾那一点零头，保证真能回到 1
            self.gain = (self.gain + (1.0 - self.gain) * self.back + 1e-6).min(need);
        }
        self.gains[self.at] = self.gain;
        self.at = (self.at + 1) % AHEAD;
        self.busy = if self.gain < 1.0 { AHEAD as u32 } else { self.busy.saturating_sub(1) };
        // 取这一小段的平均，音量是斜着下来的
        let g = self.gains.iter().sum::<f32>() / AHEAD as f32;
        [(out[0] * g).clamp(-1.0, 1.0), (out[1] * g).clamp(-1.0, 1.0)]
    }
}

/// 小房间的混响：四条梳状滤波加两级全通。
#[derive(Clone)]
struct Room {
    comb: Vec<(Vec<f32>, usize, f32)>,
    pass: Vec<(Vec<f32>, usize)>,
    wet: f32,
}

impl Room {
    fn new(rate: f32) -> Room {
        let line = |ms: f32| (vec![0.0; (rate * ms / 1000.0) as usize], 0);
        Room {
            comb: [29.7, 37.1, 41.1, 43.7, 30.9, 38.3, 42.3, 44.9].iter().map(|ms| (line(*ms).0, 0, 0.0)).collect(),
            pass: [5.0, 1.7, 5.3, 1.9].iter().map(|ms| line(*ms)).collect(),
            wet: 0.0,
        }
    }

    #[inline]
    fn run(&mut self, x: [f32; 2]) -> [f32; 2] {
        let feed = (x[0] + x[1]) * 0.12;
        let mut out = [0.0; 2];
        for side in 0..2 {
            let mut sum = 0.0;
            for (buf, at, damp) in &mut self.comb[side * 4..side * 4 + 4] {
                let y = buf[*at];
                *damp += (y - *damp) * 0.6;
                buf[*at] = feed + *damp * 0.78;
                *at = (*at + 1) % buf.len();
                sum += y;
            }
            for (buf, at) in &mut self.pass[side * 2..side * 2 + 2] {
                let y = buf[*at];
                buf[*at] = sum + y * 0.5;
                *at = (*at + 1) % buf.len();
                sum = y - sum * 0.5;
            }
            out[side] = x[side] * (1.0 - self.wet * 0.25) + sum * self.wet;
        }
        out
    }
}

/// 变速不变调：把声音切成重叠的小段，按新的步子重新铺开，每段都挪到和上一段接得最顺的位置。
pub struct Stretch<S> {
    pub inner: S,
    speed: f64,
    hop: usize,
    seek: usize,
    fade: Vec<f32>,
    /// 读进来的声音，从 `base` 帧开始
    buf: Vec<[f32; 2]>,
    base: usize,
    /// 下一段理想的起点
    ideal: f64,
    /// 上一段后半截，等着和下一段叠起来
    tail: Vec<[f32; 2]>,
    out: Vec<[f32; 2]>,
    at: usize,
    ended: bool,
}

impl<S: Iterator<Item = [f32; 2]>> Stretch<S> {
    pub fn new(inner: S, rate: u32, speed: f64) -> Self {
        let hop = (rate as f32 * 0.026) as usize;
        Stretch {
            inner,
            speed,
            hop,
            seek: (rate as f32 * 0.009) as usize,
            fade: (0..hop).map(|i| 0.5 - 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / hop as f32).cos()).collect(),
            buf: Vec::new(),
            base: 0,
            ideal: 0.0,
            tail: Vec::new(),
            out: Vec::new(),
            at: 0,
            ended: false,
        }
    }

    fn need(&mut self, to: usize) -> bool {
        while self.base + self.buf.len() < to && !self.ended {
            match self.inner.next() {
                Some(f) => self.buf.push(f),
                None => self.ended = true,
            }
        }
        self.base + self.buf.len() >= to
    }

    fn grain(&mut self) -> bool {
        let hop = self.hop;
        let ideal = self.ideal as usize;
        if !self.need(ideal + hop * 2 + self.seek) && self.base + self.buf.len() < ideal + hop * 2 {
            // 剩下不到一段，把尾巴放完
            self.out = std::mem::take(&mut self.tail);
            self.at = 0;
            return !self.out.is_empty();
        }
        let mut best = ideal;
        if !self.tail.is_empty() {
            let lo = ideal.saturating_sub(self.seek).max(self.base);
            let hi = (ideal + self.seek).min(self.base + self.buf.len() - hop * 2);
            let fit = |at: usize, step: usize| {
                let part = &self.buf[at - self.base..at - self.base + hop];
                let (mut ab, mut bb) = (0.0f32, 1e-6f32);
                for i in (0..hop).step_by(step) {
                    let (a, b) = (self.tail[i][0] + self.tail[i][1], part[i][0] + part[i][1]);
                    ab += a * b;
                    bb += b * b;
                }
                ab / bb.sqrt()
            };
            // 先粗找，再在附近细找
            let mut top = f32::MIN;
            for at in (lo..=hi).step_by(8) {
                let f = fit(at, 8);
                if f > top {
                    (top, best) = (f, at);
                }
            }
            let near = best;
            top = f32::MIN;
            for at in near.saturating_sub(7).max(lo)..=(near + 7).min(hi) {
                let f = fit(at, 3);
                if f > top {
                    (top, best) = (f, at);
                }
            }
        }
        let i = best - self.base;
        self.out.clear();
        for n in 0..hop {
            let new = self.buf[i + n];
            self.out.push(match self.tail.get(n) {
                Some(old) => {
                    let k = self.fade[n];
                    [old[0] * (1.0 - k) + new[0] * k, old[1] * (1.0 - k) + new[1] * k]
                }
                None => new,
            });
        }
        self.tail.clear();
        self.tail.extend_from_slice(&self.buf[i + hop..i + hop * 2]);
        self.at = 0;
        self.ideal += hop as f64 * self.speed;
        let keep = (self.ideal as usize).saturating_sub(self.seek);
        if keep > self.base + 8192 {
            self.buf.drain(..keep - self.base);
            self.base = keep;
        }
        true
    }
}

impl<S: Iterator<Item = [f32; 2]>> Iterator for Stretch<S> {
    type Item = [f32; 2];
    #[inline]
    fn next(&mut self) -> Option<[f32; 2]> {
        if self.at >= self.out.len() && !self.grain() {
            return None;
        }
        self.at += 1;
        Some(self.out[self.at - 1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{f32::consts::PI, sync::Arc};

    fn tone(n: usize) -> impl Iterator<Item = [f32; 2]> {
        (0..n).map(|i| [(2.0 * PI * 440.0 * i as f32 / 44_100.0).sin() * 0.5; 2])
    }
    /// 数过零点，得到音高
    fn pitch(x: &[[f32; 2]]) -> f32 {
        let n = x.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count();
        n as f32 * 44_100.0 / x.len() as f32
    }

    #[test]
    fn stretch_changes_length_not_pitch() {
        for speed in [0.5, 0.8, 1.25, 2.0] {
            let out: Vec<_> = Stretch::new(tone(44_100 * 4), 44_100, speed).collect();
            let want = 44_100.0 * 4.0 / speed;
            assert!((out.len() as f64 / want - 1.0).abs() < 0.03, "{speed}: {} / {want}", out.len());
            assert!((pitch(&out) - 440.0).abs() < 6.0, "{speed}: {}", pitch(&out));
            let jump = out.windows(2).map(|w| (w[0][0] - w[1][0]).abs()).fold(0.0, f32::max);
            assert!(jump < 0.08, "接缝有咔嗒声 {jump}");
        }
    }

    #[test]
    fn shaper_is_transparent_when_off_and_never_clips() {
        let knobs = Arc::new(Knobs::default());
        let mut s = Shaper::new(knobs.clone(), 44_100, 1.0);
        assert!(tone(2000).all(|x| s.run(x) == x));
        knobs.set(&Tone { on: true, eq: [12.0; 10], preamp: 12.0, ..Tone::default() });
        let mut l = Limiter::new(44_100);
        let out: Vec<f32> = tone(44_100).map(|x| l.run(s.run(x))[0]).collect();
        let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.95 && peak <= 1.0, "{peak}");
        // 压下来以后还是正弦波，没有削平：最高处附近的点不会挤在一起
        let near = out[22_050..].iter().filter(|x| x.abs() > 0.95 * TOP).count() as f32 / 22_050.0;
        assert!((near - 0.202).abs() < 0.02, "{near}");
        // 居中的声音被压掉，偏一边的还在
        knobs.set(&Tone { on: true, karaoke: true, ..Tone::default() });
        let mut s = Shaper::new(knobs.clone(), 44_100, 1.0);
        let mid = tone(44_100).map(|x| s.run(x)[0].abs()).skip(20_000).fold(0.0, f32::max);
        let left = tone(44_100).map(|x| s.run([x[0], 0.0])[0].abs()).skip(20_000).fold(0.0, f32::max);
        assert!(mid < 0.08 && left > 0.25, "{mid} {left}");
    }

    #[test]
    fn limiter_leaves_quiet_music_alone() {
        let mut l = Limiter::new(44_100);
        let x: Vec<_> = tone(5000).collect();
        let y: Vec<_> = x.iter().map(|x| l.run(*x)).collect();
        assert!(y[AHEAD..].iter().zip(&x).all(|(a, b)| a == b));
        // 突然来一下大的：管住，然后回到原样
        l.run([3.0, -3.0]);
        let after: Vec<_> = tone(44_100 * 3).map(|x| l.run(x)).collect();
        assert!(after.iter().all(|x| x[0].abs() <= 1.0 && x[1].abs() <= 1.0));
        assert_eq!(after[after.len() - 1], tone(44_100 * 3).nth(44_100 * 3 - 1 - AHEAD).unwrap());
    }

    #[test]
    fn changing_the_sound_never_clicks() {
        let knobs = Arc::new(Knobs::default());
        let mut s = Shaper::new(knobs.clone(), 44_100, 1.0);
        let ways = [
            Tone { on: true, eq: [12.0; 10], ..Tone::default() },
            Tone::default(),
            Tone { on: true, karaoke: true, ..Tone::default() },
            Tone { on: true, balance: -1.0, ..Tone::default() },
            Tone { on: true, room: 1.0, ..Tone::default() },
            Tone { on: true, preamp: 12.0, ..Tone::default() },
        ];
        // 低音里的断口最明显，用 60 Hz
        let mut last = [0.0f32; 2];
        for i in 0..44_100 * 2 {
            if i % 7350 == 3000 {
                knobs.set(&ways[i / 7350 % ways.len()]);
            }
            let x = (2.0 * PI * 60.0 * i as f32 / 44_100.0).sin() * 0.1;
            let y = s.run([x, x * 0.6]);
            assert!((y[0] - last[0]).abs() < 0.012, "第 {i} 帧跳了 {}", (y[0] - last[0]).abs());
            last = y;
        }
    }
}
