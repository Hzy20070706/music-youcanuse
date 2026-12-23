// 界面语言。原文是简体中文，译文都在 words.ts 里，一句一行
import { words } from './words';

export type Key = keyof typeof words;
export const LANGS = { 'zh-Hans': '简体中文', 'zh-Hant': '繁體中文', en: 'English', ja: '日本語' } as const;
export type Lang = keyof typeof LANGS;
const COLUMN = { 'zh-Hant': 0, en: 1, ja: 2 } as const;

/** 系统用的是哪种语言；不在这四种里的用英文 */
function native(): Lang {
  for (const l of navigator.languages) {
    if (/^zh/i.test(l)) return /hant|tw|hk|mo/i.test(l) ? 'zh-Hant' : 'zh-Hans';
    if (/^ja/i.test(l)) return 'ja';
    if (/^en/i.test(l)) return 'en';
  }
  return 'en';
}

class Speech {
  now = $state<Lang>('zh-Hans');
  set(to: string) {
    this.now = to in LANGS ? (to as Lang) : native();
    document.documentElement.lang = this.now;
    // 下次打开时，设置还没读到之前就先用这个，免得闪一下
    localStorage.setItem('lang', to);
  }
}
export const speech = new Speech();
speech.set(localStorage.getItem('lang') ?? 'system');

/** 一句话在现在的语言里怎么说。{0} 是第一个空；{0|song|songs} 按数量挑单数或复数 */
export function t(key: Key, ...fill: (string | number)[]): string {
  // 中文里同一个词、别的语言里要分开说的，原文后面加 #1
  const say = speech.now === 'zh-Hans' ? key.replace('#1', '') : words[key][COLUMN[speech.now]];
  if (!fill.length) return say;
  const han = /[\u4e00-\u9fff]/;
  const latin = /[A-Za-z0-9]/;
  return say.replace(/\{(\d)(?:\|([^|}]*)\|([^}]*))?\}/g, (hole, i, one, many, at: number) => {
    const it = String(fill[+i]);
    if (one !== undefined) return `${it} ${Number(it) === 1 ? one : many}`;
    // 汉字和字母数字挨着时隔开一点：你常听 Neon Harbor，都是电子
    if (!speech.now.startsWith('zh')) return it;
    const before = han.test(say[at - 1] ?? '') && latin.test(it[0] ?? '') ? ' ' : '';
    const after = han.test(say[at + hole.length] ?? '') && latin.test(it.at(-1) ?? '') ? ' ' : '';
    return before + it + after;
  });
}

/** 整张表在现在的语言里的样子，菜单和选择框用 */
export const table = (keys: Key[]) => Object.fromEntries(keys.map((k) => [k, t(k)]));

/** 按现在的语言排先后 */
let cache: { l: Lang; c: Intl.Collator } | null = null;
export function collate(a: string, b: string) {
  if (cache?.l !== speech.now) cache = { l: speech.now, c: new Intl.Collator(speech.now, { numeric: true, sensitivity: 'base' }) };
  return cache.c.compare(a, b);
}

/** 1970 年以来的秒数 → 几月几号 */
export const day = (secs: number) => new Date(secs * 1000).toLocaleDateString(speech.now, { year: 'numeric', month: 'short', day: 'numeric' });

/** 年 × 12 + 月（从 0 数）→ 九月；隔了一年以上的带上年份 */
export function month(m: number) {
  const now = new Date();
  const far = now.getFullYear() * 12 + now.getMonth() - m > 11;
  return new Date(Math.floor(m / 12), m % 12, 1).toLocaleDateString(speech.now, { month: 'long', year: far ? 'numeric' : undefined });
}

/** 日子写成人看的样子：今天、昨天、几月几日，不是今年的带上年份 */
export function when(secs: number) {
  const [d, now] = [new Date(secs * 1000), new Date()];
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const ago = Math.round((start(now) - start(d)) / 86400000);
  if (ago === 0) return t('今天#1');
  if (ago === 1) return t('昨天#1');
  return d.toLocaleDateString(speech.now, { month: 'short', day: 'numeric', year: d.getFullYear() === now.getFullYear() ? undefined : 'numeric' });
}
