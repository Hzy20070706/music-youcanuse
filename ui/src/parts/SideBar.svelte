<script lang="ts" module>
  export const VIEWS = ['discover', 'songs', 'albums', 'artists', 'loved', 'podcasts', 'radio'] as const;
  export type View = (typeof VIEWS)[number];
</script>

<script lang="ts">
  import { flip } from 'svelte/animate';
  import Icon, { type IconName } from './Icon.svelte';
  import Menu, { type Item } from './Menu.svelte';
  import Spinner from './Spinner.svelte';
  import { listItems, unnamed } from '../lib/actions';
  import { hint } from '../lib/keys';
  import { collate, t, type Key } from '../lib/lang.svelte';
  import { spread } from '../lib/move';
  import { drag } from '../lib/os';
  import { choose, pick, player, send, still, type List, type Theme } from '../lib/player.svelte';

  let { view, here, gone, narrow, folded = $bindable(), ongo, onedit, onhelp, onsettings }: { view: View | null; /** 正开着的专辑或歌单 */ here: { album?: string; list?: number }; /** 被“正在播放”整个盖住了 */ gone: boolean; narrow: boolean; folded: boolean; ongo: (v: View) => void; onedit: (what: { list?: List; smart?: boolean }) => void; onhelp: () => void; onsettings: () => void } = $props();

  const slim = $derived(folded || narrow);
  const TABS: [View, IconName, Key][] = [
    ['discover', 'discover', '猜你想听'],
    ['songs', 'songs', '歌曲'],
    ['albums', 'albums', '专辑'],
    ['artists', 'person', '艺人'],
    ['loved', 'heart', '喜欢'],
    ['podcasts', 'mic', '播客'],
    ['radio', 'tower', '电台'],
  ];
  const themes: Record<Theme, { next: Theme; icon: IconName; name: Key }> = {
    system: { next: 'light', icon: 'system', name: '跟随系统' },
    light: { next: 'dark', icon: 'sun', name: '浅色' },
    dark: { next: 'system', icon: 'moon', name: '深色' },
  };
  const theme = $derived(themes[player.s.theme] ?? themes.system);
  function recolor(e: MouseEvent) {
    const to = theme.next;
    const r = (e.currentTarget as Element).getBoundingClientRect();
    spread({ x: r.left + 20, y: r.top + r.height / 2 }, () => (player.s = { ...player.s, theme: to }));
    send({ do: 'theme', to });
  }

  let menu = $state<{ x: number; y: number; title: string; items: Item[] } | null>(null);
  const under = (e: MouseEvent) => {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    return { x: r.left, y: r.bottom + 6 };
  };
  function add(e: MouseEvent) {
    if (menu) return void (menu = null);
    menu = {
      ...under(e),
      title: t('加到曲库'),
      items: [
        { label: t('选择文件夹'), icon: 'folder', run: () => pick(true) },
        { label: t('选择文件'), icon: 'songs', run: () => pick(false) },
        'line',
        { label: t('看看有没有新歌'), icon: 'fresh', run: () => send({ do: 'look' }) },
      ],
    };
  }
  async function readList() {
    const path = await choose('list');
    if (path) send({ do: 'listImport', path });
  }
  function make(e: MouseEvent) {
    if (menu) return void (menu = null);
    menu = {
      ...under(e),
      title: t('歌单'),
      items: [
        { label: t('新建歌单'), icon: 'list', run: () => onedit({}) },
        { label: t('新建智能歌单'), icon: 'smart', run: () => onedit({ smart: true }) },
        'line',
        { label: t('读进 M3U 歌单'), icon: 'into', run: () => void readList() },
      ],
    };
  }
  function listMenu(e: MouseEvent, l: List) {
    e.preventDefault();
    e.stopPropagation();
    menu = { x: e.clientX, y: e.clientY, title: l.name, items: listItems(l, onedit) };
  }

  // 同一个文件夹的排在一起，没放文件夹的在最后
  const folders = $derived.by(() => {
    const map = new Map<string, List[]>();
    for (const l of player.lists) (map.get(l.folder) ?? map.set(l.folder, []).get(l.folder)!).push(l);
    return [...map].sort(([a], [b]) => (a ? (b ? collate(a, b) : -1) : 1));
  });
  let shut = $state<string[]>(JSON.parse(localStorage.getItem('shut') ?? '[]'));
  function toggle(f: string) {
    shut = shut.includes(f) ? shut.filter((x) => x !== f) : [...shut, f];
    localStorage.setItem('shut', JSON.stringify(shut));
  }
  // 最近听过的专辑
  const recent = $derived([...new Map(player.s.recent.flatMap((id) => player.byId.get(id) ?? []).map((s) => [s.album, s])).values()].slice(0, 6));
</script>

<nav aria-label={t('曲库')} class:slim class:gone>
  <div class="brand" {...drag}>
    <span {...drag}>{t('陶音')}</span>
    {#if !narrow}<button class="btn icon" aria-label={folded ? t('展开侧栏') : t('收起侧栏')} title="{folded ? t('展开侧栏') : t('收起侧栏')}  {hint('side')}" onclick={() => (folded = !folded)}><Icon name="side" /></button>{/if}
  </div>
  <button class="btn tab add" aria-label={t('添加音乐')} title={slim ? t('添加音乐') : null} onpointerdown={(e) => menu && e.stopPropagation()} onclick={add}><i><Icon name="file" size={14} /></i><span>{t('添加音乐')}</span></button>
  <div class="tabs">
    {#if view}<i style:transform="translateY({VIEWS.indexOf(view) * 36}px)"></i>{/if}
    {#each TABS as [v, icon, name] (v)}
      <button class="btn tab" class:here={view === v} aria-label={v === 'loved' ? t('喜欢的歌') : t(name)} title={slim ? t(name) : null} aria-current={view === v ? 'page' : undefined} onclick={() => ongo(v)}><Icon name={icon} /><span class="cut">{t(name)}</span></button>
    {/each}
  </div>
  <div class="more">
    <div class="lists">
      <h2><span>{t('歌单')}</span><button class="btn icon" aria-label={t('新建歌单')} title={t('新建歌单')} onpointerdown={(e) => menu && e.stopPropagation()} onclick={make}><Icon name="file" size={14} /></button></h2>
      {#each folders as [f, lists] (f)}
        {#if f}<button class="btn tab dir" aria-expanded={!shut.includes(f)} onclick={() => toggle(f)}><span class="arrow" class:shut={shut.includes(f)}><Icon name="down" size={12} /></span><span class="cut">{f}</span></button>{/if}
        {#if !f || !shut.includes(f)}
          {#each lists as l (l.id)}
            <button class="btn tab" class:in={f} class:here={here.list === l.id} data-drop={l.rule ? undefined : `list:${l.id}`} aria-label={t('歌单：{0}', l.name)} oncontextmenu={(e) => listMenu(e, l)} onclick={() => player.visit({ list: l.id })}><Icon name={l.rule ? 'smart' : 'list'} size={15} /><span class="cut">{l.name}</span></button>
          {/each}
        {/if}
      {/each}
    </div>
    {#if recent.length}
      <div class="recent">
        <h2>{t('最近')}</h2>
        {#each recent as s (s.album)}
          {@const on = player.song?.album === s.album}
          <button class="btn tab" class:here={here.album === s.album} aria-label={t('最近：{0}', unnamed(s.album))} onclick={() => player.visit({ album: s.album })} animate:flip={{ duration: still() ? 0 : 320 }}><span class="cut">{unnamed(s.album)}</span>{#if on}<b class:live={player.s.playing}></b>{/if}</button>
        {/each}
      </div>
    {/if}
    <div class="gap" {...drag}></div>
  </div>
  {#if player.scan}
    <p class="mono scan"><Spinner /><span class="shimmer">{t('读取中…')} {player.scan.done}/{player.scan.total}</span></p>
  {/if}
  <div class="foot">
    <button class="btn" aria-label={t('外观：{0}', t(theme.name))} title={t('外观')} onclick={recolor}><Icon name={theme.icon} /><span class="cut">{t(theme.name)}</span></button>
    <button class="btn icon" aria-label={t('快捷键和手势')} title="{t('快捷键和手势')}  {hint('help')}" onclick={onhelp}><Icon name="keys" /></button>
    <button class="btn icon" aria-label={t('设置')} title="{t('设置')}  {hint('settings')}" onclick={onsettings}><Icon name="gear" /></button>
  </div>
</nav>
{#if menu}{#key menu}<Menu title={menu.title} items={menu.items} x={menu.x} y={menu.y} onclose={() => (menu = null)} />{/key}{/if}

<style>
  /* 盖住时不画：不然每一帧都要白白叠一遍，占去两成 */
  nav.gone {
    visibility: hidden;
    transition: visibility 0s 0.25s;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    min-height: 0;
    padding: 0 10px 12px;
    overflow: hidden;
    background: var(--side);
    box-shadow: inset -1px 0 0 var(--line);
  }
  .brand {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex: none;
    height: 100px;
    padding: 44px 0 0 12px;
    font: 500 21px/1.3 var(--serif);
    letter-spacing: 0.06em;
  }
  :global(:root:not([data-os='mac'])) .brand {
    height: 64px;
    padding-top: 8px;
  }
  .tab {
    flex: none;
    justify-content: flex-start;
    width: 100%;
    padding: 0 11px;
    gap: 11px;
    white-space: nowrap;
  }
  nav :global(svg) {
    flex: none;
  }
  .tab > span,
  .foot span,
  .brand > span {
    transition: opacity 0.2s;
  }
  /* 添加音乐：一颗陶土色的圆点 */
  .add {
    margin-bottom: 8px;
    color: var(--clay-text);
    font-weight: 500;
  }
  .add:hover {
    color: var(--clay-text);
  }
  .add i {
    display: grid;
    flex: none;
    place-items: center;
    width: 22px;
    height: 22px;
    margin: 0 -2px;
    border-radius: 50%;
    background: var(--clay);
    color: #fffdf8;
    transition: transform 0.5s var(--spring);
  }
  .add:hover i {
    transform: rotate(90deg);
  }
  .more {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    margin-right: -10px;
    padding-right: 10px;
    overflow: hidden auto;
    transition: opacity 0.2s;
  }
  .more::-webkit-scrollbar {
    width: 0;
  }
  .lists,
  .recent {
    display: grid;
    flex: none;
    gap: 1px;
    margin-top: 16px;
  }
  .more h2 {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 26px;
    padding: 0 0 0 11px;
    color: var(--soft);
    font: 500 12px/1.5 var(--sans);
    white-space: nowrap;
  }
  .more h2 .btn {
    width: 26px;
    height: 26px;
  }
  .more .tab {
    height: 31px;
    font-size: 13px;
  }
  .lists .tab {
    gap: 9px;
  }
  .lists .in {
    padding-left: 24px;
  }
  .dir {
    gap: 6px !important;
    color: var(--soft);
  }
  .arrow {
    display: grid;
    flex: none !important;
    transition: rotate 0.35s var(--spring);
  }
  .arrow.shut {
    rotate: -90deg;
  }
  .more .tab.here {
    background: var(--press);
  }
  .tab:global([data-over]) {
    background: var(--glow);
    color: var(--clay-text);
  }
  .more .tab span {
    flex: 1;
    text-align: left;
  }
  .recent b {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--faint);
    transition: background-color 0.3s;
  }
  .recent b.live {
    background: var(--clay);
  }
  .foot {
    display: flex;
    flex: none;
  }
  .foot .btn:first-child {
    flex: 1;
    justify-content: flex-start;
    min-width: 0;
    padding: 0 4px 0 11px;
    gap: 11px;
    white-space: nowrap;
  }
  .tabs {
    position: relative;
    display: grid;
    flex: none;
    gap: 2px;
  }
  .tabs > i {
    position: absolute;
    inset: 0 0 auto;
    height: 34px;
    border-radius: var(--r-key);
    background: var(--press);
    transition: transform 0.5s var(--spring);
    pointer-events: none;
  }
  .tab.here {
    color: var(--ink);
    font-weight: 500;
  }
  .gap {
    flex: 1;
  }
  .scan {
    padding: 4px 9px 8px;
    font-size: 11.5px;
    white-space: nowrap;
  }
  /* 收成窄边：图标原地不动，字淡掉 */
  .slim .tab > span,
  .slim .foot span,
  .slim .brand > span,
  .slim .more {
    opacity: 0;
    pointer-events: none;
  }
  .slim .more {
    visibility: hidden;
  }
  .slim .brand {
    padding-left: 0;
  }
  .slim .brand > span {
    width: 0;
    overflow: hidden;
  }
  .slim .brand .btn {
    margin: 0 auto;
  }
  .slim .foot {
    flex-direction: column;
    gap: 2px;
  }
  .slim .foot .btn {
    flex: none;
    justify-content: flex-start;
    width: 100%;
    padding: 0 11px;
    overflow: hidden;
  }
  :global(:root[data-os='mac']) .slim .tab,
  :global(:root[data-os='mac']) .slim .foot .btn {
    padding-left: 21px;
  }
  @media (max-width: 900px) {
    :global(:root:not([data-os='mac'])) .brand {
      height: 14px;
      padding: 0;
    }
    .brand {
      height: 56px;
    }
  }
</style>
