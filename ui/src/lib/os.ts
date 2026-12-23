// 不同系统的习惯：快捷键写法、标题栏留白、能不能拖窗口
const ua = navigator.userAgent;
export const os = ua.includes('Mac') ? 'mac' : ua.includes('Windows') ? 'windows' : 'linux';
export const mac = os === 'mac';
document.documentElement.dataset.os = os;

/** 快捷键的写法：Mac 是 ⌘F，别处是 Ctrl+F */
export const combo = (key: string) => (mac ? `⌘${key}` : `Ctrl+${key}`);
/** 主修饰键；Alt 一起按下时不算，免得和 AltGr 打架 */
export const mod = (e: KeyboardEvent) => (mac ? e.metaKey : e.ctrlKey && !e.altKey);
/** Mac 的标题栏是透明的，页面顶部要能拖动窗口；其他系统有自己的标题栏 */
export const drag = mac ? { 'data-tauri-drag-region': '' } : {};
