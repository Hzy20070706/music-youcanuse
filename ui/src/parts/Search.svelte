<script lang="ts" module>
  export type Go = { artist?: string; album?: string; list?: number };
</script>

<script lang="ts">
  // 搜索框和联想：边打边出歌、艺人、专辑、歌单和歌词里的句子，拼音和首字母也认
  import { fly } from 'svelte/transition';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { hint } from '../lib/keys';
  import { t } from '../lib/lang.svelte';
  import { player, send, still, type Track } from '../lib/player.svelte';

  let { query = $bindable(), box = $bindable(), onplay, ongo, onlist }: { query: string; box?: HTMLInputElement; /** 回车：放第一首 */ onplay: () => void; ongo: (to: Go) => void; /** 从联想往下走进列表 */ onlist: () => void } = $props();

  type Row = { key: string; kind: 'song' | 'artist' | 'album' | 'list' | 'word' | 'close' | 'old'; name: string; note: string; track?: Track; run: () => void };
  let open = $state(false);
  let at = $state(-1);
  let old = $state<string[]>(JSON.parse(localStorage.getItem('searched') ?? '[]'));
  function keep() {
    const q = query.trim();
    if (!q) return;
    old = [q, ...old.filter((x) => x !== q)].slice(0, 6);
    localStorage.setItem('searched', JSON.stringify(old));
  }

  $effect(() => {
    if (query.trim()) send({ do: 'search', q: query });
  });
  const rows = $derived.by((): Row[] => {
    const q = query.trim();
    if (!q) return old.map((x) => ({ key: 'o' + x, kind: 'old', name: x, note: '', run: () => (query = x) }));
    const f = player.found;
    if (!f || f.q !== query) return [];
    const song = (id: number) => player.byId.get(id);
    const out: Row[] = [];
    for (const id of f.ids.slice(0, 5)) {
      const s = song(id);
      if (s) out.push({ key: 's' + id, kind: 'song', name: s.title, note: s.artist, track: s, run: () => player.play([s]) });
    }
    for (const a of f.artists) out.push({ key: 'a' + a.name, kind: 'artist', name: a.name, note: t('{0} 首', a.n), run: () => ongo({ artist: a.name }) });
    for (const a of f.albums) out.push({ key: 'b' + a.name, kind: 'album', name: a.name, note: a.artist, track: song(a.id), run: () => ongo({ album: a.name }) });
    for (const l of player.lists) if (l.name.toLowerCase().includes(q.toLowerCase())) out.push({ key: 'l' + l.id, kind: 'list', name: l.name, note: t('{0} 首', l.ids.length), run: () => ongo({ list: l.id }) });
    for (const w of f.words) {
      const s = song(w.id);
      if (s) out.push({ key: 'w' + w.id, kind: 'word', name: s.title, note: w.line, track: s, run: () => player.play([s]) });
    }
    if (f.close) out.push({ key: 'c', kind: 'close', name: f.close, note: '', run: () => (query = f.close!) });
    return out;
  });
  $effect(() => {
    void query;
    at = -1;
  });
  const heads = $derived({ song: t('歌曲'), artist: t('艺人'), album: t('专辑'), list: t('歌单'), word: t('歌词里有'), close: t('是不是想找'), old: t('最近搜过') });
  const shown = $derived(open && rows.length > 0);

  function pick(r: Row) {
    keep();
    r.run();
    if (r.kind !== 'old' && r.kind !== 'close') {
      open = false;
      if (r.kind === 'artist' || r.kind === 'album' || r.kind === 'list') box?.blur();
    }
  }
  function keys(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Enter') {
      if (shown && at >= 0) pick(rows[at]);
      else if (query.trim()) {
        keep();
        open = false;
        onplay();
      }
    } else if (e.key === 'ArrowDown') {
      if (shown && at < rows.length - 1) at++;
      else {
        open = false;
        onlist();
      }
    } else if (e.key === 'ArrowUp' && shown) at = Math.max(-1, at - 1);
    else if (e.key === 'Escape' && !query) open = false;
    else return;
    if (e.key === 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
  }
  // 命中的字加重一点
  function parts(name: string) {
    const i = name.toLowerCase().indexOf(query.trim().toLowerCase());
    return i < 0 || !query.trim() ? [name, '', ''] : [name.slice(0, i), name.slice(i, i + query.trim().length), name.slice(i + query.trim().length)];
  }
  const id = $props.id();
</script>

<div class="search-wrap">
  <label class="search"
    ><Icon name="search" size={16} /><input
      bind:this={box}
      bind:value={query}
      onkeydown={keys}
      onfocus={() => (open = true)}
      onblur={() => (open = false)}
      oninput={() => (open = true)}
      type="text"
      placeholder="{t('搜索')}  {hint('find')}"
      aria-label={t('搜索曲库')}
      role="combobox"
      aria-expanded={shown}
      aria-controls="{id}-list"
      aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined}
      autocomplete="off"
      spellcheck="false"
    />{#if query}<button class="wipe" aria-label={t('清空搜索')} onpointerdown={(e) => e.preventDefault()} onclick={() => (query = '')}><Icon name="close" size={13} /></button>{/if}</label
  >
  {#if shown}
    <div class="hits slab small" id="{id}-list" role="listbox" aria-label={t('联想')} transition:fly={{ y: -6, duration: still() ? 0 : 140 }}>
      {#each rows as r, i (r.key)}
        {#if r.kind !== rows[i - 1]?.kind}<p>{heads[r.kind]}</p>{/if}
        <!-- 先拦住按下，输入框才不会先失去焦点把这里关掉 -->
        <button id="{id}-{i}" role="option" aria-selected={i === at} class:at={i === at} tabindex="-1" onpointerdown={(e) => e.preventDefault()} onpointermove={() => (at = i)} onclick={() => pick(r)}>
          {#if r.track}<span class="art"><Cover track={r.track} /></span>{:else}<Icon name={r.kind === 'artist' ? 'person' : r.kind === 'list' ? 'list' : r.kind === 'old' ? 'clock' : 'search'} size={16} />{/if}
          <span class="cut name">{#each parts(r.name) as p, k}{#if k === 1}<b>{p}</b>{:else}{p}{/if}{/each}</span>
          {#if r.note}<span class="cut note">{r.note}</span>{/if}
        </button>
      {/each}
      {#if !query.trim()}<button class="clear" tabindex="-1" onpointerdown={(e) => e.preventDefault()} onclick={() => { old = []; localStorage.removeItem('searched'); }}>{t('清空搜索记录')}</button>{/if}
    </div>
  {/if}
</div>

<style>
  .search-wrap {
    position: relative;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 200px;
    height: 34px;
    padding: 0 7px 0 11px;
    border-radius: var(--r-key);
    background: var(--card);
    color: var(--soft);
    box-shadow: inset 0 0 0 1px var(--line);
    transition: box-shadow 0.2s var(--ease);
  }
  .search:focus-within {
    box-shadow:
      inset 0 0 0 1px var(--clay),
      0 0 0 3px var(--glow);
  }
  input {
    width: 100%;
    min-width: 0;
    border: 0;
    outline: 0 !important;
    background: none;
    box-shadow: none !important;
    color: var(--ink);
    -webkit-user-select: text;
    user-select: text;
  }
  input::placeholder {
    color: var(--soft);
  }
  .wipe {
    display: grid;
    flex: none;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: none;
    color: inherit;
  }
  .wipe:hover {
    background: var(--press);
  }
  .hits {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 45;
    width: 320px;
    max-height: min(60vh, 460px);
    overflow: auto;
    padding: 5px;
    --slab: var(--slab-menu);
    border-radius: var(--r-menu);
    background: var(--card);
    box-shadow: var(--shadow);
  }
  p {
    padding: 6px 9px 3px;
    color: var(--soft);
    font-size: 11.5px;
  }
  .hits button {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    min-height: 34px;
    padding: 4px 9px;
    border: 0;
    border-radius: calc(var(--r-menu) - 5px);
    background: none;
    text-align: left;
  }
  .hits button.at {
    background: var(--hover);
  }
  .hits button:global([data-down]) {
    background: var(--press);
  }
  .hits :global(svg:not(.tile)) {
    flex: none;
    width: 26px;
    color: var(--soft);
  }
  .art {
    flex: none;
    width: 26px;
    height: 26px;
    border-radius: var(--r-tile);
  }
  .name {
    flex: 0 1 auto;
    min-width: 60px;
  }
  .name b {
    color: var(--clay-text);
    font-weight: 600;
  }
  .note {
    flex: 1 1 0;
    min-width: 0;
    color: var(--soft);
    font-size: 12.5px;
    text-align: right;
  }
  .hits .clear {
    justify-content: center;
    color: var(--soft);
    font-size: 12px;
  }
  @media (max-width: 760px) {
    .search {
      width: 130px;
    }
    .hits {
      width: 280px;
    }
  }
</style>
