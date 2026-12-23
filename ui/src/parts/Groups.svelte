<script lang="ts" module>
  export type By = 'artist' | 'genre' | 'year';
</script>

<script lang="ts">
  // 按艺人、流派、年代看
  import Choice from './Choice.svelte';
  import Cover from './Cover.svelte';
  import Grid from './Grid.svelte';
  import Search, { type Go } from './Search.svelte';
  import { collate, t } from '../lib/lang.svelte';
  import { drag } from '../lib/os';
  import type { Track } from '../lib/player.svelte';

  let { tracks, query = $bindable(), search = $bindable(), onplay, ongo, onlist, onopen }: { tracks: Track[]; query: string; search?: HTMLInputElement; onplay: () => void; ongo: (to: Go) => void; onlist: () => void; onopen: (by: By, name: string) => void } = $props();
  let by = $state<By>((localStorage.getItem('by') as By) || 'artist');
  $effect(() => localStorage.setItem('by', by));

  const groups = $derived.by(() => {
    const map = new Map<string, Track[]>();
    for (const s of tracks) {
      const k = by === 'year' ? (s.year ? String(Math.floor(s.year / 10) * 10) : '') : s[by];
      const list = map.get(k);
      if (list) list.push(s);
      else map.set(k, [s]);
    }
    return [...map].sort(([a], [b]) => (a ? (b ? (by === 'year' ? Number(b) - Number(a) : collate(a, b)) : -1) : 1));
  });
  const title = (k: string) => (!k ? t(({ artist: '未知艺人', genre: '没写流派', year: '没写年份' } as const)[by]) : by === 'year' ? t('{0} 年代', k) : k);
  const albums = (list: Track[]) => new Set(list.map((s) => s.album).filter(Boolean)).size;
</script>

<div class="page">
  <div class="head" {...drag}>
    <div class="grow" {...drag}>
      <h1>{t(({ artist: '艺人', genre: '流派', year: '年代' } as const)[by])}</h1>
      <p>{by === 'artist' ? t('{0} 位', groups.length) : t('{0} 种', groups.length)}</p>
    </div>
    <Choice label={t('怎么分')} value={by} options={[['artist', t('艺人')], ['genre', t('流派')], ['year', t('年代')]]} onchange={(v) => (by = v)} />
    <Search bind:query bind:box={search} {onplay} {ongo} {onlist} />
  </div>
  <Grid items={groups} key={(g) => by + g[0]} min={230} gap={[10, 4]}>
    {#snippet tile([k, list]: [string, Track[]])}
      <button class="group" onclick={() => onopen(by, k)}>
        <span class="art"><Cover track={list.find((s) => s.cover) ?? list[0]} /></span>
        <span class="words"><span class="cut name">{title(k)}</span><span class="cut sub">{albums(list) ? t('{0} 张专辑，{1} 首', albums(list), list.length) : t('{0} 首', list.length)}</span></span>
      </button>
    {/snippet}
  </Grid>
</div>

<style>
  .page {
    height: 100%;
    overflow: hidden scroll;
    padding: 0 var(--page) 168px;
  }
  .group {
    display: flex;
    align-items: center;
    gap: 13px;
    min-width: 0;
    height: 68px;
    padding: 8px;
    border: 0;
    border-radius: 18px;
    background: none;
    text-align: left;
    transition:
      transform 0.5s var(--spring),
      background-color 0.18s;
  }
  .group:hover {
    background: var(--hover);
  }
  .group:global([data-down]) {
    transform: scale(0.97);
    transition-duration: 0.07s;
  }
  .art {
    flex: none;
    width: 52px;
    height: 52px;
    border-radius: var(--r-tile);
  }
  .words {
    min-width: 0;
  }
  .words > span {
    display: block;
  }
  .name {
    font-weight: 500;
  }
  .sub {
    color: var(--soft);
    font-size: 12.5px;
  }
</style>
