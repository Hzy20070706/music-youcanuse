// 预测锥：指针正斜着奔向目标时，从它刚才的位置向目标近边的两个角拉一个三角形，
// 还在三角形里就算“在路上”，路过的别的东西先不响应。
type Box = { left: number; top: number; right: number; bottom: number };
type Point = { x: number; y: number };

const cross = (o: Point, a: Point, b: Point) => (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);

export function inTriangle(p: Point, a: Point, b: Point, c: Point) {
  const [u, v, w] = [cross(a, b, p), cross(b, c, p), cross(c, a, p)];
  return (u >= 0 && v >= 0 && w >= 0) || (u <= 0 && v <= 0 && w <= 0);
}

/** 目标朝向指针那条边的两个角，稍微放宽一点，手抖也不要紧。 */
function nearEdge(from: Point, box: Box, slack: number): [Point, Point] {
  const dx = from.x < box.left ? box.left - from.x : from.x > box.right ? box.right - from.x : 0;
  const dy = from.y < box.top ? box.top - from.y : from.y > box.bottom ? box.bottom - from.y : 0;
  if (Math.abs(dx) >= Math.abs(dy)) {
    const x = dx >= 0 ? box.left : box.right;
    return [{ x, y: box.top - slack }, { x, y: box.bottom + slack }];
  }
  const y = dy >= 0 ? box.top : box.bottom;
  return [{ x: box.left - slack, y }, { x: box.right + slack, y }];
}

export const inside = (p: Point, box: Box, pad = 0) =>
  p.x >= box.left - pad && p.x <= box.right + pad && p.y >= box.top - pad && p.y <= box.bottom + pad;

export class Aim {
  #trail: (Point & { t: number })[] = [];

  move(e: { clientX: number; clientY: number }) {
    const t = performance.now();
    const last = this.#trail.at(-1);
    // 同一步可能报两次，只记一次
    if (last && last.x === e.clientX && last.y === e.clientY) return;
    this.#trail.push({ x: e.clientX, y: e.clientY, t });
    // 只看最近一小段路：触控板每次挪得少，鼠标每次跳得远，按时间取都合适
    while (this.#trail.length > 2 && t - this.#trail[0].t > 120) this.#trail.shift();
  }

  /** 现在是不是正朝着 box 去。停住不动或掉头都不算。 */
  toward(box: Box, slack = 14) {
    const now = this.#trail.at(-1);
    const from = this.#trail[0];
    if (!now || !from) return false;
    if (Math.hypot(now.x - from.x, now.y - from.y) < 2) return false;
    const [a, b] = nearEdge(from, box, slack);
    return inTriangle(now, from, a, b);
  }

  reset() {
    this.#trail = [];
  }
}

/**
 * 悬停弹出的面板：指针在锚点或面板上、或正朝面板去时保持打开；
 * 半路停下超过 `stall` 毫秒，或明显往别处走，就关掉。
 */
export function keepOpen(anchor: Element, panel: Element, close: () => void, stall = 320) {
  const aim = new Aim();
  let timer = 0;
  const later = (ms: number) => {
    clearTimeout(timer);
    timer = window.setTimeout(close, ms);
  };
  const move = (e: PointerEvent) => {
    aim.move(e);
    const p = { x: e.clientX, y: e.clientY };
    const box = panel.getBoundingClientRect();
    if (inside(p, box, 6) || inside(p, anchor.getBoundingClientRect(), 2) || e.buttons) clearTimeout(timer);
    else later(aim.toward(box) ? stall : 90);
  };
  const out = () => later(stall);
  addEventListener('pointermove', move);
  document.documentElement.addEventListener('pointerleave', out);
  return () => {
    clearTimeout(timer);
    removeEventListener('pointermove', move);
    document.documentElement.removeEventListener('pointerleave', out);
  };
}

/** 提示气泡：看过一个之后，挪到旁边的按钮马上就能看下一个，不用再等。 */
export function installWarmTips() {
  const root = document.documentElement;
  let timer = 0;
  addEventListener('pointerover', (e) => {
    const on = (e.target as Element).closest?.('[data-tip]');
    clearTimeout(timer);
    if (on) timer = window.setTimeout(() => (root.dataset.warm = ''), 560);
    else if ('warm' in root.dataset) timer = window.setTimeout(() => delete root.dataset.warm, 420);
  });
  addEventListener('pointerdown', () => delete root.dataset.warm, true);
}
