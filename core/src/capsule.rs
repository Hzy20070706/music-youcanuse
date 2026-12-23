//! 听歌时间胶囊：每个月过完，把那个月常听的十首封起来，三个月后再拿出来。
//! 只从本机的收听记录里来，也只存在本机。

use crate::history::Listen;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 封几首
const SONGS: usize = 10;
/// 少于这么多首就不封，那个月等于没怎么听
const LEAST: usize = 3;
/// 九月的在十月一日封上，过三个月，一月一日打开
const WAIT: i32 = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capsule {
    /// 哪个月：年 × 12 + 月（从 0 数）
    pub month: i32,
    pub ids: Vec<u32>,
    /// 写给三个月后的一句话
    pub note: String,
    /// 问过要不要写一句了
    pub asked: bool,
    /// 哪个月打开看的，0 是还没看过
    pub seen: i32,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Capsules {
    /// 按月份从早到晚
    pub all: Vec<Capsule>,
}

/// 1970 年以来的第几天 → 年 × 12 + 月（从 0 数）
pub fn month(day: i64) -> i32 {
    // 公历四百年一轮，把三月当一年的开头，闰日就落在最后
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let m = (5 * doy + 2) / 153; // 0 是三月
    ((yoe + era * 400) * 12 + m + 2) as i32
}

impl Capsules {
    /// 把过完了、还没封的月份都封上。`now` 是现在这个月。有新封的就返回 true。
    pub fn seal(&mut self, listens: &[Listen], now: i32, known: impl Fn(u32) -> bool) -> bool {
        let mut months: HashMap<i32, HashMap<u32, (usize, f64)>> = HashMap::new();
        for l in listens.iter().filter(|l| l.full() && known(l.id())) {
            let m = month(l.day());
            if m < now && !self.all.iter().any(|c| c.month == m) {
                let e = months.entry(m).or_default().entry(l.id()).or_default();
                *e = (e.0 + 1, e.1 + l.2 as f64);
            }
        }
        let before = self.all.len();
        for (month, songs) in months {
            let mut v: Vec<_> = songs.into_iter().collect();
            if v.len() < LEAST {
                continue;
            }
            v.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(b.1.1.total_cmp(&a.1.1)).then(a.0.cmp(&b.0)));
            self.all.push(Capsule { month, ids: v.into_iter().take(SONGS).map(|x| x.0).collect(), ..Capsule::default() });
        }
        self.all.sort_by_key(|c| c.month);
        self.all.len() > before
    }

    /// 上个月的刚封好，还没问过要不要写一句
    pub fn ask(&self, now: i32) -> Option<i32> {
        self.all.iter().find(|c| c.month == now - 1 && !c.asked).map(|c| c.month)
    }

    /// 该拿出来的：正好满三个月的放整整一个月；那个月错过没看的，再补一份，看过之后留到月底。
    /// 歌都不在曲库里的跳过。
    pub fn due(&self, now: i32, known: impl Fn(u32) -> bool) -> Vec<&Capsule> {
        let all: Vec<&Capsule> = self.all.iter().rev().filter(|c| now - c.month >= WAIT && c.ids.iter().any(|i| known(*i))).collect();
        let on_time = all.iter().find(|c| now - c.month == WAIT);
        let missed = || all.iter().filter(|c| now - c.month > WAIT);
        let late = missed().find(|c| c.seen == now).or_else(|| missed().find(|c| c.seen == 0));
        on_time.into_iter().chain(late).copied().collect()
    }

    pub fn get(&mut self, month: i32) -> Option<&mut Capsule> {
        self.all.iter_mut().find(|c| c.month == month)
    }
}

/// 人写的一句话：换行和连着的空白收成一个空格，太长的截住
pub fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect::<String>().trim_end().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::DAY;

    #[test]
    fn months_follow_the_calendar() {
        let m = |y: i32, m: i32| y * 12 + m - 1;
        for (day, want) in [(0, m(1970, 1)), (30, m(1970, 1)), (31, m(1970, 2)), (58, m(1970, 2)), (59, m(1970, 3)), (364, m(1970, 12)), (365, m(1971, 1)), (11_016, m(2000, 2)), (11_017, m(2000, 3)), (20_818, m(2026, 12)), (20_819, m(2027, 1)), (-1, m(1969, 12))] {
            assert_eq!(month(day), want, "{day}");
        }
    }

    #[test]
    fn a_month_is_sealed_once_and_opens_three_months_later() {
        let sep = 2026 * 12 + 8;
        let day = (0..40_000).find(|d| month(*d) == sep).unwrap() as u64;
        let l = |id, d: u64, secs| Listen(id, (day + d) * DAY + 3600, secs, 200.0, 0);
        let mut h: Vec<Listen> = (1..=12).flat_map(|id| (0..id as u64).map(move |n| (id, n))).map(|(id, n)| l(id, n, 200.0)).collect();
        h.push(l(50, 3, 5.0)); // 切走的不算
        h.push(l(60, 45, 200.0)); // 下个月的
        let mut c = Capsules::default();
        assert!(!c.seal(&h, sep, |_| true), "这个月还没过完");
        assert!(c.seal(&h, sep + 1, |id| id != 12));
        assert_eq!(c.all[0].ids, [11, 10, 9, 8, 7, 6, 5, 4, 3, 2]);
        assert!(!c.seal(&h, sep + 1, |_| true), "封过就不再变");
        assert_eq!((c.ask(sep + 1), c.ask(sep + 2)), (Some(sep), None));
        let due = |c: &Capsules, n: i32| c.due(sep + n, |_| true).len();
        assert!((1..4).all(|n| due(&c, n) == 0), "没到时候不给看");
        assert_eq!((due(&c, 4), due(&c, 9), c.due(sep + 4, |_| false).len()), (1, 1, 0));
        c.get(sep).unwrap().seen = sep + 9;
        assert_eq!((due(&c, 9), due(&c, 10)), (1, 0), "看过的留到月底");
        // 只听了一首的月份不封
        assert!(!c.seal(&h, sep + 2, |_| true));
    }

    #[test]
    fn a_missed_capsule_still_gets_its_turn() {
        let mut c = Capsules { all: (100..112).map(|month| Capsule { month, ids: vec![1], ..Capsule::default() }).collect() };
        // 100 该在 104 打开，那个月没来；之后每个月都来、都看
        let mut shown = std::collections::HashSet::new();
        for now in 105..108 {
            for m in c.due(now, |_| true).iter().map(|c| c.month).collect::<Vec<_>>() {
                shown.insert(m);
                c.get(m).unwrap().seen = now;
            }
        }
        assert!(shown.contains(&100) && shown.len() == 4, "{shown:?}");
    }

    #[test]
    fn a_note_is_one_line() {
        assert_eq!(line("  那年\n夏天  "), "那年 夏天");
        assert_eq!(line(&"长".repeat(500)).chars().count(), 200);
    }
}
