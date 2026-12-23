//! 送到声卡。换歌、跳转都是重新打开文件：慢的定位发生在引擎线程，不会卡住音频线程。
//! 自然播完时，下一首提前接在后面，中间没有空隙；也可以让两首叠着淡入淡出。

pub use crate::decode::OpenError;
use crate::{
    decode::Frames,
    radio::Live,
    resample::Resampler,
    shape::{Knobs, Limiter, Shaper, Stretch, Tone, AHEAD},
    spectrum::Tap,
};
use rodio::{
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    },
    ChannelCount, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source,
};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
        Arc, Mutex,
    },
    thread::sleep,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Level(AtomicU32);

impl Level {
    fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed)
    }
    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
}

/// 要放的一段：文件里从哪到哪，从哪里开始放，响度乘多少，快慢和升降调。
#[derive(Clone, Debug)]
pub struct Song<'a> {
    pub path: &'a Path,
    /// 这首歌在文件里的起点，CUE 分轨才不是 0
    pub start: f64,
    /// 终点，0 是放到文件尾
    pub end: f64,
    /// 从歌的第几秒开始
    pub at: f64,
    pub level: f32,
    pub speed: f64,
    /// 升降几个半音
    pub pitch: f64,
}

/// 一首歌放到哪了，音频线程写，引擎读。
#[derive(Default)]
struct Meter {
    frames: AtomicU64,
    begun: AtomicBool,
    /// 排好了又不要了
    cancel: AtomicBool,
    /// 正在淡出，不再给频谱供数
    leaving: AtomicBool,
}

struct Track {
    meter: Arc<Meter>,
    base: f64,
    rate: f64,
    /// 重采样按多少算
    from: u32,
}

impl Track {
    fn position(&self) -> f64 {
        self.base + self.meter.frames.load(Relaxed) as f64 / self.rate
    }
}

struct Voice {
    player: Player,
    gate: Arc<Level>,
    /// 淡入淡出：目标是 1 还是 0，用几秒
    fade: Arc<Fade>,
    now: Track,
    next: Option<Track>,
    /// 同样采样率的下一首放在这里，重采样不断开，接缝处一个采样都不差
    slot: Slot,
}

type Slot = Arc<Mutex<Option<Stream>>>;

struct Fade {
    goal: Level,
    secs: Level,
}

#[derive(Default)]
pub struct Output {
    sink: Option<MixerDeviceSink>,
    voice: Option<Voice>,
    /// 正在淡出的上一首
    leaving: Vec<Voice>,
    volume: Arc<Level>,
    /// 用户定的音量，和睡眠定时又压低了几成（0 是没压）
    loud: f32,
    quiet: f32,
    knobs: Arc<Knobs>,
    pub tap: Arc<Tap>,
    broken: Arc<AtomicBool>,
    /// 系统的默认输出设备换过了
    moved: Arc<AtomicBool>,
    /// 设备刚换，还没弄清是不是拔了耳机：先不出声，免得突然外放
    hold: Arc<AtomicBool>,
    moved_at: Option<Instant>,
    device: Option<String>,
    /// 指定用哪个设备，None 是跟系统走
    wanted: Option<String>,
}

/// 声卡的采样率，和是不是只有一个声道
fn shape_of(s: &MixerDeviceSink) -> (SampleRate, bool) {
    (s.config().sample_rate(), s.config().channel_count().get() == 1)
}

fn default_device() -> Option<String> {
    cpal::default_host().default_output_device()?.id().ok().map(|id| id.to_string())
}

/// 所有输出设备的编号和名字。
pub fn devices() -> Vec<(String, String)> {
    let Ok(list) = cpal::default_host().output_devices() else { return Vec::new() };
    list.filter_map(|d| {
        let id = d.id().ok()?.to_string();
        let name = d.description().map(|x| x.name().to_string()).unwrap_or_else(|_| id.clone());
        Some((id, name))
    })
    .collect()
}

impl Output {
    pub fn set_volume(&mut self, v: f32) {
        self.loud = v;
        self.set_quiet(self.quiet);
    }

    /// 睡眠定时快到点了，压低几成。和音量乘在一起，中间换了歌也接着轻，不会突然变响。
    pub fn set_quiet(&mut self, quiet: f32) {
        self.quiet = quiet.clamp(0.0, 1.0);
        // 人耳对响度是对数感觉，平方曲线更接近“拖一半就是一半响”
        let v = self.loud * (1.0 - self.quiet);
        self.volume.set(v * v);
    }

    pub fn set_tone(&self, tone: &Tone) {
        self.knobs.set(tone);
    }

    /// 换输出设备。返回 true 表示真的换了，要重新打开。
    pub fn set_device(&mut self, id: Option<String>) -> bool {
        if self.wanted == id {
            return false;
        }
        self.wanted = id;
        self.give_up_device();
        true
    }

    /// 打开文件，接好加工的几步。
    fn stream(&self, song: &Song) -> Result<(Stream, Track), OpenError> {
        Ok(self.chain(Frames::open(song.path, song.start + song.at, song.end)?, song.start, song.level, song.speed, song.pitch))
    }

    fn chain(&self, frames: Frames, start: f64, level: f32, speed: f64, pitch: f64) -> (Stream, Track) {
        let rate = frames.rate;
        let meter = Arc::new(Meter::default());
        let base = (frames.secs() - start).max(0.0);
        let tee = Tee {
            inner: frames,
            tap: self.tap.clone(),
            shaper: Shaper::new(self.knobs.clone(), rate, level),
            meter: meter.clone(),
            count: 0,
        };
        // 升调 = 拉长再放快：先把时间拉开，再按更高的采样率读
        let ratio = 2f64.powf(pitch / 12.0);
        let time = speed / ratio;
        let stream = if (time - 1.0).abs() < 1e-3 { Stream::Plain(tee) } else { Stream::Stretched(Box::new(Stretch::new(tee, rate, time))) };
        (stream, Track { meter, base, rate: rate as f64, from: (rate as f64 * ratio).round() as u32 })
    }

    fn sound(&self, stream: Stream, from: u32, (to, mono): (SampleRate, bool), gate: &Arc<Level>, fade: &Arc<Fade>, slot: &Slot) -> Sound {
        Sound {
            inner: Resampler::new(Pairs { inner: stream, held: None, slot: slot.clone() }, 2, from, to.get()),
            rate: to,
            mono,
            hold: self.hold.clone(),
            volume: self.volume.clone(),
            gate: gate.clone(),
            fade: fade.clone(),
            gain: 0.0,
            goal: 0.0,
            // 约 8 毫秒的平滑，拖音量时听不到台阶
            step: 1.0 - (-1.0 / (0.008 * to.get() as f32)).exp(),
            ramp: 1.0,
            right: None,
            limiter: Limiter::new(to.get()),
            head: AHEAD,
            tail: AHEAD,
            until: 0,
        }
    }

    /// 打开一首歌。`over` 大于 0 时，和正在放的那首叠着过渡这么多秒。
    pub fn open(&mut self, song: &Song, playing: bool, over: f64) -> Result<(), OpenError> {
        let made = self.stream(song)?;
        self.begin(made, playing, over)
    }

    /// 放网络电台。快慢和升降调不管它。
    pub fn tune(&mut self, live: Arc<Live>) -> Result<(), OpenError> {
        let made = self.chain(Frames::live(live), 0.0, 1.0, 1.0, 0.0);
        self.begin(made, true, 0.0)
    }

    fn begin(&mut self, (stream, now): (Stream, Track), playing: bool, over: f64) -> Result<(), OpenError> {
        let gate = Arc::new(Level::default());
        gate.set(1.0);
        let fade = Arc::new(Fade { goal: Level::default(), secs: Level::default() });
        fade.goal.set(1.0);
        fade.secs.set(over as f32);
        self.device()?;
        let Some(to) = self.sink.as_ref().map(shape_of) else { return Err(OpenError::NoDevice) };
        let slot = Slot::default();
        let mut sound = self.sound(stream, now.from, to, &gate, &fade, &slot);
        if over > 0.0 {
            sound.ramp = 0.0;
            if let Some(old) = self.voice.take() {
                old.now.meter.leaving.store(true, Relaxed);
                old.fade.secs.set(over as f32);
                old.fade.goal.set(0.0);
                self.leaving.push(old);
            }
        }
        self.close_voice();
        let Some(sink) = &self.sink else { return Err(OpenError::NoDevice) };
        self.tap.set_rate(now.rate as u32);
        let player = Player::connect_new(sink.mixer());
        if !playing {
            player.pause();
        }
        player.append(sound);
        self.voice = Some(Voice { player, gate, fade, now, next: None, slot });
        Ok(())
    }

    /// 把下一首接在后面，等这首放完就无缝接上。
    pub fn follow(&mut self, song: &Song) -> Result<(), OpenError> {
        let (stream, track) = self.stream(song)?;
        let Some((v, sink)) = self.voice.as_ref().zip(self.sink.as_ref()) else { return Ok(()) };
        if track.from == v.now.from {
            *v.slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(stream);
        } else {
            let mut sound = self.sound(stream, track.from, shape_of(sink), &v.gate, &v.fade, &v.slot);
            sound.look();
            sound.gain = sound.goal;
            v.player.append(sound);
        }
        if let Some(v) = &mut self.voice {
            v.next = Some(track);
        }
        Ok(())
    }

    /// 排好的下一首不要了。
    pub fn unfollow(&mut self) {
        if let Some(v) = &mut self.voice {
            if let Some(next) = v.next.take() {
                next.meter.cancel.store(true, Relaxed);
                v.slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            }
        }
    }

    pub fn follows(&self) -> bool {
        self.voice.as_ref().is_some_and(|v| v.next.is_some())
    }

    /// 已经接到下一首了吗。返回 true 时，位置从下一首算起。
    pub fn moved_on(&mut self) -> bool {
        let Some(v) = &mut self.voice else { return false };
        if v.next.as_ref().is_some_and(|n| n.meter.begun.load(Relaxed)) {
            if let Some(next) = v.next.take() {
                self.tap.set_rate(next.rate as u32);
                v.now = next;
                return true;
            }
        }
        false
    }

    /// 声卡只开一次，用系统当前的设置；换歌时继续用，所以没有停顿。
    fn device(&mut self) -> Result<(), OpenError> {
        if self.sink.is_some() && !self.broken.load(Relaxed) {
            return Ok(());
        }
        self.leaving.clear();
        self.sink = None;
        // 每次打开都换一个新标记，旧声卡迟到的报错就影响不到新的
        self.broken = Arc::default();
        self.hold = Arc::default();
        let hold = self.hold.clone();
        let broken = self.broken.clone();
        let moved = self.moved.clone();
        let on_error = move |e: cpal::Error| {
            use cpal::ErrorKind::*;
            if matches!(e.kind(), DeviceNotAvailable | StreamInvalidated) {
                broken.store(true, Relaxed);
            } else if e.kind() == DeviceChanged {
                hold.store(true, Relaxed);
                moved.store(true, Relaxed);
            }
        };
        // 指定的设备不在，就先用系统默认的
        let chosen = self.wanted.as_ref().and_then(|id| {
            cpal::default_host().output_devices().ok()?.find(|d| d.id().is_ok_and(|i| i.to_string() == *id))
        });
        self.device = if chosen.is_some() { self.wanted.clone() } else { default_device() };
        let builder = match chosen {
            Some(d) => DeviceSinkBuilder::from_device(d),
            None => DeviceSinkBuilder::from_default_device(),
        };
        let mut sink = builder
            .and_then(|b| b.with_error_callback(on_error).open_sink_or_fallback())
            .map_err(|_| OpenError::NoDevice)?;
        sink.log_on_drop(false);
        self.sink = Some(sink);
        Ok(())
    }

    fn close_voice(&mut self) {
        if let Some(v) = self.voice.take() {
            if !v.player.is_paused() && !v.player.empty() {
                // 先淡出再断开，避免“啪”的一声
                v.gate.set(0.0);
                self.leaving.iter().for_each(|l| l.gate.set(0.0));
                sleep(Duration::from_millis(36));
            }
            // 停着的时候也要丢掉，不然下次播放会一起响起来
            self.leaving.clear();
        }
        self.tap.clear();
    }

    /// 淡出完的上一首可以丢掉了。
    pub fn sweep(&mut self) {
        self.leaving.retain(|v| !v.player.empty());
    }

    pub fn play(&self) {
        for v in self.voice.iter().chain(&self.leaving) {
            v.gate.set(1.0);
            v.player.play();
        }
    }

    pub fn pause(&self) {
        let all = || self.voice.iter().chain(&self.leaving);
        if self.voice.is_some() {
            all().for_each(|v| v.gate.set(0.0));
            sleep(Duration::from_millis(45));
            all().for_each(|v| v.player.pause());
        }
    }

    pub fn position(&self) -> Option<f64> {
        self.voice.as_ref().map(|v| v.now.position())
    }

    pub fn is_open(&self) -> bool {
        self.voice.is_some()
    }

    pub fn ended(&self) -> bool {
        self.voice.as_ref().is_some_and(|v| v.player.empty())
    }

    /// Mac 上换输出设备时，系统会自动把声音送到新设备，这里不用管；Windows 不会，走下面 broken 那条路重开。
    /// 但如果是原来的设备不见了（拔了耳机、蓝牙断了），返回 true，好让音乐先停下，别突然外放；停好了要叫 `unhold`。
    pub fn unplugged(&mut self) -> bool {
        if self.moved.swap(false, Relaxed) {
            self.moved_at = Some(Instant::now());
        }
        // 稍等一下，让系统把设备列表更新完
        if self.moved_at.is_none_or(|t| t.elapsed() < Duration::from_millis(250)) {
            return false;
        }
        self.moved_at = None;
        let gone = self.device_gone();
        if !gone {
            self.unhold();
        }
        gone
    }

    /// 换设备的事处理完了（该停的已经停下），可以再出声。
    pub fn unhold(&self) {
        self.hold.store(false, Relaxed);
    }

    /// 刚才在用的设备是不是已经从系统里消失了。
    pub fn device_gone(&mut self) -> bool {
        let old = std::mem::replace(&mut self.device, default_device());
        let Some(old) = old else { return false };
        let Ok(mut now) = cpal::default_host().output_devices() else { return false };
        !now.any(|d| d.id().is_ok_and(|id| id.to_string() == old))
    }

    /// 让下一次打开时换一个新的声卡连接。
    pub fn give_up_device(&mut self) {
        self.broken.store(true, Relaxed);
    }

    pub fn is_broken(&self) -> bool {
        self.broken.load(Relaxed)
    }

    /// 放开声卡，让系统能休眠。
    pub fn release(&mut self) {
        self.close_voice();
        self.leaving.clear();
        self.sink = None;
    }
}

/// 解码出来的声音先经过这里：数走了几帧，抄一份给频谱，再加工。
struct Tee {
    inner: Frames,
    tap: Arc<Tap>,
    shaper: Shaper,
    meter: Arc<Meter>,
    count: u32,
}

impl Iterator for Tee {
    type Item = [f32; 2];

    #[inline]
    fn next(&mut self) -> Option<[f32; 2]> {
        if self.count == 0 {
            if self.meter.cancel.load(Relaxed) {
                return None;
            }
            self.meter.begun.store(true, Relaxed);
        }
        let x = self.inner.frame()?;
        self.count += 1;
        if self.count == 65 {
            // 攒够 64 帧记一次，音频线程少碰共享的数
            self.meter.frames.fetch_add(64, Relaxed);
            self.count = 1;
        }
        if !self.meter.leaving.load(Relaxed) {
            self.tap.push((x[0] + x[1]) * 0.5);
        }
        Some(self.shaper.run(x))
    }
}

enum Stream {
    Plain(Tee),
    Stretched(Box<Stretch<Tee>>),
}

impl Stream {
    #[inline]
    fn next(&mut self) -> Option<[f32; 2]> {
        match self {
            Stream::Plain(s) => s.next(),
            Stream::Stretched(s) => s.next(),
        }
    }
}

/// 把一帧拆成左右两个数，交给重采样。
struct Pairs {
    inner: Stream,
    held: Option<f32>,
    slot: Slot,
}

impl Iterator for Pairs {
    type Item = f32;
    #[inline]
    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.held.take() {
            return Some(r);
        }
        let [l, r] = match self.inner.next() {
            Some(x) => x,
            None => {
                // 这首完了，下一首已经备好就直接接着读
                self.inner = self.slot.try_lock().ok()?.take()?;
                self.inner.next()?
            }
        };
        self.held = Some(r);
        Some(l)
    }
}

/// 已经转成声卡采样率的声音，最后乘上音量和淡入淡出。
struct Sound {
    inner: Resampler<Pairs>,
    rate: SampleRate,
    /// 只有一个声道的设备，库会直接扔掉右边，要自己先合起来
    mono: bool,
    hold: Arc<AtomicBool>,
    volume: Arc<Level>,
    gate: Arc<Level>,
    fade: Arc<Fade>,
    gain: f32,
    goal: f32,
    step: f32,
    ramp: f32,
    right: Option<f32>,
    until: u16,
    limiter: Limiter,
    head: usize,
    /// 放完以后，限幅器里还留着几帧
    tail: usize,
}

impl Sound {
    #[inline]
    fn pull(&mut self) -> Option<[f32; 2]> {
        self.gain += (self.goal - self.gain) * self.step;
        match (self.inner.next(), self.inner.next()) {
            (Some(l), Some(r)) => Some([l * self.gain, r * self.gain]),
            _ if self.tail == 0 => None,
            _ => {
                self.tail -= 1;
                Some([0.0; 2])
            }
        }
    }

    fn look(&mut self) {
        // 两首叠着时用等功率曲线，中间不会塌下去
        let curve = if self.ramp >= 1.0 { 1.0 } else { (self.ramp * std::f32::consts::FRAC_PI_2).sin() };
        self.goal = if self.hold.load(Relaxed) { 0.0 } else { self.volume.get() * self.gate.get() * curve };
        let (goal, secs) = (self.fade.goal.get(), self.fade.secs.get());
        if self.ramp != goal {
            let by = 64.0 / (secs.max(0.02) * self.rate.get() as f32);
            self.ramp = if goal > self.ramp { (self.ramp + by).min(goal) } else { (self.ramp - by).max(goal) };
        }
    }
}

impl Iterator for Sound {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.right.take() {
            return Some(r);
        }
        if self.until == 0 {
            self.until = 64;
            self.look();
            if self.ramp <= 0.0 && self.fade.goal.get() <= 0.0 && self.gain < 1e-4 {
                return None; // 淡完了
            }
        }
        self.until -= 1;
        // 限幅器要提前看一小段，开头先读进来，不留空白
        while self.head > 0 {
            self.head -= 1;
            let x = self.pull()?;
            self.limiter.run(x);
        }
        let x = self.pull()?;
        let mut out = self.limiter.run(x);
        if self.mono {
            out = [(out[0] + out[1]) * 0.5; 2];
        }
        let [l, r] = out;
        self.right = Some(r);
        Some(l)
    }
}

impl Source for Sound {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
