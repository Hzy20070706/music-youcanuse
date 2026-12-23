<script lang="ts" module>
  import type { IconName } from './Icon.svelte';
  export type Item =
    | { label: string; icon: IconName; run: () => void; note?: string }
    | { label: string; icon: IconName; note?: string; sub: { label: string; note?: string; run: () => void }[] }
    | 'line';
</script>

<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Aim, inside } from '../lib/cone';
  import Icon from './Icon.svelte';

  let { title, items, x, y, onclose }: { title: string; items: Item[]; x: number; y: number; onclose: () => void } = $props();

  let root: HTMLElement;
  let side = $state<HTMLElement>();
  let at = $state({ x: 0, y: 0, left: false, up: false });
  let sub = $state<{ i: number; y: number; flip: boolean } | null>(null);
  const aim = new Aim();
  let waiting = 0;
  let wanted: number | null = null;

  onMount(() => {
    const r = root.getBoundingClientRect();
    const left = x + r.width > innerWidth - 8;
    const up = y + r.height > innerHeight - 8;
    at = { x: Math.max(8, left ? x - r.width : x), y: Math.max(8, up ? y - r.height : y), left, up };
    root.focus();
    return () => clearTimeout(waiting);
  });

  const subOf = (i: number) => {
    const it = items[i];
    return it !== 'line' && 'sub' in it ? it.sub : null;
  };
  async function show(i: number | null, focus = false) {
    clearTimeout(waiting);
    wanted = null;
    if (i === null || !subOf(i)) return void (sub = null);
    const row = root.querySelectorAll<HTMLElement>('[data-i]')[[...root.querySelectorAll('[data-i]')].findIndex((e) => e.getAttribute('data-i') === String(i))];
    const wide = root.getBoundingClientRect();
    const n = subOf(i)!;
    // 靠近窗口底边时往上挪，别伸到外面去
    const tall = Math.min(316, n.reduce((h, s) => h + (s.note ? 52 : 33), 12));
    sub = { i, y: Math.min(row.offsetTop - 5, innerHeight - 12 - tall - wide.top), flip: wide.right + 200 > innerWidth };
    await tick();
    if (focus) side?.querySelector('button')?.focus();
  }

  // 子菜单开着时，斜着穿过别的行去够它：先记下路过的行，确认不是奔子菜单去的再切换
  function enter(i: number, e: PointerEvent) {
    // 进入一行的消息比移动的消息先到，先把这一步记上，不然判断的是上一步的方向
    aim.move(e);
    if (sub?.i === i) {
      clearTimeout(waiting);
      wanted = null;
      return;
    }
    if (sub && side && aim.toward(side.getBoundingClientRect())) hold(i);
    else void show(i);
  }
  function hold(i: number) {
    wanted = i;
    clearTimeout(waiting);
    waiting = window.setTimeout(() => void show(wanted), 260);
  }
  function move(e: PointerEvent) {
    aim.move(e);
    if (wanted === null || !side) return;
    const box = side.getBoundingClientRect();
    if (inside({ x: e.clientX, y: e.clientY }, box)) {
      clearTimeout(waiting);
      wanted = null;
    } else if (aim.toward(box)) hold(wanted);
    else void show(wanted);
  }

  function pickItem(run: () => void) {
    run();
    onclose();
  }
  function keys(e: KeyboardEvent) {
    const inSub = !!side?.contains(document.activeElement);
    const list = [...(inSub ? side! : root).querySelectorAll<HTMLElement>(inSub ? 'button' : ':scope > button')];
    const i = list.indexOf(document.activeElement as HTMLElement);
    e.stopPropagation();
    if (e.key === 'ArrowDown') list[(i + 1) % list.length].focus();
    else if (e.key === 'ArrowUp') list[(i - 1 + list.length) % list.length].focus();
    else if (e.key === 'ArrowRight' && !inSub && list[i]) void show(Number(list[i].dataset.i), true);
    else if (inSub && (e.key === 'ArrowLeft' || e.key === 'Escape')) {
      root.querySelector<HTMLElement>(`[data-i="${sub!.i}"]`)?.focus();
      sub = null;
    } else if (e.key === 'Escape' || e.key === 'Tab') onclose();
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onpointermove={move} onblur={onclose} onresize={onclose} onpointerdown={(e) => root.contains(e.target as Node) || onclose()} />

<div
  bind:this={root}
  class="menu slab small"
  role="menu"
  tabindex="-1"
  aria-label={title}
  style:left="{at.x}px"
  style:top="{at.y}px"
  style:transform-origin="{at.left ? '100%' : '0'} {at.up ? '100%' : '0'}"
  onkeydown={keys}
>
  <p class="cut title">{title}</p>
  {#each items as it, i}
    {#if it === 'line'}
      <hr />
    {:else}
      <button
        role="menuitem"
        data-i={i}
        class:open={sub?.i === i}
        aria-haspopup={'sub' in it ? 'menu' : undefined}
        aria-expanded={'sub' in it ? sub?.i === i : undefined}
        onpointerenter={(e) => enter(i, e)}
        onclick={() => ('run' in it ? pickItem(it.run) : void show(i, true))}
      >
        <Icon name={it.icon} size={16} /><span class="cut">{it.label}</span>{#if it.note}<em>{it.note}</em>{/if}
        {#if 'sub' in it}<Icon name="right" size={14} />{/if}
      </button>
    {/if}
  {/each}
  {#if sub}
    <div bind:this={side} class="menu slab small side" class:flip={sub.flip} role="menu" style:top="{sub.y}px">
      {#each subOf(sub.i) ?? [] as s}
        <button role="menuitem" onclick={() => pickItem(s.run)}><span class="cut">{s.label}</span>{#if s.note}<i class="cut">{s.note}</i>{/if}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 60;
    width: max-content;
    min-width: 188px;
    max-width: 250px;
    padding: 5px;
    --slab: var(--slab-menu);
    border-radius: var(--r-menu);
    background: var(--card);
    box-shadow:
      var(--shadow);
    outline: 0;
    animation: pop 0.34s var(--spring);
  }
  .side {
    position: absolute;
    left: calc(100% - 1px);
    width: max-content;
    min-width: 150px;
    max-width: 230px;
    max-height: 316px;
    overflow: hidden auto;
    transform-origin: 0 20px;
  }
  .side.flip {
    right: calc(100% - 1px);
    left: auto;
    transform-origin: 100% 20px;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: scale(0.92);
    }
  }
  .title {
    max-width: 200px;
    padding: 4px 10px 5px;
    color: var(--soft);
    font-size: 12px;
  }
  button {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 6px 9px;
    border: 0;
    border-radius: calc(var(--r-menu) - 5px);
    background: none;
    text-align: left;
  }
  .side button {
    display: block;
  }
  button :global(svg) {
    flex: none;
    color: var(--soft);
  }
  button span {
    display: block;
    flex: 1;
  }
  em {
    flex: none;
    color: var(--clay-text);
    font-size: 12px;
    font-style: normal;
  }
  button i {
    display: block;
    color: var(--soft);
    font-size: 12px;
    font-style: normal;
  }
  button:hover,
  button.open {
    background: var(--hover);
  }
  button:focus-visible {
    outline: 0;
    background: var(--press);
    box-shadow: none;
  }
  button:global([data-down]) {
    background: var(--press);
  }
  hr {
    margin: 4px 6px;
    border: 0;
    border-top: 1px solid var(--line);
  }
</style>
