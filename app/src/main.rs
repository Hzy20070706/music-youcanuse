//! 窗口外壳：把界面的命令转给核心，把核心的事件转给界面和系统的“正在播放”。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod media;

use std::{
    collections::HashMap,
    path::{Path, PathBuf, MAIN_SEPARATOR},
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        Mutex,
    },
    time::Duration,
};
use taoyin_core::{library::EXTENSIONS, Cmd, Engine, Event};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// 界面翻译好的词：原文 → 现在的语言。菜单、托盘和选择框用
type Words = HashMap<String, String>;

/// 双击音乐文件打开陶音时，Mac 会在程序准备好之前就把文件送来，先放在这里
static EARLY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// 太大的事件先放在这里，等界面来取
static BIG: Mutex<Vec<(u32, &'static str, String)>> = Mutex::new(Vec::new());

#[derive(Clone, serde::Serialize)]
struct Later {
    kind: &'static str,
    id: u32,
}

/// 界面来取一份大的。过了时的取不到，后面总有更新的一份。
#[tauri::command]
fn take(id: u32) -> tauri::ipc::Response {
    let text = BIG.lock().ok().and_then(|b| b.iter().find(|x| x.0 == id).map(|x| x.2.clone()));
    tauri::ipc::Response::new(text.unwrap_or_else(|| "null".into()))
}

fn open(app: &AppHandle, paths: Vec<PathBuf>) {
    match app.try_state::<Shared>() {
        _ if paths.is_empty() => {}
        Some(shared) => shared.send(Cmd::Open { paths }),
        None => {
            if let Ok(mut early) = EARLY.lock() {
                early.extend(paths);
            }
        }
    }
}

struct Shared {
    engine: Mutex<Engine>,
    media: media::Media,
    words: Mutex<Words>,
    /// Windows 上点 × 是收起还是退出
    tray: AtomicBool,
    /// 界面画好第一屏了
    ready: AtomicBool,
    /// 变成迷你窗之前多大、在哪
    before: Mutex<Option<(LogicalSize<f64>, LogicalPosition<f64>)>>,
}

impl Shared {
    fn send(&self, cmd: Cmd) {
        if let Ok(engine) = self.engine.lock() {
            let _ = engine.sender().send(cmd);
        }
    }

    fn say(&self, zh: &str) -> String {
        self.words.lock().ok().and_then(|w| w.get(zh).cloned()).unwrap_or_else(|| zh.to_string())
    }
}

#[tauri::command]
fn send(shared: State<Shared>, cmd: Cmd) {
    shared.send(cmd);
}

/// 弹出系统的选择框。音乐选好后直接交给核心导入；图片和歌单把路径还给界面。
#[tauri::command]
async fn pick(app: AppHandle, what: String) -> Option<PathBuf> {
    let shared = app.state::<Shared>();
    let dialog = app.dialog().file();
    let one = |p: Option<tauri_plugin_dialog::FilePath>| p.and_then(|p| p.into_path().ok());
    let picked = match what.as_str() {
        "image" => return one(dialog.set_title(shared.say("选择图片")).add_filter("JPG, PNG", &["jpg", "jpeg", "png"]).blocking_pick_file()),
        "list" => return one(dialog.set_title(shared.say("选择歌单文件")).add_filter("M3U", &["m3u", "m3u8"]).blocking_pick_file()),
        "opml" => return one(dialog.set_title(shared.say("选择订阅列表")).add_filter("OPML", &["opml", "xml"]).blocking_pick_file()),
        "into" => return one(dialog.set_title(shared.say("选择存放的文件夹")).blocking_pick_folder()),
        "folder" => dialog.set_title(shared.say("选择音乐文件夹")).blocking_pick_folders(),
        _ => dialog.set_title(shared.say("选择音乐文件")).add_filter(shared.say("音乐"), EXTENSIONS).blocking_pick_files(),
    };
    let paths: Vec<PathBuf> = picked.unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok()).collect();
    if !paths.is_empty() {
        shared.send(Cmd::Import { paths });
    }
    None
}

/// 把一份歌单存成 M3U。
#[tauri::command]
async fn export(app: AppHandle, ids: Vec<u32>, name: String) {
    let shared = app.state::<Shared>();
    let to = app.dialog().file().set_title(shared.say("导出歌单")).set_file_name(format!("{}.m3u8", safe(&name))).add_filter("M3U", &["m3u8"]).blocking_save_file();
    if let Some(path) = to.and_then(|p| p.into_path().ok()) {
        shared.send(Cmd::ListExport { ids, path });
    }
}

/// 把订的播客存成一份列表，别的播客软件也读得了。
#[tauri::command]
async fn feeds(app: AppHandle) {
    let shared = app.state::<Shared>();
    let to = app.dialog().file().set_title(shared.say("存一份订阅列表")).set_file_name("podcasts.opml").add_filter("OPML", &["opml"]).blocking_save_file();
    if let Some(path) = to.and_then(|p| p.into_path().ok()) {
        shared.send(Cmd::PodWrite { path });
    }
}

/// 把一张图片存到用户选的地方。没选是 None，存不下是 false。
#[tauri::command]
async fn picture(app: AppHandle, name: String, png: Vec<u8>) -> Option<bool> {
    let shared = app.state::<Shared>();
    let to = app.dialog().file().set_title(shared.say("存成图片")).set_file_name(format!("{}.png", safe(&name))).add_filter("PNG", &["png"]).blocking_save_file();
    let path = to.and_then(|p| p.into_path().ok())?;
    Some(std::fs::write(path, png).is_ok())
}

fn safe(name: &str) -> String {
    name.chars().map(|c| if "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect()
}

/// 封面所在的文件夹，界面据此拼出图片地址。
#[tauri::command]
fn covers(app: AppHandle) -> Option<String> {
    let dir = app.path().app_local_data_dir().ok()?.join("covers");
    Some(format!("{}{MAIN_SEPARATOR}", dir.display()))
}

/// 在访达或资源管理器里指出这个文件；没给就打开陶音自己的数据文件夹。
#[tauri::command]
fn show(app: AppHandle, path: Option<PathBuf>) {
    let Some(dir) = app.path().app_local_data_dir().ok() else { return };
    let target = path.as_deref().unwrap_or(&dir);
    let _ = reveal(target, path.is_some()).spawn();
}

fn reveal(target: &Path, file: bool) -> Command {
    if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        if file {
            c.arg("-R");
        }
        c.arg(target);
        c
    } else if cfg!(windows) {
        let mut c = Command::new("explorer");
        // 资源管理器把逗号当分隔，路径里有逗号就会打开错的地方，所以自己加引号
        #[cfg(windows)]
        std::os::windows::process::CommandExt::raw_arg(&mut c, format!("{}\"{}\"", if file { "/select," } else { "" }, target.display()));
        let _ = &mut c;
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(if file { target.parent().unwrap_or(target) } else { target });
        c
    }
}

/// Windows 的标题栏跟着界面换成同一种底色。其他系统不需要。
#[tauri::command]
fn look(window: WebviewWindow, dark: bool) {
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        use windows_sys::Win32::Graphics::Dwm::*;
        // 颜色是 0x00BBGGRR。Windows 10 不认识后两项，会自动忽略
        let (paper, ink) = if dark { (0x0015_1718u32, 0x00e8_f0f3u32) } else { (0x00e8_f0f5, 0x0013_1414) };
        for (what, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32),
            (DWMWA_CAPTION_COLOR, paper),
            (DWMWA_TEXT_COLOR, ink),
        ] {
            unsafe { DwmSetWindowAttribute(hwnd.0 as _, what as u32, (&raw const value).cast(), 4) };
        }
    }
    let _ = (window, dark);
}

/// 界面画好第一屏再显示窗口，启动时不闪白。
#[tauri::command]
fn ready(window: WebviewWindow, shared: State<Shared>) {
    shared.ready.store(true, Relaxed);
    let _ = window.show();
    let _ = window.set_focus();
}

/// 换了语言：窗口标题、菜单和托盘跟着换。
#[tauri::command]
fn speak(app: AppHandle, words: Words) {
    let shared = app.state::<Shared>();
    if let Ok(mut w) = shared.words.lock() {
        *w = words;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        #[cfg(target_os = "macos")]
        if let Ok(menu) = menu(&handle) {
            let _ = handle.set_menu(menu);
        }
        #[cfg(any(windows, target_os = "macos"))]
        tray(&handle);
        if let Some(w) = handle.get_webview_window("main") {
            let _ = w.set_title(&handle.state::<Shared>().say("陶音"));
        }
    });
}

/// 整个界面放大或缩小。
#[tauri::command]
fn zoom(window: WebviewWindow, to: f64) {
    let _ = window.set_zoom(to.clamp(0.7, 1.6));
}

/// 缩成一条小窗，浮在别的窗口上面；再点一次变回来。
#[tauri::command]
fn mini(app: AppHandle, on: bool) {
    let Some(w) = app.get_webview_window("main") else { return };
    // 最后一次点的是要大还是要小
    static WANT: AtomicBool = AtomicBool::new(false);
    WANT.store(on, Relaxed);
    // 全屏时先退出来，等动画走完再缩：不然记下的是全屏那么大，缩小和置顶也会被系统盖掉
    if on && w.is_fullscreen().unwrap_or(false) {
        let _ = w.set_fullscreen(false);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            let again = app.clone();
            let _ = app.run_on_main_thread(move || {
                // 等的时候又点回来了，就不缩了
                if WANT.load(Relaxed) {
                    resize(&again, true);
                }
            });
        });
        return;
    }
    resize(&app, on);
}

fn resize(app: &AppHandle, on: bool) {
    let Some(w) = app.get_webview_window("main") else { return };
    let shared = app.state::<Shared>();
    let Ok(mut before) = shared.before.lock() else { return };
    let scale = w.scale_factor().unwrap_or(1.0);
    if on && before.is_none() {
        let size = w.inner_size().map(|s| s.to_logical(scale)).unwrap_or(LogicalSize::new(1120.0, 740.0));
        let at = w.outer_position().map(|p| p.to_logical(scale)).unwrap_or(LogicalPosition::new(80.0, 80.0));
        *before = Some((size, at));
        let _ = w.unmaximize();
        let small = LogicalSize::new(400.0, if cfg!(target_os = "macos") { 154.0 } else { 132.0 });
        let _ = w.set_min_size(Some(small));
        let _ = w.set_size(small);
        let _ = w.set_always_on_top(true);
    } else if !on {
        if let Some((size, at)) = before.take() {
            let _ = w.set_always_on_top(false);
            let _ = w.set_size(size);
            let _ = w.set_position(at);
            let _ = w.set_min_size(Some(LogicalSize::new(640.0, 520.0)));
        }
    }
}

/// 桌面歌词：一条浮在最上面的小窗，只写正在唱的两行。
#[tauri::command]
async fn strip(app: AppHandle, on: bool) {
    if let Some(w) = app.get_webview_window("strip") {
        if !on {
            let _ = w.destroy();
        }
        return;
    }
    if !on {
        return;
    }
    let (wide, high) = (680.0, 92.0);
    let mut b = WebviewWindowBuilder::new(&app, "strip", WebviewUrl::App("index.html".into()))
        .title("陶音")
        .initialization_script("window.__STRIP__ = true")
        .inner_size(wide, high)
        .min_inner_size(320.0, 64.0)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Mac 上不在前台的窗口，第一下点击默认只是激活；歌词条要一点就有反应，换桌面也跟着
        .accept_first_mouse(true)
        .visible_on_all_workspaces(true)
        .focused(false);
    // 放在主屏幕底部中间
    if let Ok(Some(m)) = app.primary_monitor() {
        let s = m.size().to_logical::<f64>(m.scale_factor());
        b = b.position((s.width - wide) / 2.0, s.height - high - 96.0);
    }
    if let Ok(w) = b.build() {
        let handle = app.clone();
        w.on_window_event(move |e| {
            if matches!(e, WindowEvent::Destroyed) {
                let _ = handle.emit_to("main", "strip", false);
            }
        });
    }
}

/// 全局快捷键：在别的程序里也能按。别的程序占用了的，就少那一个。
#[tauri::command]
fn global(app: AppHandle, on: bool) -> usize {
    let keys = app.global_shortcut();
    let _ = keys.unregister_all();
    if !on {
        return 0;
    }
    let all: [(&str, fn() -> Cmd); 6] = [
        ("CmdOrCtrl+Alt+Space", || Cmd::Toggle),
        ("CmdOrCtrl+Alt+Right", || Cmd::Next),
        ("CmdOrCtrl+Alt+Left", || Cmd::Previous),
        ("CmdOrCtrl+Alt+Up", || Cmd::VolumeBy { by: 0.05 }),
        ("CmdOrCtrl+Alt+Down", || Cmd::VolumeBy { by: -0.05 }),
        ("CmdOrCtrl+Alt+L", || Cmd::LoveCurrent),
    ];
    all.iter()
        .filter(|(key, cmd)| {
            let cmd = *cmd;
            keys.on_shortcut(*key, move |app, _, e| {
                if e.state() == ShortcutState::Pressed {
                    app.state::<Shared>().send(cmd());
                }
            })
            .is_ok()
        })
        .count()
}

/// 命令行或“用陶音打开”带进来的文件。
fn files(args: impl Iterator<Item = String>) -> Vec<PathBuf> {
    args.skip(1).filter(|a| !a.starts_with('-')).map(PathBuf::from).filter(|p| p.exists()).collect()
}

/// 另一份陶音正开着（比如下载文件夹和“应用程序”里各有一份）：说一声就退出，不去碰数据。
fn already_open() -> ! {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", "display alert \"陶音已经开着\" message \"请用已经打开的那一个。Taoyin is already open.\""])
        .spawn();
    std::process::exit(0)
}

fn main() {
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
        wake(app);
        open(app, files(args.into_iter()));
    }));
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![send, take, pick, export, feeds, picture, covers, show, look, ready, speak, zoom, mini, strip, global])
        .setup(|app| {
            // Mac 上和原来是同一个位置；Windows 上是 %LOCALAPPDATA%，不跟着账号漫游
            let dir = app.path().app_local_data_dir()?;
            if !taoyin_core::store::claim(&dir) {
                already_open();
            }
            let handle = app.handle().clone();
            let engine = Engine::start(dir.clone(), move |event| {
                if let Event::Frame { .. } = event {
                    // 画面帧一秒二十几次，只给主窗口
                    let _ = handle.emit_to("main", "core", event);
                    return;
                }
                if let Some(shared) = handle.try_state::<Shared>() {
                    if let Event::Prefs(p) = &event {
                        shared.tray.store(p.tray, Relaxed);
                    }
                    shared.media.on_event(&handle, &event);
                }
                // 事件是当成一段脚本送进界面的，几 MB 的曲库这样送很占内存，大的改成让界面自己来取
                let Ok(text) = serde_json::to_string(&event) else { return };
                if text.len() < 1 << 18 {
                    let _ = handle.emit_str("core", text);
                    return;
                }
                static COUNT: AtomicU32 = AtomicU32::new(0);
                let n = COUNT.fetch_add(1, Relaxed);
                if let Ok(mut big) = BIG.lock() {
                    // 主窗口和歌词条都要来取，所以取走后不删。同一种只留最新两份，不同种的不能互相挤掉
                    let kind = match &event {
                        Event::Library { .. } => "library",
                        Event::Queue { .. } => "queue",
                        Event::Lists { .. } => "lists",
                        Event::Pods { .. } => "pods",
                        _ => "",
                    };
                    if big.iter().filter(|x| x.1 == kind).count() > 1 {
                        if let Some(i) = big.iter().position(|x| x.1 == kind) {
                            big.remove(i);
                        }
                    }
                    big.push((n, kind, text));
                }
                let _ = handle.emit("core", Later { kind: "big", id: n });
            });
            let media = media::Media::new(engine.sender(), dir.join("covers"), handle_of(app));
            app.manage(Shared {
                engine: Mutex::new(engine),
                media,
                words: Mutex::default(),
                tray: AtomicBool::new(false),
                ready: AtomicBool::new(false),
                before: Mutex::new(None),
            });
            put_back(app.handle(), &dir);
            let mut paths = files(std::env::args());
            if let Ok(mut early) = EARLY.lock() {
                paths.append(&mut early);
            }
            open(app.handle(), paths);
            #[cfg(target_os = "macos")]
            app.set_menu(menu(app.handle())?)?;
            // 窗口等界面画好才出现；万一界面没起来，也不能什么都看不到
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(6));
                if let Some(w) = handle.get_webview_window("main").filter(|_| !handle.state::<Shared>().ready.load(Relaxed)) {
                    let _ = w.show();
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            // 收起、关掉、切到别的程序时记一下窗口，下次还在老地方
            if matches!(event, WindowEvent::CloseRequested { .. } | WindowEvent::Focused(false)) {
                keep_place(window.app_handle());
            }
            // Mac 上点红色按钮只是收起窗口，音乐继续，退出用 ⌘Q；Windows 上点 × 就是退出，除非设置里选了收到托盘
            if let WindowEvent::CloseRequested { api, .. } = event {
                let tray = cfg!(windows) && window.state::<Shared>().tray.load(Relaxed);
                if cfg!(target_os = "macos") || tray {
                    api.prevent_close();
                    if window.is_fullscreen().unwrap_or(false) {
                        // Mac 全屏时直接收起会剩下一块黑屏，先退出全屏，等动画走完
                        let _ = window.set_fullscreen(false);
                        let w = window.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(900));
                            let _ = w.hide();
                        });
                    } else {
                        let _ = window.hide();
                    }
                } else if let Some(w) = window.app_handle().get_webview_window("strip") {
                    // 主窗口关了，歌词条也别留着
                    let _ = w.destroy();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("窗口启动失败");

    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => wake(app),
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            open(app, urls.iter().filter_map(|u| u.to_file_path().ok()).collect());
            if app.try_state::<Shared>().is_some() {
                wake(app);
            }
        }
        RunEvent::Exit => {
            keep_place(app);
            if let Ok(mut engine) = app.state::<Shared>().engine.lock() {
                engine.stop();
            }
        }
        _ => {}
    });
}

/// 窗口多大、在哪、是不是最大化
#[derive(serde::Serialize, serde::Deserialize)]
struct Place {
    size: (f64, f64),
    at: (f64, f64),
    max: bool,
}

fn keep_place(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let Ok(dir) = app.path().app_local_data_dir() else { return };
    // 迷你窗、全屏和最小化时的大小不算数
    let small = app.try_state::<Shared>().is_some_and(|s| s.before.lock().is_ok_and(|b| b.is_some()));
    if small || w.is_fullscreen().unwrap_or(false) || w.is_minimized().unwrap_or(false) || !w.is_visible().unwrap_or(false) {
        return;
    }
    let (Ok(size), Ok(at), Ok(scale)) = (w.inner_size(), w.outer_position(), w.scale_factor()) else { return };
    let (size, at) = (size.to_logical::<f64>(scale), at.to_logical::<f64>(scale));
    let max = w.is_maximized().unwrap_or(false);
    let file = dir.join("window.json");
    let old: Option<Place> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok());
    // 最大化时只记“最大化”，还原后的大小用以前记的
    let place = match old {
        Some(old) if max => Place { max, ..old },
        _ => Place { size: (size.width, size.height), at: (at.x, at.y), max },
    };
    let _ = serde_json::to_vec(&place).map(|b| std::fs::write(file, b));
}

fn put_back(app: &AppHandle, dir: &Path) {
    let Some(w) = app.get_webview_window("main") else { return };
    let Some(p) = std::fs::read(dir.join("window.json")).ok().and_then(|b| serde_json::from_slice::<Place>(&b).ok()) else { return };
    let (wide, high) = (p.size.0.clamp(640.0, 6000.0), p.size.1.clamp(520.0, 4000.0));
    // 上次的显示器可能已经拔了：标题栏至少要有一截在某块屏幕上，不然就用默认位置
    let seen = w.available_monitors().unwrap_or_default().iter().any(|m| {
        let (s, at) = (m.size().to_logical::<f64>(m.scale_factor()), m.position().to_logical::<f64>(m.scale_factor()));
        let across = (p.at.0 + wide).min(at.x + s.width) - p.at.0.max(at.x);
        across > 120.0 && p.at.1 >= at.y - 8.0 && p.at.1 < at.y + s.height - 60.0
    });
    let _ = w.set_size(LogicalSize::new(wide, high));
    if seen {
        let _ = w.set_position(LogicalPosition::new(p.at.0, p.at.1));
    }
    if p.max {
        let _ = w.maximize();
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn wake(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// 免安装的程序要先在自己的账号下登记名字，Windows 才肯显示它的通知。只在用户打开通知时写这一项。
#[cfg(windows)]
pub fn sign_in_for_notes() {
    use windows_sys::Win32::System::Registry::*;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name, value) = (wide("Software\\Classes\\AppUserModelId\\local.taoyin.player"), wide("DisplayName"), wide("陶音"));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) };
}

/// Windows 的媒体键要认窗口，其他系统不用。
fn handle_of(app: &tauri::App) -> Option<*mut std::ffi::c_void> {
    #[cfg(windows)]
    return app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0);
    #[cfg(not(windows))]
    {
        let _ = app;
        None
    }
}

/// 菜单栏或托盘里的小图标：看得到在放什么，也能切歌。
#[cfg(any(windows, target_os = "macos"))]
fn tray(app: &AppHandle) {
    use tauri::{
        menu::MenuBuilder,
        tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    };
    let shared = app.state::<Shared>();
    let menu = MenuBuilder::new(app)
        .text("toggle", shared.say("播放、暂停"))
        .text("next", shared.say("下一首"))
        .text("previous", shared.say("上一首"))
        .separator()
        .text("show", shared.say("打开陶音"))
        .text("quit", shared.say("退出陶音"))
        .build();
    let Ok(menu) = menu else { return };
    if let Some(t) = app.tray_by_id("taoyin") {
        let _ = t.set_menu(Some(menu));
        return;
    }
    let mut b = TrayIconBuilder::with_id("taoyin").menu(&menu).tooltip("陶音").show_menu_on_left_click(cfg!(target_os = "macos"));
    // Mac 菜单栏要单色的，跟着深浅变；Windows 托盘用彩色的
    #[cfg(target_os = "macos")]
    if let Ok(icon) = tauri::image::Image::from_bytes(include_bytes!("../icons/bar.png")) {
        b = b.icon_templated(icon);
    }
    #[cfg(windows)]
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    let _ = b
        .on_menu_event(|app, e| {
            let shared = app.state::<Shared>();
            match e.id().as_ref() {
                "toggle" => shared.send(Cmd::Toggle),
                "next" => shared.send(Cmd::Next),
                "previous" => shared.send(Cmd::Previous),
                "show" => wake(app),
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = e {
                wake(tray.app_handle());
            }
        })
        .build(app);
}

#[cfg(target_os = "macos")]
fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{AboutMetadata, MenuBuilder, SubmenuBuilder};
    let shared = app.state::<Shared>();
    let say = |s: &str| shared.say(s);
    let about = AboutMetadata { name: Some(say("陶音")), version: Some(env!("CARGO_PKG_VERSION").into()), ..Default::default() };
    let main = SubmenuBuilder::new(app, say("陶音"))
        .about_with_text(say("关于陶音"), Some(about))
        .separator()
        .hide_with_text(say("隐藏陶音"))
        .hide_others_with_text(say("隐藏其他"))
        .show_all_with_text(say("全部显示"))
        .separator()
        .quit_with_text(say("退出陶音"))
        .build()?;
    let edit = SubmenuBuilder::new(app, say("编辑"))
        .undo_with_text(say("撤销"))
        .redo_with_text(say("重做"))
        .separator()
        .cut_with_text(say("剪切"))
        .copy_with_text(say("拷贝"))
        .paste_with_text(say("粘贴"))
        .select_all_with_text(say("全选"))
        .build()?;
    let window = SubmenuBuilder::new(app, say("窗口"))
        .minimize_with_text(say("最小化"))
        .fullscreen_with_text(say("进入全屏"))
        .close_window_with_text(say("关闭窗口"))
        .build()?;
    MenuBuilder::new(app).items(&[&main, &edit, &window]).build()
}
