//! 陶音的核心：曲库、播放队列、解码播放、频谱。
//! 不依赖界面。只有 net.rs 会联网（radio.rs 也经过它），默认关着。

pub mod capsule;
pub mod convert;
pub mod cue;
pub mod decode;
pub mod ears;
pub mod engine;
pub mod flac;
pub mod history;
pub mod library;
pub mod lists;
pub mod lyrics;
pub mod more;
pub mod mpeg;
pub mod net;
pub mod output;
pub mod podcast;
pub mod prefs;
pub mod queue;
pub mod radio;
pub mod recommend;
pub mod resample;
pub mod shape;
pub mod spectrum;
pub mod store;
pub mod text;

pub use engine::{Cmd, Engine, Event};
pub use library::Track;

/// 一长串东西分给几条线程做，结果按原来的顺序。太短的就在原地做完。
fn spread<T: Sync, R: Send>(all: &[T], least: usize, f: impl Fn(&[T]) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 6);
    if threads == 1 || all.len() <= least {
        return vec![f(all)];
    }
    std::thread::scope(|s| {
        let jobs: Vec<_> = all.chunks(all.len().div_ceil(threads).max(least)).map(|part| s.spawn(|| f(part))).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    })
}
