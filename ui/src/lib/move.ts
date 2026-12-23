import { cubicOut } from 'svelte/easing';
import { flushSync } from 'svelte';
import { still, type Track } from './player.svelte';
import { crossfade } from 'svelte/transition';

/** 封面在底部卡片和大图之间飞过去。 */
export const [coverOut, coverIn] = crossfade({
  duration: 420,
  easing: (t) => 1 - Math.pow(1 - t, 4),
  fallback: () => ({ duration: 220, easing: cubicOut, css: (t) => `opacity:${t}` }),
});

/** 封面换没换：同一张专辑里切歌时封面不动，换了专辑才过渡。 */
export const artKey = (t: Track) => t.cover ?? (t.album || t.title);

const settle = (t: number) => 1 - Math.cos(t * Math.PI * 1.5) * Math.exp(-5 * t);
/** 新封面从略小弹到位，旧封面略微放大着淡出。 */
export const faceIn = (_: Element) => ({ duration: 620, css: (t: number) => `opacity:${Math.min(1, t * 3)};transform:scale(${0.93 + 0.07 * settle(t)})` });
export const faceOut = (_: Element) => ({ duration: 260, easing: cubicOut, css: (t: number) => `opacity:${t};transform:scale(${1.03 - 0.03 * t})` });

/** 让 el 从另一个位置飞过来：专辑封面从格子里长成大图，返回时再缩回去。 */
export function flyFrom(el: Element, from: DOMRect) {
  const to = el.getBoundingClientRect();
  if (still() || !to.width) return;
  const [dx, dy, k] = [from.left - to.left, from.top - to.top, from.width / to.width];
  el.animate([{ transformOrigin: '0 0', transform: `translate(${dx}px,${dy}px) scale(${k})` }, { transformOrigin: '0 0', transform: 'none' }], {
    duration: 440,
    easing: 'cubic-bezier(0.2, 0.9, 0.25, 1)',
  });
}

/** 换深浅色：新颜色从按下的地方像墨一样洇开。老系统没有这个能力，就直接换。 */
export function spread(at: { x: number; y: number }, change: () => void) {
  const doc = document as Document & { startViewTransition?: (f: () => void) => { ready: Promise<void> } };
  if (!doc.startViewTransition || still()) return change();
  void doc
    .startViewTransition(() => flushSync(change))
    .ready.then(() => {
      const r = Math.hypot(Math.max(at.x, innerWidth - at.x), Math.max(at.y, innerHeight - at.y));
      document.documentElement.animate(
        { clipPath: [`circle(0 at ${at.x}px ${at.y}px)`, `circle(${r}px at ${at.x}px ${at.y}px)`] },
        { duration: 520, easing: 'cubic-bezier(0.3, 0.7, 0.2, 1)', pseudoElement: '::view-transition-new(root)' },
      );
    })
    .catch(() => {});
}
