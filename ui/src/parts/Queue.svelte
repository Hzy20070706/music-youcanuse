<script lang="ts">
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { flip } from 'svelte/animate';
  import Panel from './Panel.svelte';
  import Switch from './Switch.svelte';
  import { pan } from '../lib/gesture';
  import { t as say } from '../lib/lang.svelte';
  import { player, send, span, still } from '../lib/player.svelte';

  let { open, onclose }: { open: boolean; onclose: () => void } = $props();
  const MAX = 150;
  const upcoming = $derived(player.queue.slice(player.s.index + 1));
  const shown = $derived(upcoming.slice(0, MAX).flatMap((e) => { const t = player.byId.get(e.id); return t ? [{ e, t }] : []; }));
  // 上下拖换顺序，向左滑移出队列
  let step = $state(53);
  let drag = $state<{ key: number; axis: 'x' | 'y'; d: number; gone?: boolean } | null>(null);
  let list = $state<HTMLElement>();
  const at = $derived(drag ? shown.findIndex((x) => x.e.key === drag!.key) : -1);
  const to = $derived(drag?.axis === 'y' ? Math.max(0, Math.min(shown.length - 1, at + Math.round(drag.d / step))) : at);
  $effect(() => {
    void player.queue;
    drag = null;
  });
  function shape(key: number, i: number) {
    if (!drag) return null;
    if (drag.key === key) return drag.axis === 'x' ? `translateX(${Math.min(0, drag.d)}px)` : `translateY(${drag.d}px) scale(1.02)`;
    if (at < i && i <= to) return `translateY(${-step}px)`;
    if (to <= i && i < at) return `translateY(${step}px)`;
    return null;
  }
  // 每一首的手势只做一次：队列刷新时不会把正在拖的那首弄丢
  const grabs = new Map<number, ReturnType<typeof pan>>();
  const grab = (key: number) => {
    let g = grabs.get(key);
    if (!g) grabs.set(key, (g = make(key)));
    return g;
  };
  const make = (key: number) =>
    pan({
      limit: { x: 92, y: 26 },
      wheel: 'x',
      move: (axis, d) => {
        // 拖到上下边缘时列表跟着滚
        const box = list?.getBoundingClientRect();
        const el = list?.querySelector('.lift')?.getBoundingClientRect();
        if (axis === 'y' && list && box && el) {
          if (el.top < box.top + 8) list.scrollTop -= 6;
          else if (el.bottom > box.bottom - 8) list.scrollTop += 6;
        }
        if (!drag) step = list?.querySelector<HTMLElement>('.item')?.offsetHeight || step;
        drag = { key, axis, d };
      },
      done: (axis, way) => {
        if (axis === 'x' && way < 0) {
          drag = { key, axis, d: -330, gone: true };
          setTimeout(() => out(key), still() ? 0 : 170);
        } else if (axis === 'y' && to !== at) send({ do: 'move', key, to: player.s.index + 1 + to });
        else drag = null;
      },
    });
  function out(key: number) {
    const t = shown.find((x) => x.e.key === key)?.t;
    send({ do: 'dequeue', key });
    player.say(say('移出了《{0}》', t?.title ?? ''), true);
  }
  function clear() {
    send({ do: 'clearQueue' });
    player.say(say('清空了后面的 {0} 首', upcoming.length), true);
  }
  const total = $derived(upcoming.length);
  const left = $derived(upcoming.reduce((n, e) => n + (player.byId.get(e.id)?.secs ?? 0), 0));
</script>

<Panel {open} label={say('播放队列')} drop="end">
  <div class="hint">{say('松手，加到队列末尾')}</div>
  <header>
    <h2>{say('接下来')}</h2>
    <span class="count">{total ? `${say('{0} 首', total)} · ${span(left)}` : ''}</span>
    {#if total}<button class="btn" onclick={clear}>{say('清空')}</button>{/if}
    <button class="btn icon" aria-label={say('关闭队列')} onclick={onclose}><Icon name="close" /></button>
  </header>
  {#if open && player.current}
    <div class="current">
      <span class="art"><Cover track={player.current} /></span>
      <span class="words"><span class="cut">{player.current.title}</span><span class="cut sub">{player.s.playing ? say('正在播放') : say('停在这里')}</span></span>
    </div>
  {/if}
  <div class="list" bind:this={list}>
    {#if open}
      {#each shown as { e, t }, i (e.key)}
          <div class="item" class:lift={drag?.key === e.key && drag.axis === 'y'} class:held={drag?.key === e.key && !drag.gone} style:transform={shape(e.key, i)} style:opacity={drag?.key === e.key && drag.axis === 'x' ? 1 - Math.min(0.75, Math.abs(drag.d) / 200) : null} {@attach grab(e.key)} animate:flip={{ duration: still() ? 0 : 300 }}>
            <button class="go" onclick={() => send({ do: 'jump', key: e.key })} aria-label={say('播放 {0}', t.title)}>
              <span class="art"><Cover track={t} /></span>
              <span class="words"><span class="cut">{t.title}</span><span class="cut sub">{t.artist || say('未知艺人')}</span></span>
            </button>
            <button class="btn icon x" aria-label={say('移出队列')} onclick={() => out(e.key)}><Icon name="close" size={15} /></button>
          </div>
      {:else}
        <div class="none empty"><div class="pot"><Cover track={{ cover: null, album: '空队列', title: '' }} /></div>{say('后面没有排歌了。右键一首歌，或把它拖到播放条上，就能排进来。')}</div>
      {/each}
      {#if total > MAX}<p class="none">{say('还有 {0} 首', total - MAX)}</p>{/if}
    {/if}
  </div>
  <label class="on"><span>{say('放完接着放相似的歌')}</span><Switch on={player.prefs.autoplay} label={say('放完接着放相似的歌')} onchange={(autoplay) => player.set({ autoplay })} /></label>
</Panel>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 10px 8px 18px;
  }
  h2 {
    font-size: 18px;
  }
  .count {
    flex: 1;
    color: var(--soft);
    font-size: 12px;
  }
  .list {
    flex: 1;
    overflow: hidden auto;
    padding: 0 8px 10px;
  }
  .current {
    display: flex;
    align-items: center;
    gap: 11px;
    margin: 0 8px 6px;
    padding: 7px 9px;
    border-radius: calc(var(--r-panel) - 8px);
    background: var(--hover);
  }
  .current .words > span:first-child {
    color: var(--clay-text);
    font-weight: 500;
  }
  .empty {
    display: grid;
    justify-items: center;
    gap: 14px;
    padding-top: 40px;
    text-align: center;
  }
  .pot {
    width: 72px;
    height: 72px;
    border-radius: var(--r-tile);
    opacity: 0.85;
  }
  .item {
    display: flex;
    align-items: center;
    border-radius: calc(var(--r-panel) - 8px);
    touch-action: pan-y;
    transition:
      background-color 0.18s,
      opacity 0.18s,
      transform 0.28s var(--ease);
  }
  .item.held {
    transition: background-color 0.18s;
  }
  .item.lift {
    position: relative;
    z-index: 2;
    background: var(--card);
    box-shadow:
      inset 0 0 0 1px var(--line),
      0 6px 18px rgb(60 40 25 / 0.16);
  }
  .item:hover {
    background: var(--hover);
  }
  .go {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 11px;
    min-width: 0;
    padding: 7px 9px;
    border: 0;
    border-radius: calc(var(--r-panel) - 8px);
    background: none;
    text-align: left;
    transition: transform 0.5s var(--spring);
  }
  .go:global([data-down]) {
    transform: scale(0.97);
    transition-duration: 0.07s;
  }
  .art {
    flex: none;
    width: 36px;
    height: 36px;
    border-radius: var(--r-tile);
  }
  .words,
  .words > span {
    display: block;
    min-width: 0;
  }
  .sub {
    color: var(--soft);
    font-size: 12px;
  }
  .x {
    margin-right: 5px;
    opacity: 0;
  }
  .item:hover .x,
  .x:focus-visible {
    opacity: 1;
  }
  .on {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 9px 16px 12px 18px;
    border-top: 1px solid var(--line);
    color: var(--soft);
    font-size: 13px;
  }
  .none {
    padding: 14px 10px;
    color: var(--soft);
    font-size: 13px;
  }
</style>
