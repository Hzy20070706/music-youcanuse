//! 本地存储：两个 JSON 文件，先写临时文件再改名，断电也不会写坏。

use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs,
    io::Write,
    path::Path,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};

pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.sync_all()?;
    drop(file); // Windows 上文件开着就改不了名
    fs::rename(tmp, path)
}

/// 写一个用户自己挑了位置的文件：先写在旁边，写全了再换上去，盘满了也不毁掉原来那份。
pub fn put(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let tmp = path.with_file_name(format!(".taoyin-{}-{}.tmp", std::process::id(), COUNT.fetch_add(1, Relaxed)));
    let done = fs::File::create(&tmp).and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all())).and_then(|_| fs::rename(&tmp, path));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// 占住这个数据文件夹，同时只让一个陶音用；两个一起存，后存的会盖掉先存的。
/// 已经有人占着就返回 false。占到之后一直到程序退出才放开。
pub fn claim(dir: &Path) -> bool {
    let _ = fs::create_dir_all(dir);
    let Ok(file) = fs::File::create(dir.join("lock")) else { return true };
    if matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)) {
        return false;
    }
    std::mem::forget(file);
    true
}

/// 读出来，顺便留一份备份；坏了就用上次打开时的备份。第二个是说用了备份。
/// 坏文件留成 .bad，不直接覆盖。
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> (T, bool) {
    let old = path.with_extension("old");
    let read = |p: &Path| fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok().map(|t| (t, b)));
    if let Some((good, bytes)) = read(path) {
        // 几 MB 的曲库写一遍也要几毫秒，不耽误打开。写的是刚刚确认能读的内容，不再去读一遍文件：
        // 那时文件可能已经变了，坏的会盖掉好的备份
        let tmp = path.with_extension("copy");
        std::thread::spawn(move || {
            let _ = fs::write(&tmp, bytes).and_then(|_| fs::rename(tmp, old));
        });
        return (good, false);
    }
    if path.exists() {
        let _ = fs::rename(path, path.with_extension("bad"));
    } else if !old.exists() {
        return (T::default(), false);
    }
    read(&old).map_or_else(
        || (T::default(), false),
        |(t, _)| {
            // 放回原处，下次打开就不用再恢复一遍
            let _ = fs::copy(&old, path);
            (t, true)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_file_falls_back_to_the_last_good_one() {
        let p = std::env::temp_dir().join(format!("taoyin-store-{}.json", std::process::id()));
        let old = p.with_extension("old");
        save(&p, &vec![1, 2, 3]).unwrap();
        assert_eq!(load::<Vec<i32>>(&p), (vec![1, 2, 3], false));
        for _ in 0..100 {
            if old.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for broken in [&b"[1,2"[..], b"", &[0u8; 64]] {
            fs::write(&p, broken).unwrap();
            assert_eq!(load::<Vec<i32>>(&p), (vec![1, 2, 3], true));
            assert!(p.with_extension("bad").exists());
            assert_eq!(load::<Vec<i32>>(&p), (vec![1, 2, 3], false));
        }
        // 文件整个不见了也一样
        fs::remove_file(&p).unwrap();
        assert_eq!(load::<Vec<i32>>(&p), (vec![1, 2, 3], true));
        std::thread::sleep(std::time::Duration::from_millis(50));
        fs::remove_file(&old).unwrap();
        fs::remove_file(&p).unwrap();
        assert_eq!(load::<Vec<i32>>(&p), (vec![], false));
        let _ = fs::remove_file(p.with_extension("bad"));
    }
}
