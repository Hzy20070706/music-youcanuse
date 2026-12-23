//! 设置。都在这一个结构里，存进 prefs.json；没写的用默认值。

use crate::shape::Tone;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    /// system、zh-Hans、zh-Hant、en、ja
    pub language: String,
    pub tone: Tone,
    /// 响度对齐：off、track、album
    pub level: String,
    /// 两首歌叠着过渡几秒，0 是不叠，只做无缝
    pub fade: f64,
    /// 跳过歌头歌尾的静音
    pub trim: bool,
    pub speed: f64,
    /// 听播客时的快慢，和听歌分开记
    pub talk_speed: f64,
    /// 升降几个半音
    pub pitch: f64,
    /// 队列放完接着放相似的
    pub autoplay: bool,
    /// 很长的音频（有声书、混音）从上次停的地方接着放
    pub resume: bool,
    /// 用哪个输出设备，空的跟系统走
    pub device: String,
    /// 在后台听曲库里的歌，算节奏和音色
    pub listen: bool,
    /// 记收听记录
    pub history: bool,
    /// 允许在点“上网找”的时候联网查歌词和封面
    pub online: bool,
    /// 听完的播客，下次打开时把下载的文件删掉
    pub tidy: bool,
    /// 歌词：字号、写法（as、hans、hant）、显不显示翻译
    pub lyric_size: f64,
    pub lyric_script: String,
    pub lyric_also: bool,
    /// 界面字号，1 是原样
    pub zoom: f64,
    /// 主色：clay、moss、lake、plum、gold
    pub accent: String,
    /// 正在播放页的画面：rings、disc、plain
    pub face: String,
    /// 换歌时发系统通知
    pub notify: bool,
    /// 全局快捷键
    pub global: bool,
    /// Windows 上点 × 收到托盘，不退出
    pub tray: bool,
    /// 哪年出生，0 是没填。只用来找十几岁时的歌
    pub born: u32,
    /// 自己改过的快捷键：动作 → 按键
    pub keys: HashMap<String, String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            language: "system".into(),
            tone: Tone::default(),
            level: "off".into(),
            fade: 0.0,
            trim: false,
            speed: 1.0,
            talk_speed: 1.0,
            pitch: 0.0,
            autoplay: false,
            resume: true,
            device: String::new(),
            listen: true,
            history: true,
            online: false,
            tidy: false,
            lyric_size: 1.0,
            lyric_script: "as".into(),
            lyric_also: true,
            zoom: 1.0,
            accent: "clay".into(),
            face: "rings".into(),
            notify: false,
            global: false,
            tray: false,
            born: 0,
            keys: HashMap::new(),
        }
    }
}

impl Prefs {
    /// 只改给出的几项。不认识或写错的当没给。
    pub fn merge(&self, change: serde_json::Map<String, serde_json::Value>) -> Prefs {
        let Ok(serde_json::Value::Object(mut all)) = serde_json::to_value(self) else { return self.clone() };
        all.extend(change);
        let mut p: Prefs = serde_json::from_value(all.into()).unwrap_or_else(|_| self.clone());
        p.speed = p.speed.clamp(0.5, 2.0);
        p.talk_speed = p.talk_speed.clamp(0.5, 2.0);
        p.pitch = p.pitch.clamp(-6.0, 6.0);
        p.fade = p.fade.clamp(0.0, 12.0);
        p.zoom = p.zoom.clamp(0.85, 1.4);
        p
    }
}
