//! 听一首歌，记下它是什么样的：快慢、响度、明暗、疏密、音色、调性，还有头尾的静音。
//! 每首只听几段，加起来一分多钟，几百毫秒算完。结果只存在本机。

use crate::{decode::Frames, spectrum::fft};
use serde::{Deserialize, Serialize};
use std::{f32::consts::PI, path::Path};

/// 算法改了就加一，旧结果会重新算
pub const VERSION: u8 = 2;
const N: usize = 2048;
const HOP: usize = 512;
const MELS: usize = 26;
pub const TIMBRE: usize = 12;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    pub v: u8,
    /// 每分钟多少拍，听不出来就是 0
    pub bpm: f32,
    /// 整体响度 LUFS
    pub lufs: f32,
    pub peak: f32,
    /// 亮不亮：频谱重心，取对数
    pub bright: f32,
    /// 疏密：每秒大约有几下起音
    pub busy: f32,
    /// 起伏：响的地方和轻的地方差多少
    pub swing: f32,
    /// 像噪声还是像乐音，0 到 1
    pub noise: f32,
    /// 0 到 11 是 C 到 B；大调还是小调
    pub key: u8,
    pub minor: bool,
    /// 音色：梅尔倒谱的平均和起伏
    pub timbre: [f32; TIMBRE],
    pub wobble: [f32; TIMBRE],
    /// 开头、结尾的静音到哪里为止，秒
    pub lead: f64,
    pub tail: f64,
}

/// `start`、`end` 是这首歌在文件里的范围，`secs` 是它有多长。
pub fn listen(path: &Path, start: f64, secs: f64) -> Option<Sound> {
    let mut ear = Ear::default();
    // 短的整首听，长的听三段
    let spans: Vec<(f64, f64)> =
        if secs < 75.0 { vec![(0.0, secs)] } else { [0.15, 0.45, 0.75].iter().map(|k| (secs * k, 22.0)).collect() };
    for (from, len) in spans {
        let mut f = Frames::open(path, start + from, start + from + len).ok()?;
        // 定位失败会从头读，那就读到哪算哪，别把整张 CD 都解一遍
        if (f.secs() - start - from).abs() > 2.0 {
            f = Frames::open(path, start, start + len).ok()?;
        }
        ear.span(&mut f, secs < 75.0);
    }
    // 响度另外量：整首均匀地取十六小段，安静的前奏、热闹的副歌都算到，和整首量出来差不到半分贝
    if secs >= 75.0 {
        for i in 0..16 {
            let at = start + secs * (i as f64 + 0.5) / 16.0 - 1.0;
            if let Some(mut f) = Frames::open(path, at, at + 2.0).ok().filter(|f| (f.secs() - at).abs() < 2.0) {
                ear.loud(&mut f);
            }
        }
    }
    let mut sound = ear.done()?;
    let floor = 10f32.powf((sound.lufs - 38.0).max(-62.0) / 20.0);
    sound.lead = quiet(path, start, start + secs.min(8.0), floor).map_or(0.0, |(first, _)| (first - start - 0.05).max(0.0));
    let from = start + (secs - 10.0).max(0.0);
    sound.tail = quiet(path, from, start + secs, floor).map_or(secs, |(_, last)| (last - start + 0.25).min(secs));
    if sound.tail < secs * 0.5 || sound.lead > secs * 0.3 {
        (sound.lead, sound.tail) = (0.0, secs);
    }
    Some(sound)
}

/// 这一段里第一处和最后一处有声音的时间。
fn quiet(path: &Path, from: f64, to: f64, floor: f32) -> Option<(f64, f64)> {
    let mut f = Frames::open(path, from, to).ok()?;
    let block = (f.rate / 100) as usize;
    let (mut first, mut last) = (None, 0.0);
    loop {
        let at = f.secs();
        let mut peak = 0.0f32;
        let mut n = 0;
        while n < block {
            let Some([l, r]) = f.frame() else { break };
            peak = peak.max(l.abs()).max(r.abs());
            n += 1;
        }
        if peak > floor {
            first.get_or_insert(at);
            last = f.secs();
        }
        if n < block {
            return first.map(|t| (t, last));
        }
    }
}

struct Ear {
    window: Vec<f32>,
    rate: f32,
    mel: Vec<[f32; 3]>,
    peak: f32,
    /// 每 100 毫秒的 K 加权能量
    blocks: Vec<f32>,
    /// 每段一条起音曲线
    onsets: Vec<Vec<f32>>,
    ceps: Vec<[f32; TIMBRE]>,
    bright: Vec<f32>,
    noise: Vec<f32>,
    chroma: [f64; 12],
}

impl Default for Ear {
    fn default() -> Self {
        Ear {
            window: (0..N).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / N as f32).cos()).collect(),
            rate: 0.0,
            mel: Vec::new(),
            peak: 0.0,
            blocks: Vec::new(),
            onsets: Vec::new(),
            ceps: Vec::new(),
            bright: Vec::new(),
            noise: Vec::new(),
            chroma: [0.0; 12],
        }
    }
}

impl Ear {
    /// 只量响度
    fn loud(&mut self, f: &mut Frames) {
        let mut k = [KWeight::new(f.rate as f32), KWeight::new(f.rate as f32)];
        let block = (f.rate / 10) as usize;
        let (mut power, mut count) = (0.0f32, 0);
        // 滤波器刚开始的十分之一秒不准，不算
        let mut warm = false;
        while let Some(x) = f.frame() {
            self.peak = self.peak.max(x[0].abs()).max(x[1].abs());
            power += k[0].run(x[0]).powi(2) + k[1].run(x[1]).powi(2);
            count += 1;
            if count == block {
                if warm {
                    self.blocks.push(power / block as f32);
                }
                (power, count, warm) = (0.0, 0, true);
            }
        }
    }

    fn span(&mut self, f: &mut Frames, level: bool) {
        // 降到 22 kHz 左右再看频谱，够用，也快一倍
        let down = (f.rate as f32 / 22_050.0).round().max(1.0) as usize;
        self.rate = f.rate as f32 / down as f32;
        let hz = self.rate / N as f32;
        self.mel = mels(hz);
        let mut k = [KWeight::new(f.rate as f32), KWeight::new(f.rate as f32)];
        let block = (f.rate / 10) as usize;
        let (mut power, mut count) = (0.0f32, 0);
        let mut mono: Vec<f32> = Vec::with_capacity(N * 2);
        let (mut re, mut im) = (vec![0.0f32; N], vec![0.0f32; N]);
        let mut before = [0.0f32; MELS];
        let mut onset = Vec::new();
        loop {
            let mut sum = 0.0;
            let mut n = 0;
            while n < down {
                let Some(x) = f.frame() else { break };
                self.peak = self.peak.max(x[0].abs()).max(x[1].abs());
                if level {
                    power += k[0].run(x[0]).powi(2) + k[1].run(x[1]).powi(2);
                    count += 1;
                    if count == block {
                        self.blocks.push(power / block as f32);
                        (power, count) = (0.0, 0);
                    }
                }
                sum += x[0] + x[1];
                n += 1;
            }
            if n < down {
                break;
            }
            mono.push(sum / (2 * down) as f32);
            if mono.len() < N + HOP {
                continue;
            }
            // 一次变换算两格：一格放实部，一格放虚部，算完按对称拆开
            for i in 0..N {
                (re[i], im[i]) = (mono[i] * self.window[i], mono[i + HOP] * self.window[i]);
            }
            mono.drain(..HOP * 2);
            fft(&mut re, &mut im);
            let mut two = [vec![0.0f32; N / 2], vec![0.0f32; N / 2]];
            two[0][0] = re[0].abs();
            two[1][0] = im[0].abs();
            for i in 1..N / 2 {
                let (a, b, c, d) = (re[i], im[i], re[N - i], im[N - i]);
                two[0][i] = 0.5 * ((a + c) * (a + c) + (b - d) * (b - d)).sqrt();
                two[1][i] = 0.5 * ((b + d) * (b + d) + (c - a) * (c - a)).sqrt();
            }
            for mags in &two {
                let bands = self.bands(mags);
                // 起音：各频段比上一格多出来的部分
                onset.push(bands.iter().zip(&before).map(|(a, b)| (a - b).max(0.0)).sum::<f32>());
                before = bands;
                // 音色和音高不用每格都看
                if onset.len() % 4 == 0 {
                    self.color(mags, &bands, hz);
                }
            }
        }
        if onset.len() > 1 {
            onset[0] = 0.0;
            self.onsets.push(onset);
        }
    }

    fn bands(&self, mags: &[f32]) -> [f32; MELS] {
        let mut out = [0.0; MELS];
        for (o, m) in out.iter_mut().zip(&self.mel) {
            let [lo, mid, hi] = *m;
            let mut sum = 0.0;
            for i in lo.ceil() as usize..=(hi as usize).min(mags.len() - 1) {
                let x = i as f32;
                let w = if x < mid { (x - lo) / (mid - lo) } else { (hi - x) / (hi - mid) };
                sum += mags[i] * w.max(0.0);
            }
            *o = (sum + 0.3).ln(); // 加一点底，录音的底噪就不算数
        }
        out
    }

    fn color(&mut self, mags: &[f32], bands: &[f32; MELS], hz: f32) {
        let total: f32 = mags.iter().sum();
        if total < 1.0 {
            return;
        }
        let center = mags.iter().enumerate().map(|(i, m)| i as f32 * m).sum::<f32>() / total * hz;
        self.bright.push(center.max(50.0).log2());
        let part = &mags[4..];
        let log = part.iter().map(|m| (m + 1e-6).ln()).sum::<f32>() / part.len() as f32;
        self.noise.push((log.exp() / (part.iter().sum::<f32>() / part.len() as f32)).clamp(0.0, 1.0));
        let mut c = [0.0; TIMBRE];
        for (n, c) in c.iter_mut().enumerate() {
            // 第 0 项只是音量，不要
            *c = bands.iter().enumerate().map(|(i, b)| b * (PI / MELS as f32 * (i as f32 + 0.5) * (n + 1) as f32).cos()).sum();
        }
        self.ceps.push(c);
        let mut frame = [0.0f64; 12];
        for i in (110.0 / hz) as usize..((2100.0 / hz) as usize).min(mags.len() - 1) {
            if mags[i] > mags[i - 1] && mags[i] >= mags[i + 1] {
                // 峰值在两点之间的位置，低音才分得清半音
                let (a, b, c) = (mags[i - 1], mags[i], mags[i + 1]);
                let shift = if a - 2.0 * b + c == 0.0 { 0.0 } else { 0.5 * (a - c) / (a - 2.0 * b + c) };
                let note = 69.0 + 12.0 * ((i as f32 + shift) * hz / 440.0).log2();
                frame[(note.round() as i32).rem_euclid(12) as usize] += b as f64;
            }
        }
        let max = frame.iter().cloned().fold(1e-9, f64::max);
        self.chroma.iter_mut().zip(frame).for_each(|(c, f)| *c += f / max);
    }

    fn done(self) -> Option<Sound> {
        if self.ceps.is_empty() {
            return None;
        }
        // 响度按 BS.1770 的门限来：先去掉静音，再去掉比平均轻 10 dB 以上的
        let db = |p: f32| -0.691 + 10.0 * p.max(1e-12).log10();
        let mean = |it: &[f32]| it.iter().sum::<f32>() / it.len().max(1) as f32;
        let four: Vec<f32> = self.blocks.windows(4).map(mean).filter(|p| db(*p) > -70.0).collect();
        let gate = db(mean(&four)) - 10.0;
        let loud: Vec<f32> = four.iter().copied().filter(|p| db(*p) > gate).collect();
        let lufs = if loud.is_empty() { -70.0 } else { db(mean(&loud)) };
        let mut levels: Vec<f32> = four.iter().map(|p| db(*p)).collect();
        levels.sort_by(f32::total_cmp);
        let at = |k: f32| levels.get((levels.len() as f32 * k) as usize).copied().unwrap_or(lufs);

        let fps = self.rate / HOP as f32;
        let (bpm, busy) = tempo(&self.onsets, fps);
        let mut timbre = [0.0; TIMBRE];
        let mut wobble = [0.0; TIMBRE];
        for i in 0..TIMBRE {
            let m = self.ceps.iter().map(|c| c[i]).sum::<f32>() / self.ceps.len() as f32;
            let v = self.ceps.iter().map(|c| (c[i] - m).powi(2)).sum::<f32>() / self.ceps.len() as f32;
            (timbre[i], wobble[i]) = (round(m), round(v.sqrt()));
        }
        let (key, minor) = key(&self.chroma);
        Some(Sound {
            v: VERSION,
            bpm: round(bpm),
            lufs: round(lufs),
            peak: round(self.peak),
            bright: round(mean(&self.bright)),
            busy: round(busy),
            swing: round(at(0.95) - at(0.1)),
            noise: round(mean(&self.noise)),
            key,
            minor,
            timbre,
            wobble,
            lead: 0.0,
            tail: 0.0,
        })
    }
}

fn round(x: f32) -> f32 {
    (x * 1000.0).round() / 1000.0
}

fn mels(hz: f32) -> Vec<[f32; 3]> {
    let mel = |f: f32| 2595.0 * (1.0 + f / 700.0).log10();
    let back = |m: f32| 700.0 * (10f32.powf(m / 2595.0) - 1.0) / hz;
    let (lo, hi) = (mel(40.0), mel(9500.0));
    let at = |i: usize| back(lo + (hi - lo) * i as f32 / (MELS + 1) as f32);
    (0..MELS).map(|i| [at(i), at(i + 1), at(i + 2)]).collect()
}

/// 每分钟几拍：起音曲线和错开若干格的自己比，最像的那个间隔就是一拍。
fn tempo(spans: &[Vec<f32>], fps: f32) -> (f32, f32) {
    let (mut hits, mut secs) = (0, 0.0f32);
    let lag = |bpm: f32| 60.0 * fps / bpm;
    let most = lag(40.0) as usize + 2;
    let mut same = vec![0.0f32; most * 6];
    for raw in spans {
        // 减掉附近的平均，只留尖峰
        let half = (fps * 0.4) as usize;
        let env: Vec<f32> = (0..raw.len())
            .map(|i| {
                let near = &raw[i.saturating_sub(half)..(i + half).min(raw.len())];
                (raw[i] - near.iter().sum::<f32>() / near.len() as f32).max(0.0)
            })
            .collect();
        let power: f32 = env.iter().map(|x| x * x).sum::<f32>() / env.len() as f32;
        if power < 0.05 {
            continue; // 平平的长音，没有起音
        }
        let line = power.sqrt() * 1.5;
        hits += (1..env.len() - 1).filter(|&i| env[i] > line && env[i] > env[i - 1] && env[i] >= env[i + 1]).count();
        secs += env.len() as f32 / fps;
        for (l, s) in same.iter_mut().enumerate().skip(1) {
            if l < env.len() {
                *s += env[l..].iter().zip(&env).map(|(a, b)| a * b).sum::<f32>() / (env.len() - l) as f32 / power;
            }
        }
    }
    let at = |x: f32| {
        let i = x as usize;
        same.get(i + 1).map_or(0.0, |b| same[i] + (b - same[i]) * x.fract())
    };
    let (mut best, mut score) = (0.0, 0.0);
    let mut bpm = 62.0;
    while bpm < 190.0 {
        let l = lag(bpm);
        // 两拍、半拍的位置也该有峰；偏好人最容易跟上的 120 左右
        let fit = at(l) + 0.5 * at(l * 2.0) + 0.25 * at(l * 0.5);
        let taste = (-0.5 * ((bpm / 118.0).log2() / 0.75).powi(2)).exp();
        if fit * taste > score {
            (best, score) = (bpm, fit * taste);
        }
        bpm += 0.5;
    }
    // 一拍才十几格，直接量会差一两下；拿八拍的间隔来校准
    let rough = best;
    let mut top = 0.0;
    for i in if rough > 0.0 { -40..=40 } else { 0..=-1 } {
        let bpm = rough * (1.0 + i as f32 * 0.001);
        let fit = at(lag(bpm) * 4.0) + at(lag(bpm) * 8.0);
        if fit > top {
            (best, top) = (bpm, fit);
        }
    }
    // 几乎没有节拍的（独奏、环境声）不硬报一个数
    let sure = score > 0.12 * spans.len() as f32;
    (if sure { best } else { 0.0 }, if secs > 0.0 { hits as f32 / secs } else { 0.0 })
}

/// 调性：十二个音的分布和大小调的典型分布比对。
fn key(chroma: &[f64; 12]) -> (u8, bool) {
    const MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let fit = |shape: &[f64; 12], root: usize| {
        let (ma, mb) = (chroma.iter().sum::<f64>() / 12.0, shape.iter().sum::<f64>() / 12.0);
        let (mut ab, mut aa, mut bb) = (0.0, 1e-9, 0.0);
        for i in 0..12 {
            let (a, b) = (chroma[(root + i) % 12] - ma, shape[i] - mb);
            ab += a * b;
            aa += a * a;
            bb += b * b;
        }
        ab / (aa * bb).sqrt()
    };
    (0..12u8)
        .flat_map(|r| [(fit(&MAJOR, r as usize), r, false), (fit(&MINOR, r as usize), r, true)])
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map_or((0, false), |(_, r, m)| (r, m))
}

/// 双二阶滤波器，均衡器也用它。
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    pub c: [f32; 5],
    z: [f32; 2],
}

impl Biquad {
    #[inline]
    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.c[0] * x + self.z[0];
        self.z[0] = self.c[1] * x - self.c[3] * y + self.z[1];
        self.z[1] = self.c[2] * x - self.c[4] * y;
        y
    }

    /// 在 `hz` 附近抬高或压低 `db`。
    pub fn peak(rate: f32, hz: f32, q: f32, db: f32) -> Biquad {
        let a = 10f32.powf(db / 40.0);
        let w = 2.0 * PI * (hz / rate).min(0.49);
        let k = w.sin() / (2.0 * q);
        Biquad::from([1.0 + k * a, -2.0 * w.cos(), 1.0 - k * a, 1.0 + k / a, -2.0 * w.cos(), 1.0 - k / a])
    }

    /// `hz` 以上（或以下）整片抬高或压低。
    pub fn shelf(rate: f32, hz: f32, db: f32, high: bool) -> Biquad {
        let a = 10f32.powf(db / 40.0);
        let w = 2.0 * PI * (hz / rate).min(0.49);
        let (c, k) = (if high { -w.cos() } else { w.cos() }, w.sin() * std::f32::consts::FRAC_1_SQRT_2 * 2.0 * a.sqrt());
        let s = if high { -1.0 } else { 1.0 };
        let (p, m) = (a + 1.0, a - 1.0);
        Biquad::from([
            a * (p - m * c + k),
            s * 2.0 * a * (m - p * c),
            a * (p - m * c - k),
            p + m * c + k,
            s * -2.0 * (m + p * c),
            p + m * c - k,
        ])
    }

    pub fn high_pass(rate: f32, hz: f32, q: f32) -> Biquad {
        let w = 2.0 * PI * hz / rate;
        let k = w.sin() / (2.0 * q);
        let c = w.cos();
        Biquad::from([(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + k, -2.0 * c, 1.0 - k])
    }

    pub fn low_pass(rate: f32, hz: f32, q: f32) -> Biquad {
        let w = 2.0 * PI * hz / rate;
        let k = w.sin() / (2.0 * q);
        let c = w.cos();
        Biquad::from([(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + k, -2.0 * c, 1.0 - k])
    }

    fn from(v: [f32; 6]) -> Biquad {
        let a0 = v[3];
        Biquad { c: [v[0] / a0, v[1] / a0, v[2] / a0, v[4] / a0, v[5] / a0], z: [0.0; 2] }
    }
}

/// 响度标准里的 K 加权：高频抬 4 dB，再切掉很低的低频。
struct KWeight(Biquad, Biquad);

impl KWeight {
    fn new(rate: f32) -> KWeight {
        KWeight(Biquad::shelf(rate, 1500.0, 4.0, true), Biquad::high_pass(rate, 38.0, 0.5))
    }
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        self.1.run(self.0.run(x))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    pub fn wav(name: &str, secs: f32, f: impl Fn(f32) -> f32) -> PathBuf {
        let rate = 44_100u32;
        let n = (secs * rate as f32) as u32;
        let path = std::env::temp_dir().join(format!("taoyin-ears-{name}.wav"));
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + n * 2).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1, 0, 1, 0]);
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend([2, 0, 16, 0]);
        b.extend(b"data");
        b.extend((n * 2).to_le_bytes());
        for i in 0..n {
            b.extend(((f(i as f32 / rate as f32) * 32767.0) as i16).to_le_bytes());
        }
        std::fs::write(&path, b).unwrap();
        path
    }

    #[test]
    fn hears_tempo() {
        for bpm in [76.0f32, 100.0, 128.0, 150.0] {
            let beat = 60.0 / bpm;
            let p = wav(&format!("bpm{bpm}"), 30.0, |t| {
                let x = t % beat;
                (2.0 * PI * 110.0 * t).sin() * 0.1 + (2.0 * PI * 900.0 * t).sin() * (-x * 40.0).exp() * 0.7
            });
            let s = listen(&p, 0.0, 30.0).unwrap();
            assert!((s.bpm - bpm).abs() < 2.0, "{bpm} 听成了 {}", s.bpm);
        }
    }

    #[test]
    fn hears_loudness_key_and_silence() {
        // 1 kHz、-20 dBFS 峰值的正弦波，双声道放是 -20 LUFS 左右
        let p = wav("loud", 20.0, |t| (2.0 * PI * 1000.0 * t).sin() * 0.1);
        let s = listen(&p, 0.0, 20.0).unwrap();
        assert!((s.lufs + 20.0).abs() < 0.8, "{}", s.lufs);
        assert!((s.peak - 0.1).abs() < 0.01);
        assert_eq!(s.bpm, 0.0);
        // A 大三和弦加上属音，前面静音 2 秒，后面静音 3 秒
        let chord = [220.0f32, 277.18, 329.63, 440.0, 659.26];
        let p = wav("key", 20.0, |t| {
            if !(2.0..17.0).contains(&t) { 0.0 } else { chord.iter().map(|f| (2.0 * PI * f * t).sin()).sum::<f32>() * 0.12 }
        });
        let s = listen(&p, 0.0, 20.0).unwrap();
        assert_eq!((s.key, s.minor), (9, false));
        assert!((s.lead - 1.95).abs() < 0.1, "{}", s.lead);
        assert!((s.tail - 17.25).abs() < 0.1, "{}", s.tail);
    }

    #[test]
    fn filters_do_what_they_say() {
        let gain = |mut b: Biquad, hz: f32| {
            let peak = (0..44_100).map(|i| b.run((2.0 * PI * hz * i as f32 / 44_100.0).sin())).skip(20_000).fold(0.0f32, f32::max);
            20.0 * peak.log10()
        };
        assert!((gain(Biquad::peak(44_100.0, 1000.0, 1.41, 6.0), 1000.0) - 6.0).abs() < 0.1);
        assert!(gain(Biquad::peak(44_100.0, 1000.0, 1.41, 6.0), 60.0).abs() < 0.2);
        assert!((gain(Biquad::shelf(44_100.0, 200.0, 6.0, false), 30.0) - 6.0).abs() < 0.3);
        assert!((gain(Biquad::shelf(44_100.0, 1500.0, 4.0, true), 9000.0) - 4.0).abs() < 0.3);
        assert!(gain(Biquad::shelf(44_100.0, 1500.0, 4.0, true), 50.0).abs() < 0.1);
    }
}
