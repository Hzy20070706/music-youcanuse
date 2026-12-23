// 快捷键表：主界面按它做事，快捷键页按它画，也在那里改
import type { Key } from './lang.svelte';
import { mac } from './os';
import { player } from './player.svelte';

export type Action =
  | 'play' | 'back' | 'forward' | 'previous' | 'next' | 'louder' | 'softer' | 'mute' | 'shuffle' | 'repeat' | 'love'
  | 'find' | 'findSlash' | 'reveal' | 'undo' | 'add' | 'side' | 'queue' | 'now' | 'lyrics' | 'sound' | 'mini' | 'settings' | 'help'
  | 'slower' | 'faster' | 'loop' | 'radio';

/** 动作、说明、默认按键。mod 在 Mac 上是 ⌘，别处是 Ctrl */
export const ACTIONS: [Action, Key, string][] = [
  ['play', '播放、暂停', 'space'],
  ['back', '后退，按住会加快', 'arrowleft'],
  ['forward', '前进，按住会加快', 'arrowright'],
  ['previous', '上一首', 'mod+arrowleft'],
  ['next', '下一首', 'mod+arrowright'],
  ['louder', '大声一点', 'arrowup'],
  ['softer', '小声一点', 'arrowdown'],
  ['mute', '静音', 'm'],
  ['shuffle', '随机播放', 's'],
  ['repeat', '循环', 'r'],
  ['love', '喜欢正在放的歌', 'l'],
  ['radio', '接着放相似的歌', 'g'],
  ['loop', 'A-B 反复：定起点、定终点、取消', 'a'],
  ['slower', '放慢一点', '['],
  ['faster', '放快一点', ']'],
  ['find', '搜索', 'mod+f'],
  ['findSlash', '搜索', '/'],
  ['reveal', '回到正在放的歌', 'mod+l'],
  ['undo', '撤销移出、清空', 'mod+z'],
  ['add', '添加文件夹', 'mod+o'],
  ['side', '收起、展开侧栏', 'mod+b'],
  ['now', '正在播放', 'n'],
  ['lyrics', '歌词', 'y'],
  ['queue', '播放队列', 'q'],
  ['sound', '声音', 'e'],
  ['mini', '迷你窗口', 'mod+shift+m'],
  ['settings', '设置', 'mod+,'],
  ['help', '快捷键和手势', '?'],
];

/** 按下的键写成一串：mod+shift+f */
export function chord(e: KeyboardEvent): string {
  // 按物理键位认字母，切到中文输入法也一样能用
  const k = /^Key[A-Z]$/.test(e.code) ? e.code[3].toLowerCase() : e.key === ' ' ? 'space' : e.key.toLowerCase();
  const main = mac ? e.metaKey : e.ctrlKey;
  // 打出来的符号本身就含着 Shift，不重复记
  const shift = e.shiftKey && (k.length > 1 || /[a-z]/.test(k));
  return `${main ? 'mod+' : ''}${e.altKey ? 'alt+' : ''}${shift ? 'shift+' : ''}${k}`;
}

export const keyOf = (a: Action) => player.prefs.keys[a] ?? ACTIONS.find((x) => x[0] === a)![2];
export const actionOf = (c: string): Action | undefined => ACTIONS.find(([a]) => keyOf(a) === c)?.[0];

const NAMES: Record<string, string> = { arrowleft: '←', arrowright: '→', arrowup: '↑', arrowdown: '↓', escape: 'Esc', enter: '↵', backspace: '⌫', delete: '⌦' };
/** 给人看的写法：⌘F 或 Ctrl+F */
export function shown(c: string, space = 'Space') {
  const parts = c.split('+').filter(Boolean);
  if (c.endsWith('++') || c === '+') parts.push('+');
  const last = parts.pop() ?? '';
  const name = last === 'space' ? space : (NAMES[last] ?? (last.length === 1 ? last.toUpperCase() : last[0]?.toUpperCase() + last.slice(1)));
  const mods = parts.map((p) => (mac ? { mod: '⌘', alt: '⌥', shift: '⇧' } : { mod: 'Ctrl+', alt: 'Alt+', shift: 'Shift+' })[p] ?? '');
  return mods.join('') + name;
}
/** 界面提示里跟在名字后面的那串 */
export const hint = (a: Action) => shown(keyOf(a));
