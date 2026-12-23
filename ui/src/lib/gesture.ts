// 手势：鼠标或手指拖动、触控板双指滑动，都归成同一种“平移”
type Axis = 'x' | 'y';
type Pan = {
  /** 各方向滑多远算数；没写的方向不响应 */
  limit: Partial<Record<Axis, number>>;
  /** 触控板和滚轮响应哪些方向，默认和 limit 一样 */
  wheel?: string;
  /** false 表示不响应按住拖动 */
  pointer?: boolean;
  move: (axis: Axis, d: number) => void;
  /** dir 是滑过去的方向；0 表示没滑够，该弹回去 */
  done: (axis: Axis, dir: -1 | 0 | 1) => void;
};

export const pan = (o: Pan) => (el: HTMLElement) => {
  const has = (a: Axis) => o.limit[a] !== undefined;
  const wheelAxes = o.wheel ?? Object.keys(o.limit).join('');

  // ---- 按住拖
  let from: { x: number; y: number; id: number } | null = null;
  let axis: Axis | null = null;
  let speed = 0;
  let last = { v: 0, t: 0 };
  const down = (e: PointerEvent) => {
    if (e.button || !e.isPrimary || (e.target as Element).closest('.slider, [data-k], input')) return;
    from = { x: e.clientX, y: e.clientY, id: e.pointerId };
    axis = null;
    // 甩得快时，第一下移动就可能已经到了元素外面，所以在窗口上听
    addEventListener('pointermove', drag);
    addEventListener('pointerup', up);
    addEventListener('pointercancel', up);
  };
  const quiet = () => {
    removeEventListener('pointermove', drag);
    removeEventListener('pointerup', up);
    removeEventListener('pointercancel', up);
  };
  const drag = (e: PointerEvent) => {
    if (!from || e.pointerId !== from.id) return;
    const d = { x: e.clientX - from.x, y: e.clientY - from.y };
    if (!axis) {
      if (Math.hypot(d.x, d.y) < 7) return;
      axis = Math.abs(d.x) > Math.abs(d.y) ? 'x' : 'y';
      if (!has(axis)) {
        from = axis = null;
        return quiet();
      }
      el.setPointerCapture(e.pointerId);
    }
    const t = performance.now();
    if (t > last.t) speed = speed * 0.4 + ((d[axis] - last.v) / (t - last.t)) * 0.6;
    last = { v: d[axis], t };
    o.move(axis, d[axis]);
  };
  const up = (e: PointerEvent) => {
    if (!from || e.pointerId !== from.id) return;
    quiet();
    if (axis) {
      const d = last.v;
      // 滑得够远，或者轻轻一甩，都算
      const flick = Math.abs(speed) > 0.55 && Math.abs(d) > 22 && speed * d > 0 && performance.now() - last.t < 60;
      const far = Math.abs(d) >= o.limit[axis]!;
      o.done(axis, e.type === 'pointerup' && (far || flick) ? (Math.sign(d) as -1 | 1) : 0);
      // 拖完松手不能再算一次点击
      const eat = (c: Event) => c.stopPropagation();
      el.addEventListener('click', eat, { capture: true, once: true });
      setTimeout(() => el.removeEventListener('click', eat, true), 0);
    }
    from = axis = null;
    speed = 0;
    last = { v: 0, t: 0 };
  };

  // ---- 双指滑。浏览器不告诉我们手指什么时候离开，停顿一下就当离开
  let sum = 0;
  let way: Axis | null = null;
  let idle = 0;
  let spent = false;
  const wheel = (e: WheelEvent) => {
    if (e.ctrlKey) return;
    clearTimeout(idle);
    idle = window.setTimeout(() => {
      if (way && !spent) o.done(way, 0);
      way = null;
      sum = 0;
      spent = false;
    }, 130);
    const dir: Axis = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? 'x' : 'y';
    way ??= wheelAxes.includes(dir) ? dir : null;
    if (!way) return;
    e.preventDefault();
    if (spent) return; // 已经算过一次，剩下的是惯性
    // 内容跟着手指走；普通滚轮一格很大，压到 40，要连着滚几格才算数
    const step = -(way === 'x' ? e.deltaX : e.deltaY) * (e.deltaMode === 1 ? 16 : 1);
    sum += Math.max(-40, Math.min(40, step));
    if (Math.abs(sum) >= o.limit[way]!) {
      spent = true;
      o.done(way, Math.sign(sum) as -1 | 1);
    } else o.move(way, sum);
  };

  if (o.pointer !== false) el.addEventListener('pointerdown', down);
  if (wheelAxes) el.addEventListener('wheel', wheel, { passive: false });
  return () => {
    clearTimeout(idle);
    quiet();
    el.removeEventListener('pointerdown', down);
    el.removeEventListener('wheel', wheel);
  };
};

/** 双指开合或 Ctrl 加滚轮：k 大于 1 是放大。 */
export const pinch = (zoom: (k: number) => void) => (el: HTMLElement) => {
  const wheel = (e: WheelEvent) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    zoom(Math.exp(-Math.max(-30, Math.min(30, e.deltaY)) * 0.008));
  };
  // Mac 的 WebKit 另有一套手势事件
  let before = 1;
  const start = (e: Event) => {
    e.preventDefault();
    before = 1;
  };
  const change = (e: Event) => {
    e.preventDefault();
    const scale = (e as Event & { scale: number }).scale;
    zoom(scale / before);
    before = scale;
  };
  el.addEventListener('wheel', wheel, { passive: false });
  el.addEventListener('gesturestart', start);
  el.addEventListener('gesturechange', change);
  return () => {
    el.removeEventListener('wheel', wheel);
    el.removeEventListener('gesturestart', start);
    el.removeEventListener('gesturechange', change);
  };
};

/** 把一首歌拎起来，放到带 data-drop 的地方。ghost 负责造那张跟着指针走的小卡片。 */
export function carry(e: PointerEvent, ghost: () => HTMLElement, drop: (where: string) => void) {
  const from = { x: e.clientX, y: e.clientY };
  let card: HTMLElement | null = null;
  let over: Element | null = null;
  const aim = (to: Element | null) => {
    if (to === over) return;
    over?.removeAttribute('data-over');
    to?.setAttribute('data-over', '');
    over = to;
  };
  const move = (m: PointerEvent) => {
    if (!card) {
      if (Math.hypot(m.clientX - from.x, m.clientY - from.y) < 9) return;
      card = ghost();
      document.body.append(card);
      document.documentElement.dataset.carry = '';
    }
    card.style.translate = `${m.clientX + 12}px ${m.clientY + 10}px`;
    aim(document.elementFromPoint(m.clientX, m.clientY)?.closest('[data-drop]') ?? null);
  };
  const end = (u: Event) => {
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', end);
    removeEventListener('pointercancel', end);
    removeEventListener('keydown', esc, true);
    if (!card) return;
    const where = u.type === 'pointerup' ? over?.getAttribute('data-drop') : null;
    aim(null);
    delete document.documentElement.dataset.carry;
    const gone = card;
    gone.animate([{ opacity: 1, scale: 1 }, { opacity: 0, scale: where ? 0.6 : 0.95 }], { duration: 160, fill: 'forwards' }).finished.finally(() => gone.remove());
    const eat = (c: Event) => c.stopPropagation();
    addEventListener('click', eat, { capture: true, once: true });
    setTimeout(() => removeEventListener('click', eat, true), 0);
    if (where) drop(where);
  };
  const esc = (k: KeyboardEvent) => {
    if (k.key !== 'Escape' || !card) return;
    k.stopPropagation();
    end(k);
  };
  addEventListener('pointermove', move);
  addEventListener('pointerup', end);
  addEventListener('pointercancel', end);
  addEventListener('keydown', esc, true);
}
