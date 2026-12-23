// 按压手感：再快的一点，按钮也会先沉到底再弹回来；用快捷键时，对应的按钮也跟着动
const HOLD = 95;
const since = new WeakMap<Element, number>();

function down(el: Element) {
  el.setAttribute('data-down', '');
  since.set(el, performance.now());
}
function up(el: Element) {
  const began = since.get(el);
  setTimeout(
    () => {
      // 期间又按了一次的话，由后一次来松开
      if (since.get(el) === began) el.removeAttribute('data-down');
    },
    Math.max(0, HOLD - (performance.now() - (began ?? 0))),
  );
}

/** 快捷键触发时，让界面上对应的按钮按一下。 */
export function tap(key: string) {
  const el = document.querySelector(`[data-k="${key}"]:not(:disabled)`);
  if (el) {
    down(el);
    up(el);
  }
}

/** 前面没路了：按钮朝那边顶一下又退回来，告诉你按到了，但没有下一首。 */
export function nudge(key: string, dir: number) {
  document
    .querySelector(`[data-k="${key}"]`)
    ?.animate([0, 5, -3, 1.5, 0].map((x) => ({ transform: `translateX(${x * dir}px)` })), { duration: 340, easing: 'ease-out' });
}

export function installPress() {
  let held: Element | null = null;
  const release = () => {
    if (held?.hasAttribute('data-down')) up(held);
    held = null;
  };
  // 按住后滑开就抬起来，滑回来又沉下去，松手前随时可以反悔
  addEventListener('pointermove', (e) => {
    if (!held) return;
    const r = held.getBoundingClientRect();
    const on = e.clientX > r.left - 6 && e.clientX < r.right + 6 && e.clientY > r.top - 6 && e.clientY < r.bottom + 6;
    if (on !== held.hasAttribute('data-down')) on ? down(held) : up(held);
  });
  addEventListener(
    'pointerdown',
    (e) => {
      if (e.button) return;
      release();
      held = (e.target as Element).closest?.('button') ?? null;
      if (held) down(held);
    },
    true,
  );
  // 用鼠标点过的按钮不留焦点，免得接着按快捷键时它冒出一圈描边；用键盘走过来的照旧有
  addEventListener('click', (e) => {
    const b = e.detail && (e.target as Element).closest?.('button');
    if (b && b === document.activeElement) b.blur();
  });
  for (const type of ['pointerup', 'pointercancel', 'blur']) addEventListener(type, release, true);
}
