<script lang="ts" generics="T">
  import { tick } from 'svelte';
  // 一格一格排开的墙，只画看得见的几排：几千张专辑也和几十张一样快。外面那层要是能滚的
  let { items, key, min, gap, calm = false, tile }: { items: T[]; key: (x: T) => string; /** 一格最窄多宽 */ min: number; gap: [x: number, y: number]; /** 进来时不要一格格浮上来 */ calm?: boolean; tile: import('svelte').Snippet<[T, number]> } = $props();

  let el: HTMLElement;
  let wide = $state(0);
  let view = $state(0);
  let pos = $state(0);
  let high = $state(0);
  // 刚进来那一下才浮上来，滚出来的不浮
  let settled = $state(false);

  const cols = $derived(Math.max(1, Math.floor((wide + gap[0]) / (min + gap[0]))));
  const pitch = $derived((high || (wide - gap[0] * (cols - 1)) / cols + 49) + gap[1]);
  const rows = $derived(Math.ceil(items.length / cols));
  const first = $derived(Math.max(0, Math.min(rows - 1, Math.floor(pos / pitch) - 1)));
  const last = $derived(Math.min(rows, Math.max(first + 1, Math.ceil((pos + view) / pitch) + 1)));
  const shown = $derived(wide ? items.slice(first * cols, last * cols) : []);

  const watch = (box: HTMLElement) => {
    el = box;
    const out = box.parentElement!;
    const see = () => {
      pos = out.getBoundingClientRect().top - box.getBoundingClientRect().top;
    };
    const fit = () => {
      const s = getComputedStyle(box);
      wide = box.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight);
      view = out.clientHeight;
      see();
    };
    fit();
    // 放到下一帧再改，免得边量边变
    let next = 0;
    const size = new ResizeObserver(() => {
      cancelAnimationFrame(next);
      next = requestAnimationFrame(fit);
    });
    size.observe(out);
    out.addEventListener('scroll', see, { passive: true });
    const t = setTimeout(() => (settled = true), 950);
    return () => {
      size.disconnect();
      cancelAnimationFrame(next);
      out.removeEventListener('scroll', see);
      clearTimeout(t);
    };
  };
  // 一格实际多高，画出来再量
  $effect(() => {
    void [cols, wide, min, shown.length];
    void tick().then(() => {
      const h = (el.firstElementChild as HTMLElement | null)?.offsetHeight ?? 0;
      if (h && Math.abs(h - high) > 0.5) high = h;
    });
  });
  // 键盘：Tab 在整面墙上只停一次，方向键在里面走
  let at = $state(0);
  const stop = $derived(at >= first * cols && at < last * cols ? at : first * cols);
  $effect(() => {
    void [shown, stop];
    [...el.children].forEach((c, i) => ((c as HTMLElement).tabIndex = first * cols + i === stop ? 0 : -1));
  });
  const here = (e: Event) => {
    const i = [...el.children].findIndex((c) => c.contains(e.target as Node));
    return i < 0 ? -1 : first * cols + i;
  };
  async function walk(e: KeyboardEvent) {
    const i = here(e);
    const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -cols, ArrowDown: cols, Home: -items.length, End: items.length }[e.key];
    if (i < 0 || !by) return;
    e.preventDefault();
    e.stopPropagation();
    const far = Math.abs(by) === items.length;
    const to = far ? Math.max(0, Math.min(items.length - 1, i + by)) : i + by;
    if (to < 0 || to >= items.length) return;
    at = to;
    if (far) el.parentElement!.scrollTop = to ? 1e9 : 0;
    await tick();
    (el.children[to - first * cols] as HTMLElement | undefined)?.focus();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="grid" onkeydown={walk} onfocusin={(e) => { const i = here(e); if (i >= 0) at = i; }} class:settled={settled || calm} style:grid-template-columns="repeat({cols}, minmax(0, 1fr))" style:gap="{gap[1]}px {gap[0]}px" style:height="{Math.max(0, rows * pitch - gap[1])}px" style:padding-top="{first * pitch}px" {@attach watch}>
  {#each shown as x, i (key(x))}{@render tile(x, first * cols + i)}{/each}
</div>

<style>
  .grid {
    display: grid;
    align-content: start;
    box-sizing: border-box;
    padding-inline: var(--side, 0);
  }
  /* 滚出来的、从里页退回来的（封面自己会飞），都不再浮一遍 */
  .settled > :global(*) {
    animation: none !important;
  }
</style>
