//! 推荐：全部在本机算。
//!
//! 两首歌有多像，看声音（音色、节奏、明暗、调性），也看标签（艺人、流派、年代）和是不是常被连着听。
//! 猜你想听，是拿最近常听的几首当种子，找像它们的，再照顾到很久没听的、还没听过的，不让一个艺人占满。
//! 每一首都说得出为什么。

use crate::{
    ears::{Sound, TIMBRE},
    history::{Listen, DAY},
    library::Track,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// 为什么推荐这首。界面负责写成话。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "why", rename_all = "camelCase")]
pub enum Why {
    /// 像你常听的这首
    Like { id: u32 },
    Tempo { bpm: u32 },
    Timbre,
    Mood,
    Key,
    /// 同一位艺人
    Same,
    /// 你常听这位
    Artist { name: String },
    Genre { name: String },
    Era { year: u32 },
    /// 常和这首连着听
    Together,
    Loved,
    Forgot { days: u64 },
    Unheard,
    /// 你常在这个时段听这类：0 半夜，1 上午，2 下午，3 晚上
    Hour { part: usize },
}

impl Why {
    /// 是哪一类理由，不管里面写的是谁
    fn sort(&self) -> Why {
        match self {
            Why::Like { .. } => Why::Like { id: 0 },
            Why::Tempo { .. } => Why::Tempo { bpm: 0 },
            Why::Artist { .. } => Why::Artist { name: String::new() },
            Why::Genre { .. } => Why::Genre { name: String::new() },
            Why::Era { .. } => Why::Era { year: 0 },
            Why::Forgot { .. } => Why::Forgot { days: 0 },
            Why::Hour { .. } => Why::Hour { part: 0 },
            w => w.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pick {
    pub id: u32,
    pub why: Vec<Why>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Mix {
    /// around、calm、lively、forgot、fresh、day、teens、capsule
    pub kind: &'static str,
    /// around 是围着哪首歌，day 是几年前，teens 是哪年出生，capsule 是哪个月（年 × 12 + 月）
    pub seed: u32,
    pub ids: Vec<u32>,
    /// 时间胶囊里自己写的那句话
    pub note: String,
}

/// 换算成同一把尺子之后的声音特征
struct Point {
    timbre: [f32; TIMBRE * 2],
    /// 明暗、起伏、噪、密
    mood: [f32; 4],
    bpm: f32,
    key: u8,
    minor: bool,
    /// 有多带劲
    energy: f32,
}

pub struct Taste<'a> {
    tracks: &'a [Track],
    at: HashMap<u32, usize>,
    points: HashMap<u32, Point>,
    listens: &'a [Listen],
    now: u64,
    zone: i32,
}

/// 两首歌各方面有多像，都是 0 到 1。
#[derive(Clone, Copy, Debug, Default)]
struct Close {
    timbre: f32,
    tempo: f32,
    mood: f32,
    key: f32,
    sound: f32,
    artist: bool,
    genre: bool,
    era: bool,
    total: f32,
}

impl<'a> Taste<'a> {
    pub fn new(tracks: &'a [Track], sounds: &HashMap<u32, Sound>, listens: &'a [Listen], now: u64, zone: i32) -> Taste<'a> {
        let have: Vec<(u32, &Sound)> = tracks.iter().filter_map(|t| Some((t.id, sounds.get(&t.id)?))).collect();
        // 每一项都减平均、除以起伏，这样各项才能加在一起比
        let raw = |s: &Sound| {
            let mut v = [0.0f32; TIMBRE * 2 + 4];
            v[..TIMBRE].copy_from_slice(&s.timbre);
            v[TIMBRE..TIMBRE * 2].copy_from_slice(&s.wobble);
            v[TIMBRE * 2..].copy_from_slice(&[s.bright, s.swing, s.noise, s.busy]);
            v
        };
        let n = have.len().max(1) as f32;
        let mut mean = [0.0f32; TIMBRE * 2 + 4];
        let mut dev = mean;
        for (_, s) in &have {
            mean.iter_mut().zip(raw(s)).for_each(|(m, x)| *m += x / n);
        }
        for (_, s) in &have {
            dev.iter_mut().zip(raw(s)).zip(mean).for_each(|((d, x), m)| *d += (x - m).powi(2) / n);
        }
        let points = have
            .iter()
            .map(|(id, s)| {
                let mut z = raw(s);
                z.iter_mut().zip(mean).zip(dev).for_each(|((x, m), d)| *x = ((*x - m) / d.sqrt().max(0.05)).clamp(-3.0, 3.0));
                let mut timbre = [0.0; TIMBRE * 2];
                timbre.copy_from_slice(&z[..TIMBRE * 2]);
                let mood = [z[TIMBRE * 2], z[TIMBRE * 2 + 1], z[TIMBRE * 2 + 2], z[TIMBRE * 2 + 3]];
                let fast = if s.bpm > 0.0 { (s.bpm / 110.0).log2() } else { -0.5 };
                let energy = mood[3] * 0.4 + mood[0] * 0.25 + fast * 0.8 + ((s.lufs + 14.0) / 5.0).clamp(-2.0, 1.5) * 0.4 - mood[1] * 0.15;
                (*id, Point { timbre, mood, bpm: s.bpm, key: s.key, minor: s.minor, energy })
            })
            .collect();
        Taste { tracks, at: tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect(), points, listens, now, zone }
    }

    fn track(&self, id: u32) -> Option<&'a Track> {
        self.at.get(&id).map(|&i| &self.tracks[i])
    }

    fn open(&self, t: &Track) -> bool {
        t.snooze <= self.now
    }

    fn close(&self, a: &Track, b: &Track) -> Close {
        let mut c = Close {
            artist: !a.artist.is_empty() && a.artist == b.artist,
            genre: !a.genre.is_empty() && a.genre.eq_ignore_ascii_case(&b.genre),
            era: a.year > 0 && b.year > 0 && a.year.abs_diff(b.year) <= 3,
            ..Close::default()
        };
        let tags = c.artist as u8 as f32 * 0.5 + c.genre as u8 as f32 * 0.35 + c.era as u8 as f32 * 0.15;
        let Some((x, y)) = self.points.get(&a.id).zip(self.points.get(&b.id)) else {
            c.total = tags * 0.7;
            return c;
        };
        let gap = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / a.len() as f32;
        c.timbre = (-gap(&x.timbre, &y.timbre) * 0.6).exp();
        c.mood = (-gap(&x.mood, &y.mood) * 0.6).exp();
        c.tempo = match (x.bpm > 0.0, y.bpm > 0.0) {
            (true, true) => {
                // 快一倍、慢一半跟起来是同一个拍子，只扣一点
                let far = (x.bpm / y.bpm).log2().abs();
                let fold = (far - far.round()).abs();
                (-(fold / 0.09).powi(2)).exp() * if far > 0.5 { 0.8 } else { 1.0 }
            }
            (false, false) => 0.7,
            _ => 0.2,
        };
        // 同调、关系大小调、差五度，接起来都顺
        let wheel = |p: &Point| (((p.key + if p.minor { 3 } else { 0 }) as i32 * 7) % 12, p.minor);
        let ((ka, ma), (kb, mb)) = (wheel(x), wheel(y));
        let step = (ka - kb).rem_euclid(12).min((kb - ka).rem_euclid(12));
        c.key = match (step, ma == mb) {
            (0, _) => 1.0,
            (1, true) => 0.7,
            _ => 0.0,
        };
        c.sound = c.timbre * 0.48 + c.tempo * 0.24 + c.mood * 0.22 + c.key * 0.06;
        c.total = c.sound * 0.72 + tags * 0.28;
        c
    }

    /// 把最能说明问题的一两条挑出来。
    fn reasons(&self, c: &Close, t: &Track) -> Vec<Why> {
        let mut out = Vec::new();
        if c.tempo > 0.85 && c.sound > 0.0 {
            if let Some(p) = self.points.get(&t.id).filter(|p| p.bpm > 0.0) {
                out.push((c.tempo * 0.8, Why::Tempo { bpm: p.bpm.round() as u32 }));
            }
        }
        if c.timbre > 0.55 {
            out.push((c.timbre, Why::Timbre));
        }
        if c.mood > 0.8 {
            out.push((c.mood * 0.75, Why::Mood));
        }
        if c.artist {
            out.push((0.82, Why::Same));
        }
        if c.genre {
            out.push((0.7, Why::Genre { name: t.genre.clone() }));
        }
        if c.key == 1.0 {
            out.push((0.45, Why::Key));
        }
        if c.era {
            out.push((0.4, Why::Era { year: t.year / 10 * 10 }));
        }
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.into_iter().take(2).map(|x| x.1).collect()
    }

    /// 常和 `id` 前后脚听的歌，1 是最常。
    fn together(&self, id: u32) -> HashMap<u32, f32> {
        let mut out: HashMap<u32, f32> = HashMap::new();
        for w in self.listens.windows(2) {
            if w[1].at().abs_diff(w[0].at()) < 1800 && !w[0].skipped() && !w[1].skipped() && w[0].id() != w[1].id() {
                if w[0].id() == id {
                    *out.entry(w[1].id()).or_default() += 1.0;
                } else if w[1].id() == id {
                    *out.entry(w[0].id()).or_default() += 1.0;
                }
            }
        }
        // 连着听过一次可能是碰巧，三次以上才算数
        out.values_mut().for_each(|v| *v = ((*v - 1.0) / 3.0).clamp(0.0, 1.0));
        out
    }

    /// 和这首最像的歌。
    pub fn similar(&self, id: u32, n: usize) -> Vec<Pick> {
        let Some(seed) = self.track(id) else { return Vec::new() };
        let with = self.together(id);
        let mut all: Vec<(f32, Pick)> = self
            .tracks
            .iter()
            .filter(|t| t.id != id && self.open(t) && !same_song(seed, t))
            .map(|t| {
                let c = self.close(seed, t);
                let pair = with.get(&t.id).copied().unwrap_or(0.0);
                let mut why = self.reasons(&c, t);
                if pair > 0.0 {
                    why.insert(0, Why::Together);
                    why.truncate(2);
                }
                (c.total + pair * 0.25, Pick { id: t.id, why })
            })
            .filter(|(s, _)| *s > 0.12)
            .collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
        // 同一位艺人最多占三分之一，不然全是一张专辑里的
        let (cap, mut seen) = ((n / 3).max(2), HashMap::<&str, usize>::new());
        let mut out = Vec::new();
        for (_, p) in all {
            let Some(t) = self.track(p.id) else { continue };
            let k = seen.entry(&t.artist).or_default();
            if (*k < cap || t.artist.is_empty()) && !out.iter().any(|o: &Pick| self.track(o.id).is_some_and(|o| same_song(o, t))) {
                *k += 1;
                out.push(p);
                if out.len() == n {
                    break;
                }
            }
        }
        out
    }

    /// 从一首歌出发的电台：每一首都像种子，也接得上前一首。
    pub fn radio(&self, id: u32, n: usize, skip: &HashSet<u32>) -> Vec<u32> {
        let mut pool: Vec<u32> = self.similar(id, n * 4 + 10).into_iter().map(|p| p.id).filter(|i| !skip.contains(i)).collect();
        pool.truncate(n * 3);
        let mut out = Vec::new();
        let mut last = self.track(id);
        while out.len() < n && !pool.is_empty() {
            let len = pool.len() as f32;
            let best = (0..pool.len())
                .max_by(|&a, &b| {
                    let score = |i: usize| {
                        let Some((l, t)) = last.zip(self.track(pool[i])) else { return 0.0 };
                        let c = self.close(l, t);
                        // 排得越靠前越像种子
                        (1.0 - i as f32 / len) * 0.6 + c.sound * 0.4 - if c.artist { 0.3 } else { 0.0 }
                    };
                    score(a).total_cmp(&score(b))
                })
                .unwrap_or(0);
            let id = pool.remove(best);
            last = self.track(id);
            out.push(id);
        }
        out
    }

    /// 从 `a` 一步步走到 `b`，中间每首都离目标近一点。
    pub fn path(&self, a: u32, b: u32, n: usize) -> Vec<u32> {
        let Some((from, to)) = self.track(a).zip(self.track(b)) else { return Vec::new() };
        let mut out = vec![a];
        for i in 1..=n {
            let k = i as f32 / (n + 1) as f32;
            let last = self.track(*out.last().unwrap()).unwrap_or(from);
            let next = self
                .tracks
                .iter()
                .filter(|t| t.id != b && !out.contains(&t.id) && self.open(t) && !same_song(last, t))
                .map(|t| (self.close(from, t).total * (1.0 - k) + self.close(to, t).total * k + self.close(last, t).sound * 0.3, t.id))
                .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
            let Some((_, id)) = next else { break };
            out.push(id);
        }
        out.push(b);
        out
    }

    /// 喜欢的歌里，每隔两首插一首没怎么听过、又像前一首的。
    pub fn blend(&self, ids: &[u32]) -> Vec<u32> {
        let mut used: HashSet<u32> = ids.iter().copied().collect();
        let mut out = Vec::new();
        // 找相似的最费时，先分给几条线程找好
        let odd: Vec<u32> = ids.iter().skip(1).step_by(2).copied().collect();
        let mut near = crate::spread(&odd, 50, |part| part.iter().map(|id| self.similar(*id, 12)).collect::<Vec<_>>()).into_iter().flatten();
        for (i, &id) in ids.iter().enumerate() {
            out.push(id);
            if i % 2 == 1 {
                let near = near.next().unwrap_or_default();
                let next = near.iter().map(|p| p.id).filter(|x| !used.contains(x)).min_by_key(|x| self.track(*x).map_or(0, |t| t.plays));
                if let Some(x) = next {
                    used.insert(x);
                    out.push(x);
                }
            }
        }
        out
    }

    /// 每首歌现在有多得你心：最近听得多的高，老切掉的低。
    fn weights(&self) -> HashMap<u32, f32> {
        let mut w: HashMap<u32, f32> = HashMap::new();
        for l in self.listens {
            let age = self.now.saturating_sub(l.at()) as f32 / DAY as f32;
            // 一个月前听的只算一半
            let fade = 0.5f32.powf(age / 30.0);
            *w.entry(l.id()).or_default() += if l.skipped() { -0.6 } else { l.part() } * fade;
        }
        for t in self.tracks {
            let more = if t.loved { 1.2 } else { 0.0 } + if t.rating > 0 { (t.rating as f32 - 3.0) * 0.6 } else { 0.0 };
            if more != 0.0 {
                *w.entry(t.id).or_default() += more;
            }
        }
        w.retain(|id, _| self.at.contains_key(id));
        w
    }

    /// 当地的第几天，半夜换
    fn today(&self) -> u64 {
        (self.now as i64 + self.zone as i64 * 60).div_euclid(DAY as i64) as u64
    }

    fn part_now(&self) -> usize {
        ((self.now as i64 + self.zone as i64 * 60).rem_euclid(DAY as i64) / 21_600) as usize
    }

    /// 猜你想听。`turn` 每换一批加一；同一天同一批，结果不变。
    pub fn guess(&self, n: usize, turn: u64) -> Vec<Pick> {
        let w = self.weights();
        let mut seeds: Vec<(&Track, f32)> = w.iter().filter(|(_, w)| **w > 0.3).filter_map(|(id, w)| Some((self.track(*id)?, *w))).collect();
        seeds.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.id.cmp(&b.0.id)));
        seeds.truncate(12);
        let top = seeds.first().map_or(1.0, |s| s.1);
        let share = |key: fn(&Track) -> &str| {
            let mut m: HashMap<&str, f32> = HashMap::new();
            for (id, w) in &w {
                if let Some(t) = self.track(*id).filter(|t| !key(t).is_empty()) {
                    *m.entry(key(t)).or_default() += w;
                }
            }
            let max = m.values().copied().fold(0.5, f32::max);
            m.values_mut().for_each(|v| *v = (*v / max).clamp(-0.5, 1.0));
            m
        };
        let (artists, genres) = (share(|t| &t.artist), share(|t| &t.genre));
        // 这个时段常听的歌
        let part = self.part_now();
        let mut hourly: HashMap<u32, usize> = HashMap::new();
        for l in self.listens.iter().filter(|l| l.hour() / 6 == part && !l.skipped()) {
            *hourly.entry(l.id()).or_default() += 1;
        }
        let mut hour: Vec<(usize, &Track)> = hourly.into_iter().filter_map(|(id, n)| Some((n, self.track(id)?))).collect();
        hour.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
        hour.truncate(6);
        let day = self.today();

        struct Cand<'a> {
            t: &'a Track,
            score: f32,
            why: Vec<(f32, Why)>,
        }
        let mut pool: Vec<Cand> = self
            .tracks
            .iter()
            .filter(|t| self.open(t))
            .map(|t| {
                let mut score = dice(t.id as u64, day, turn) * 0.16;
                let mut why: Vec<(f32, Why)> = Vec::new();
                let best = seeds
                    .iter()
                    .filter(|(s, _)| s.id != t.id)
                    .map(|(s, w)| (self.close(s, t), (w / top).sqrt(), s.id))
                    .max_by(|a, b| (a.0.total * (0.5 + a.1 * 0.5)).total_cmp(&(b.0.total * (0.5 + b.1 * 0.5))));
                if let Some((c, k, id)) = best {
                    score += c.total * (0.5 + k * 0.5);
                    if c.total > 0.4 {
                        why.push((c.total, Why::Like { id }));
                        why.extend(self.reasons(&c, t).into_iter().filter(|r| *r != Why::Same).map(|r| (c.total * 0.7, r)));
                    }
                }
                let a = artists.get(t.artist.as_str()).copied().unwrap_or(0.0);
                score += a * 0.25;
                if a > 0.4 {
                    why.push((a * 0.6, Why::Artist { name: t.artist.clone() }));
                }
                let g = genres.get(t.genre.as_str()).copied().unwrap_or(0.0);
                score += g * 0.12;
                if g > 0.5 {
                    why.push((g * 0.35, Why::Genre { name: t.genre.clone() }));
                }
                if hour.len() >= 3 {
                    let fit = hour.iter().map(|(_, h)| self.close(h, t).sound).sum::<f32>() / hour.len() as f32;
                    score += fit * 0.2;
                    if fit > 0.55 {
                        why.push((fit * 0.5, Why::Hour { part }));
                    }
                }
                let ago = self.now.saturating_sub(t.last) / DAY;
                if t.last == 0 {
                    score += 0.12;
                    why.push((0.33, Why::Unheard));
                } else if ago >= 60 && t.plays >= 2 {
                    score += 0.2;
                    why.push((0.9, Why::Forgot { days: ago }));
                } else if ago < 1 {
                    score -= 0.55;
                } else if ago < 3 {
                    score -= 0.25;
                }
                if t.loved {
                    why.push((0.5, Why::Loved));
                }
                if t.skips > 0 {
                    score -= 0.35 * t.skips as f32 / (t.skips + t.plays + 1) as f32;
                }
                Cand { t, score, why }
            })
            .collect();
        pool.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.t.id.cmp(&b.t.id)));
        pool.truncate(n * 8);

        // 一首一首挑：选过的艺人、专辑往后让让
        let mut out: Vec<Pick> = Vec::new();
        let (mut by, mut on) = (HashMap::<&str, f32>::new(), HashMap::<&str, f32>::new());
        let mut taken: Vec<&Track> = Vec::new();
        // 一页里同一种理由说过几回了：说得多的往后排，换个同样属实的说法
        let mut told: HashMap<Why, f32> = HashMap::new();
        while out.len() < n && !pool.is_empty() {
            let i = (0..pool.len())
                .max_by(|&a, &b| {
                    let s = |c: &Cand| c.score - by.get(c.t.artist.as_str()).unwrap_or(&0.0) * 0.16 - on.get(c.t.album.as_str()).unwrap_or(&0.0) * 0.08;
                    s(&pool[a]).total_cmp(&s(&pool[b])).then(b.cmp(&a))
                })
                .unwrap_or(0);
            let c = pool.swap_remove(i);
            if taken.iter().any(|t| same_song(t, c.t)) {
                continue;
            }
            if !c.t.artist.is_empty() {
                *by.entry(&c.t.artist).or_default() += 1.0;
            }
            if !c.t.album.is_empty() {
                *on.entry(&c.t.album).or_default() += 1.0;
            }
            taken.push(c.t);
            let mut left = c.why;
            let mut why = Vec::new();
            while why.len() < 2 && !left.is_empty() {
                let worth = |x: &(f32, Why)| x.0 - told.get(&x.1.sort()).unwrap_or(&0.0) * 0.09;
                // “音色很像”这种要先说像哪首，不能单独说
                let named = why.iter().any(|w| matches!(w, Why::Like { .. }));
                let alone = |w: &Why| matches!(w, Why::Like { .. } | Why::Artist { .. } | Why::Genre { .. } | Why::Forgot { .. } | Why::Unheard | Why::Hour { .. } | Why::Loved);
                let Some(i) = (0..left.len()).filter(|&i| named || alone(&left[i].1)).max_by(|&a, &b| worth(&left[a]).total_cmp(&worth(&left[b])).then(b.cmp(&a))) else { break };
                let (_, w) = left.swap_remove(i);
                *told.entry(w.sort()).or_default() += 1.0;
                why.push(w);
            }
            // “像某首歌”总说在前面，读着顺
            why.sort_by_key(|w| !matches!(w, Why::Like { .. }));
            out.push(Pick { id: c.t.id, why });
        }
        out
    }

    /// 十几岁时的歌：人对十到十九岁听的歌记得最牢，十四岁前后最深。凑不够五首就没有。
    pub fn teens(&self, born: u32, turn: u64) -> Option<Mix> {
        let day = self.today() + turn;
        let peak = born.checked_add(14).filter(|_| born > 0)?;
        let mut v: Vec<&Track> = self.tracks.iter().filter(|t| self.open(t) && t.year >= born + 10 && t.year <= born + 19).collect();
        // 离十四岁越近越可能选上，每天换一换
        let far = |t: &Track| t.year.abs_diff(peak) as f32 + dice(t.id as u64, day, 9) * 5.0;
        v.sort_by(|a, b| far(a).total_cmp(&far(b)).then(a.id.cmp(&b.id)));
        v.truncate(30);
        let mut ids: Vec<u32> = v.iter().map(|t| t.id).collect();
        ids.sort_by(|a, b| dice(*a as u64, day, 7).total_cmp(&dice(*b as u64, day, 7)));
        (ids.len() >= 5).then(|| Mix { kind: "teens", seed: born, ids, ..Mix::default() })
    }

    /// 今天的几份歌单。歌太少凑不成的就不出现。
    pub fn mixes(&self, turn: u64) -> Vec<Mix> {
        let day = self.today() + turn;
        let mut out = Vec::new();
        let w = self.weights();
        let mut liked: Vec<(&Track, f32)> = w.iter().filter(|(_, w)| **w > 0.3).filter_map(|(id, w)| Some((self.track(*id)?, *w))).collect();
        liked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.id.cmp(&b.0.id)));
        liked.truncate(40);
        // 种子之间要离得远，几份歌单才不会一个味道
        let mut seeds: Vec<&Track> = liked.first().map(|x| x.0).into_iter().collect();
        while seeds.len() < 4 {
            let next = liked
                .iter()
                .filter(|(t, _)| seeds.iter().all(|s| s.id != t.id && (s.artist != t.artist || s.artist.is_empty())))
                .map(|(t, w)| (seeds.iter().map(|s| self.close(s, t).total).fold(0.0, f32::max) - w.min(4.0) * 0.04, *t))
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
            match next {
                Some((_, t)) => seeds.push(t),
                None => break,
            }
        }
        let mut used = HashSet::new();
        for s in seeds {
            let mut ids = vec![s.id];
            ids.extend(self.radio(s.id, 24, &used));
            if ids.len() >= 6 {
                used.extend(ids.iter().skip(1).copied());
                out.push(Mix { kind: "around", seed: s.id, ids, ..Mix::default() });
            }
        }
        let mut shuffled = |kind, mut list: Vec<u32>, seed| {
            list.sort_by(|a, b| dice(*a as u64, day, 7).total_cmp(&dice(*b as u64, day, 7)));
            list.truncate(30);
            if list.len() >= 5 {
                out.push(Mix { kind, seed, ids: list, ..Mix::default() });
            }
        };
        let open = || self.tracks.iter().filter(|t| self.open(t) && w.get(&t.id).is_none_or(|w| *w > -0.5));
        let mut energy: Vec<(f32, u32)> = open().filter_map(|t| Some((self.points.get(&t.id)?.energy, t.id))).collect();
        if energy.len() >= 16 {
            energy.sort_by(|a, b| a.0.total_cmp(&b.0));
            let k = (energy.len() / 4).max(8);
            shuffled("calm", energy[..k].iter().map(|x| x.1).collect(), 0);
            shuffled("lively", energy[energy.len() - k..].iter().map(|x| x.1).collect(), 0);
        }
        let long_ago = |t: &&Track| t.plays >= 2 && t.last > 0 && self.now.saturating_sub(t.last) > 45 * DAY;
        shuffled("forgot", open().filter(long_ago).map(|t| t.id).collect(), 0);
        let mut fresh: Vec<&Track> = open().filter(|t| t.last == 0 && t.added > 0).collect();
        fresh.sort_by_key(|t| std::cmp::Reverse((t.added, t.id)));
        shuffled("fresh", fresh.iter().take(60).map(|t| t.id).collect(), 0);
        // 往年今日：差几天也算
        let today = (self.now as i64 + self.zone as i64 * 60).div_euclid(DAY as i64);
        for years in 1..=10i64 {
            let then = today - (years as f64 * 365.2425).round() as i64;
            let mut ids: Vec<u32> = Vec::new();
            for l in self.listens.iter().filter(|l| (l.day() - then).abs() <= 3 && !l.skipped()) {
                if !ids.contains(&l.id()) && self.track(l.id()).is_some() {
                    ids.push(l.id());
                }
            }
            ids.truncate(30);
            if ids.len() >= 3 {
                out.push(Mix { kind: "day", seed: years as u32, ids, ..Mix::default() });
                break;
            }
        }
        out
    }
}

/// 同一首歌的两个文件：歌名和艺人都一样。
fn same_song(a: &Track, b: &Track) -> bool {
    !a.title.is_empty() && !a.artist.is_empty() && a.title.eq_ignore_ascii_case(&b.title) && a.artist == b.artist
}

/// 固定的“骰子”：同样的输入永远掷出同一个数，0 到 1。
fn dice(a: u64, b: u64, c: u64) -> f32 {
    let mut x = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xc2b2_ae3d_27d4_eb4f) ^ c.wrapping_mul(0x1656_67b1_9e37_79f9);
    x ^= x >> 31;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    /// 60 首歌，三种声音：0-19 慢而暗，20-39 快而亮，40-59 中间。
    fn world() -> (Vec<Track>, HashMap<u32, Sound>) {
        let mut tracks = Vec::new();
        let mut sounds = HashMap::new();
        for i in 0..60u32 {
            let kind = (i / 20) as f32;
            let id = i + 1;
            tracks.push(Track {
                id,
                title: format!("歌{id}"),
                artist: format!("艺人{}", i % 12),
                album: format!("专辑{}", i % 24),
                genre: ["民谣", "电子", "流行"][(i / 20) as usize].into(),
                year: 1990 + i / 2,
                added: NOW - 100 * DAY,
                ..Default::default()
            });
            let k = [-1.0, 1.0, 0.0][kind as usize];
            let j = |n: u64| dice(id as u64, n, 1) - 0.5;
            sounds.insert(
                id,
                Sound {
                    bpm: 100.0 + 38.0 * k + j(1) * 6.0,
                    lufs: -14.0 + 4.0 * k,
                    bright: 11.0 + k + j(2) * 0.3,
                    busy: 2.0 + k + j(3) * 0.3,
                    swing: 8.0 - 3.0 * k,
                    noise: 0.2 + 0.1 * k,
                    timbre: std::array::from_fn(|n| k * (n as f32 + 1.0) + j(10 + n as u64)),
                    ..Default::default()
                },
            );
        }
        (tracks, sounds)
    }

    #[test]
    fn similar_songs_sound_alike_and_say_why() {
        let (t, s) = world();
        let taste = Taste::new(&t, &s, &[], NOW, 0);
        let near = taste.similar(25, 10);
        assert_eq!(near.len(), 10);
        assert!(near.iter().all(|p| (21..=40).contains(&p.id)), "{near:?}");
        assert!(near.iter().all(|p| !p.why.is_empty()));
        assert!(!near.iter().any(|p| p.id == 25));
    }

    #[test]
    fn teens_only_when_the_year_is_known() {
        let (mut t, s) = world();
        t[0].snooze = u64::MAX;
        let taste = Taste::new(&t, &s, &[], NOW, 0);
        assert!(taste.teens(0, 0).is_none() && taste.teens(1950, 0).is_none() && taste.teens(u32::MAX, 0).is_none());
        let m = taste.teens(1985, 0).unwrap();
        assert!(m.ids.iter().all(|i| (1995..=2004).contains(&t[*i as usize - 1].year)), "{m:?}");
        assert_eq!(m.ids.len(), 20);
        assert!(!taste.teens(1978, 0).unwrap().ids.contains(&1));
    }

    #[test]
    fn guess_follows_what_you_play() {
        let (mut t, s) = world();
        // 最近老听快歌里的三首，慢歌一上来就切
        let mut h = Vec::new();
        for d in 0..10u64 {
            for id in [22, 27, 33] {
                h.push(Listen(id, NOW - d * DAY - 3000, 200.0, 200.0, 0));
            }
            h.push(Listen(5, NOW - d * DAY - 2000, 4.0, 200.0, 0));
        }
        for l in &h {
            let x = &mut t[l.id() as usize - 1];
            x.last = x.last.max(l.at());
            if l.skipped() { x.skips += 1 } else { x.plays += 1 }
        }
        t[29].snooze = u64::MAX;
        let taste = Taste::new(&t, &s, &h, NOW, 0);
        let g = taste.guess(15, 0);
        let fast = g.iter().filter(|p| (21..=40).contains(&p.id)).count();
        assert!(fast >= 11, "{fast} {g:?}");
        assert!(!g.iter().any(|p| p.id == 30 || p.id == 5));
        assert!(g.iter().any(|p| matches!(p.why[0], Why::Like { id: 22 | 27 | 33 })));
        // 同一天不变，换一批就变
        assert_eq!(g, taste.guess(15, 0));
        assert_ne!(g, taste.guess(15, 1));
        // 一位艺人占不满
        let mut n: HashMap<u32, usize> = HashMap::new();
        g.iter().for_each(|p| *n.entry((p.id - 1) % 12).or_default() += 1);
        assert!(n.values().all(|&n| n <= 4), "{n:?}");
        let mixes = taste.mixes(0);
        assert_eq!(mixes[0].kind, "around");
        let calm = mixes.iter().find(|m| m.kind == "calm").unwrap();
        assert!(calm.ids.iter().all(|i| *i <= 20 || *i > 40), "{calm:?}");
    }

    #[test]
    fn cold_start_is_honest() {
        let (t, _) = world();
        let taste = Taste::new(&t, &HashMap::new(), &[], NOW, 0);
        let g = taste.guess(12, 0);
        assert_eq!(g.len(), 12);
        assert!(g.iter().all(|p| p.why == [Why::Unheard]));
        assert!(taste.similar(1, 5).len() == 5); // 没听过声音，就按标签来
    }

    #[test]
    fn path_and_blend() {
        let (t, s) = world();
        let taste = Taste::new(&t, &s, &[], NOW, 0);
        let p = taste.path(3, 25, 6);
        assert_eq!((p[0], p[p.len() - 1], p.len()), (3, 25, 8));
        assert_eq!(p.iter().collect::<HashSet<_>>().len(), 8);
        assert!(p[1] <= 20 || p[1] > 40, "{p:?}");
        assert!(p[6] > 20, "{p:?}");
        let b = taste.blend(&[21, 22, 23, 24]);
        assert_eq!(b.len(), 6);
        assert_eq!((b[0], b[1], b[3], b[4]), (21, 22, 23, 24));
    }
}
