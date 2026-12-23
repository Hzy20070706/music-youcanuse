//! 带限重采样：声卡一直开在它自己的采样率，歌曲在这里转换。
//! 这样换歌时不用重开声卡，也不会改动系统里其他程序正在用的采样率。

use std::f64::consts::PI;

const PHASES: usize = 512;
/// 单侧过零点个数，越多过渡带越窄
const ZEROS: f64 = 24.0;

pub struct Resampler<S> {
    pub inner: S,
    channels: usize,
    step: f64,
    frac: f64,
    taps: usize,
    /// (PHASES + 1) 组系数，两组之间线性插值
    table: Vec<f32>,
    /// 交错存放的输入，从 `start` 帧开始有效
    buf: Vec<f32>,
    start: usize,
    ended: bool,
    row: Vec<f32>,
    out: Vec<f32>,
    at: usize,
}

impl<S: Iterator<Item = f32>> Resampler<S> {
    pub fn new(inner: S, channels: u16, from: u32, to: u32) -> Self {
        let channels = channels as usize;
        let step = from as f64 / to as f64;
        // 降采样时把截止频率压到新的奈奎斯特以下，防止混叠
        let cut = (1.0 / step).min(1.0) * 0.96;
        let half = ((ZEROS / cut).ceil().min(256.0) as usize).next_multiple_of(4);
        let taps = half * 2;
        let mut table = Vec::with_capacity(if step == 1.0 { 0 } else { (PHASES + 1) * taps });
        if step != 1.0 {
            for p in 0..=PHASES {
                let row = table.len();
                let shift = p as f64 / PHASES as f64;
                for t in 0..taps {
                    let x = t as f64 - (half as f64 - 1.0) - shift;
                    table.push((cut * sinc(cut * x) * kaiser(x / half as f64)) as f32);
                }
                // 每组系数之和归一，直流增益严格为 1
                let sum: f32 = table[row..].iter().sum();
                table[row..].iter_mut().for_each(|c| *c /= sum);
            }
        }
        Resampler {
            inner,
            channels,
            step,
            frac: 0.0,
            taps,
            table,
            buf: vec![0.0; (half - 1) * channels],
            start: 0,
            ended: false,
            row: vec![0.0; taps],
            out: vec![0.0; channels],
            at: channels,
        }
    }

    /// 备好下一帧需要的输入；没有更多输入时返回 false。
    fn fill(&mut self) -> bool {
        let need = (self.start + self.taps) * self.channels;
        if self.start > 4096 {
            self.buf.drain(..self.start * self.channels);
            self.start = 0;
            return self.fill();
        }
        while self.buf.len() < need {
            if self.ended {
                return false;
            }
            match self.inner.next() {
                Some(s) => self.buf.push(s),
                None => {
                    self.ended = true;
                    // 补半个窗口的静音，把最后几帧也送完
                    let whole = self.buf.len() / self.channels * self.channels;
                    self.buf.truncate(whole);
                    self.buf.resize(whole + self.taps / 2 * self.channels, 0.0);
                }
            }
        }
        true
    }
}

impl<S: Iterator<Item = f32>> Iterator for Resampler<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if self.step == 1.0 {
            return self.inner.next();
        }
        if self.at == self.channels {
            if !self.fill() {
                return None;
            }
            let p = self.frac * PHASES as f64;
            let (i, mix) = (p as usize, p.fract() as f32);
            let a = &self.table[i * self.taps..(i + 1) * self.taps];
            let b = &self.table[(i + 1) * self.taps..(i + 2) * self.taps];
            let input = &self.buf[self.start * self.channels..(self.start + self.taps) * self.channels];
            for ((c, a), b) in self.row.iter_mut().zip(a).zip(b) {
                *c = a + (b - a) * mix;
            }
            if self.channels == 2 {
                // 立体声走这条：四帧一组累加，编译器能用上向量指令
                let mut sum = [0.0f32; 8];
                for (frames, c) in input.chunks_exact(8).zip(self.row.chunks_exact(4)) {
                    for k in 0..4 {
                        sum[2 * k] += frames[2 * k] * c[k];
                        sum[2 * k + 1] += frames[2 * k + 1] * c[k];
                    }
                }
                self.out[0] = sum[0] + sum[2] + sum[4] + sum[6];
                self.out[1] = sum[1] + sum[3] + sum[5] + sum[7];
            } else {
                self.out.iter_mut().for_each(|o| *o = 0.0);
                for (frame, c) in input.chunks_exact(self.channels).zip(&self.row) {
                    for (o, s) in self.out.iter_mut().zip(frame) {
                        *o += s * c;
                    }
                }
            }
            self.frac += self.step;
            let whole = self.frac as usize;
            self.frac -= whole as f64;
            self.start += whole;
            self.at = 0;
        }
        self.at += 1;
        Some(self.out[self.at - 1])
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) }
}

/// Kaiser 窗，β = 10，旁瓣约 -100 dB
fn kaiser(x: f64) -> f64 {
    if x.abs() >= 1.0 {
        return 0.0;
    }
    let bessel = |v: f64| {
        let (mut sum, mut term) = (1.0, 1.0);
        for k in 1..40 {
            term *= (v / (2.0 * k as f64)).powi(2);
            sum += term;
        }
        sum
    };
    bessel(10.0 * (1.0 - x * x).sqrt()) / bessel(10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: u32, n: usize) -> Vec<f32> {
        (0..n).flat_map(|i| {
            let s = (2.0 * PI * hz * i as f64 / rate as f64).sin() as f32 * 0.5;
            [s, -s]
        }).collect()
    }

    #[test]
    fn keeps_tones_clean_and_lengths_right() {
        for (from, to) in [(44_100, 48_000), (48_000, 44_100), (96_000, 44_100), (22_050, 48_000), (44_100, 44_100)] {
            for hz in [100.0, 1000.0, 8000.0] {
                let n = from as usize / 2;
                let got: Vec<f32> = Resampler::new(tone(hz, from, n).into_iter(), 2, from, to).collect();
                let want = tone(hz, to, to as usize / 2);
                assert!((got.len() as i64 - want.len() as i64).abs() <= 4, "{from}->{to}: {} {}", got.len(), want.len());
                let worst = (2000..want.len() - 2000).map(|i| (got[i] - want[i]).abs()).fold(0.0, f32::max);
                assert!(worst < 5e-5, "{from}->{to} {hz} Hz 误差 {worst}");
            }
        }
    }

    #[test]
    fn removes_what_the_new_rate_cannot_hold() {
        let got: Vec<f32> = Resampler::new(tone(30_000.0, 96_000, 48_000).into_iter(), 2, 96_000, 44_100).collect();
        let loudest = got[2000..got.len() - 2000].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(loudest < 5e-5, "混叠 {loudest}");
    }
}
