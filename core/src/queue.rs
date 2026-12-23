//! 播放队列：顺序、随机、循环。

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// 队列里的唯一编号；同一首歌可以排两次。
    pub key: u32,
    /// 曲库里的歌曲编号。
    pub id: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Queue {
    pub entries: Vec<Entry>,
    pub index: usize,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// 打开随机之前的顺序，关掉随机时用来还原。
    natural: Vec<u32>,
    next_key: u32,
}

impl Queue {
    pub fn current(&self) -> Option<Entry> {
        self.entries.get(self.index).copied()
    }

    fn entry(&mut self, id: u32) -> Entry {
        self.next_key = self.next_key.wrapping_add(1);
        Entry { key: self.next_key, id }
    }

    pub fn replace(&mut self, ids: &[u32], start: usize, seed: u64) {
        self.entries = ids.iter().map(|&id| self.entry(id)).collect();
        self.index = start.min(self.entries.len().saturating_sub(1));
        self.natural.clear();
        if self.shuffle {
            self.shuffle = false;
            self.set_shuffle(true, seed);
        }
    }

    pub fn set_shuffle(&mut self, on: bool, seed: u64) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        if self.entries.is_empty() {
            return;
        }
        if on {
            self.natural = self.entries.iter().map(|e| e.key).collect();
            // 当前这首提到最前面，其余打乱
            self.entries.swap(0, self.index);
            self.index = 0;
            let mut rng = seed | 1;
            for i in (2..self.entries.len()).rev() {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let j = 1 + (rng % i as u64) as usize;
                self.entries.swap(i, j);
            }
        } else {
            let key = self.entries[self.index].key;
            let rank: std::collections::HashMap<u32, usize> =
                self.natural.iter().enumerate().map(|(i, &k)| (k, i)).collect();
            // 随机期间新加的歌不在原顺序里，稳定排序会让它们留在末尾
            self.entries.sort_by_key(|e| rank.get(&e.key).copied().unwrap_or(usize::MAX));
            self.index = self.entries.iter().position(|e| e.key == key).unwrap_or(0);
            self.natural.clear();
        }
    }

    /// 自然放完之后会轮到哪一首。
    pub fn upcoming(&self) -> Option<Entry> {
        match self.repeat {
            Repeat::One => self.current(),
            Repeat::All => self.entries.get(self.index + 1).or(self.entries.first()).copied(),
            Repeat::Off => self.entries.get(self.index + 1).copied(),
        }
    }

    /// 打乱之后，把挨在一起的同一位艺人拆开一点。
    pub fn spread(&mut self, by: impl Fn(u32) -> u64) {
        for i in self.index + 1..self.entries.len().saturating_sub(1) {
            let last = by(self.entries[i - 1].id);
            if last != 0 && by(self.entries[i].id) == last {
                if let Some(j) = (i + 1..self.entries.len()).find(|&j| by(self.entries[j].id) != last) {
                    self.entries.swap(i, j);
                }
            }
        }
    }

    /// 下一首的位置。`auto` 表示上一首自然播完，而不是用户按了下一首。
    pub fn advance(&mut self, auto: bool) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        if auto && self.repeat == Repeat::One {
            return true;
        }
        if self.index + 1 < self.entries.len() {
            self.index += 1;
            true
        } else if self.repeat != Repeat::Off {
            self.index = 0;
            true
        } else {
            false
        }
    }

    pub fn back(&mut self) {
        if self.index > 0 {
            self.index -= 1;
        } else if self.repeat != Repeat::Off {
            self.index = self.entries.len().saturating_sub(1);
        }
    }

    pub fn jump(&mut self, key: u32) -> bool {
        match self.entries.iter().position(|e| e.key == key) {
            Some(i) => {
                self.index = i;
                true
            }
            None => false,
        }
    }

    /// 把还没放到的一首挪到新位置。正在放的和已经放过的不动。
    pub fn shift(&mut self, key: u32, to: usize) -> bool {
        let Some(from) = self.entries.iter().position(|e| e.key == key) else { return false };
        if from <= self.index {
            return false;
        }
        let entry = self.entries.remove(from);
        self.entries.insert(to.clamp(self.index + 1, self.entries.len()), entry);
        true
    }

    pub fn play_next(&mut self, id: u32) {
        let entry = self.entry(id);
        let at = (self.index + 1).min(self.entries.len());
        self.entries.insert(at, entry);
        if self.shuffle {
            let current = self.entries[self.index].key;
            let at = self.natural.iter().position(|&k| k == current).map_or(0, |i| i + 1);
            self.natural.insert(at.min(self.natural.len()), entry.key);
        }
    }

    pub fn push(&mut self, id: u32) {
        let entry = self.entry(id);
        self.entries.push(entry);
        if self.shuffle {
            self.natural.push(entry.key);
        }
    }

    /// 移除符合条件的条目。返回 true 表示正在放的那首也被移除了。
    pub fn remove(&mut self, gone: impl Fn(&Entry) -> bool) -> bool {
        let hit = self.current().is_some_and(|e| gone(&e));
        let before = self.entries.iter().take(self.index).filter(|e| gone(e)).count();
        self.entries.retain(|e| !gone(e));
        let keys: std::collections::HashSet<u32> = self.entries.iter().map(|e| e.key).collect();
        self.natural.retain(|k| keys.contains(k));
        self.index -= before;
        if self.index >= self.entries.len() {
            self.index = 0;
        }
        hit
    }

    /// 撤销移出：回到 `old` 的样子，正在放的还是现在这首，之后新排进来的留在末尾。
    /// 现在这首不在 `old` 里，说明已经换了一份队列，就不动。
    pub fn restore(&mut self, old: &Queue) -> bool {
        let mut new = old.clone();
        if let Some(cur) = self.current() {
            match new.entries.iter().position(|e| e.key == cur.key) {
                Some(i) => new.index = i,
                // 是在记下那一步之后才插进来的：两份队列还有别的共同的歌，就接在原来前一首的后面
                None if cur.key > old.next_key && self.entries.iter().any(|e| new.entries.iter().any(|o| o.key == e.key)) => {
                    let before = self.entries[..self.index].iter().rev().find_map(|e| new.entries.iter().position(|o| o.key == e.key));
                    new.index = before.map_or(0, |i| i + 1);
                    new.entries.insert(new.index, cur);
                    if new.shuffle {
                        new.natural.push(cur.key);
                    }
                }
                None => return false,
            }
        }
        for e in &self.entries {
            if e.key > old.next_key && !new.entries.iter().any(|o| o.key == e.key) {
                new.entries.push(*e);
                if new.shuffle {
                    new.natural.push(e.key);
                }
            }
        }
        new.repeat = self.repeat;
        new.next_key = self.next_key;
        *self = new;
        true
    }

    /// 只留下正在放的这首。
    pub fn clear_upcoming(&mut self) {
        if let Some(cur) = self.current() {
            self.remove(|e| e.key != cur.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(q: &Queue) -> Vec<u32> {
        q.entries.iter().map(|e| e.id).collect()
    }

    #[test]
    fn shuffle_keeps_current_and_restores_order() {
        let mut q = Queue::default();
        q.replace(&[1, 2, 3, 4, 5, 6, 7, 8], 3, 9);
        q.set_shuffle(true, 12345);
        assert_eq!(q.current().unwrap().id, 4);
        assert_eq!(q.index, 0);
        let mut sorted = ids(&q);
        sorted.sort();
        assert_eq!(sorted, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_ne!(ids(&q), [4, 2, 3, 1, 5, 6, 7, 8]);
        q.advance(false);
        let now = q.current().unwrap().id;
        q.set_shuffle(false, 0);
        assert_eq!(ids(&q), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(q.current().unwrap().id, now);
    }

    #[test]
    fn play_next_survives_shuffle_off() {
        let mut q = Queue::default();
        q.replace(&[1, 2, 3], 1, 1);
        q.set_shuffle(true, 7);
        q.play_next(9);
        assert_eq!(q.entries[1].id, 9);
        q.set_shuffle(false, 0);
        assert_eq!(ids(&q), [1, 2, 9, 3]);
    }

    #[test]
    fn shift_moves_only_upcoming() {
        let mut q = Queue::default();
        q.replace(&[1, 2, 3, 4, 5], 1, 1);
        let key = |q: &Queue, id| q.entries.iter().find(|e| e.id == id).unwrap().key;
        let k = key(&q, 5);
        assert!(q.shift(k, 2));
        assert_eq!(ids(&q), [1, 2, 5, 3, 4]);
        assert!(q.shift(k, 0));
        assert_eq!(ids(&q), [1, 2, 5, 3, 4]);
        assert!(q.shift(k, 99));
        assert_eq!(ids(&q), [1, 2, 3, 4, 5]);
        let k = key(&q, 1);
        assert!(!q.shift(k, 4));
        assert_eq!(q.current().unwrap().id, 2);
    }

    #[test]
    fn restore_brings_back_removed_songs() {
        let mut q = Queue::default();
        q.replace(&[1, 2, 3, 4], 1, 1);
        let old = q.clone();
        q.clear_upcoming();
        q.push(9);
        assert!(q.restore(&old));
        assert_eq!(ids(&q), [1, 2, 3, 4, 9]);
        assert_eq!(q.current().unwrap().id, 2);
        // 正在放的被移走，撤销后回到队列里，但不打断现在这首
        let old = q.clone();
        q.remove(|e| e.id == 2);
        assert_eq!(q.current().unwrap().id, 3);
        assert!(q.restore(&old));
        assert_eq!(q.current().unwrap().id, 3);
        assert_eq!(ids(&q), [1, 2, 3, 4, 9]);
        // 换了一份队列就不再撤销
        q.replace(&[7, 8], 0, 1);
        assert!(!q.restore(&old));
        assert_eq!(ids(&q), [7, 8]);
    }

    #[test]
    fn repeat_modes() {
        let mut q = Queue::default();
        q.replace(&[1, 2], 1, 1);
        assert!(!q.advance(true));
        q.repeat = Repeat::One;
        assert!(q.advance(true));
        assert_eq!(q.index, 1);
        assert!(q.advance(false));
        assert_eq!(q.index, 0);
        q.repeat = Repeat::All;
        q.back();
        assert_eq!(q.index, 1);
        assert!(q.advance(true));
        assert_eq!(q.index, 0);
    }

    #[test]
    fn remove_adjusts_index() {
        let mut q = Queue::default();
        q.replace(&[1, 2, 3, 4], 2, 1);
        assert!(!q.remove(|e| e.id == 1));
        assert_eq!(q.current().unwrap().id, 3);
        assert!(q.remove(|e| e.id == 3));
        assert_eq!(q.current().unwrap().id, 4);
        q.clear_upcoming();
        assert_eq!(ids(&q), [4]);
        assert!(q.remove(|_| true));
        assert!(q.current().is_none());
        assert!(!q.advance(false));
        q.back();
        q.play_next(5);
        assert_eq!(q.current().unwrap().id, 5);
    }
}
