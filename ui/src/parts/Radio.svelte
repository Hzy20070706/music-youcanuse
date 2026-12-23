<script lang="ts">
  // 网络电台：自己填地址，点了才连
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import PlayGlyph from './PlayGlyph.svelte';
  import Switch from './Switch.svelte';
  import { t } from '../lib/lang.svelte';
  import { drag } from '../lib/os';
  import { flip } from 'svelte/animate';
  import { fade } from 'svelte/transition';
  import { player, pulse, send, still, type Station } from '../lib/player.svelte';

  // 正在加或改的那个；id 是 0 就是新的
  let form = $state<Station | null>(null);
  const on = $derived(player.s.radio);
  const host = (url: string) => url.replace(/^https?:\/\//, '').split(/[/?]/)[0];
  const good = $derived(!!form && /^https?:\/\/[^\s/]+/.test(form.url.trim()));
  function save(e: Event) {
    e.preventDefault();
    if (!form || !good) return;
    send({ do: 'stationPut', id: form.id, name: form.name, url: form.url.trim() });
    form = null;
  }
  const play = (s: Station) => send(on?.id === s.id ? { do: 'toggle' } : { do: 'tune', id: s.id });
</script>

<div class="page">
  <div class="head" {...drag}>
    <div class="grow" {...drag}>
      <h1>{t('电台')}</h1>
      <p>{player.stations.length ? t('{0} 个', player.stations.length) : t('自己填地址的网络电台')}</p>
    </div>
    {#if !form}<button class="btn clay" onclick={() => (form = { id: 0, name: '', url: '' })}>{t('加一个电台')}</button>{/if}
  </div>

  {#if !player.prefs.online}
    <div class="note"><span>{t('听电台要联网。打开后，也只在你点播放时连那个台的地址。')}</span><Switch on={false} label={t('允许联网')} onchange={(online) => player.set({ online })} /></div>
  {/if}

  {#if form}
    <form class="box rise" onsubmit={save}>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="text" bind:value={form.url} autofocus spellcheck="false" aria-label={t('电台地址')} placeholder={t('电台地址，http 开头；M3U、PLS 的地址也行')} />
      <input class="text" bind:value={form.name} aria-label={t('电台名字')} placeholder={t('名字，不填就用网址')} />
      <button class="btn clay" disabled={!good}>{form.id ? t('存好') : t('加进来#1')}</button>
      <button class="btn" type="button" onclick={() => (form = null)}>{t('取消')}</button>
    </form>
  {/if}

  {#each player.stations as s, i (s.id)}
    {@const now = on?.id === s.id}
    <div class="station rise" style:animation-delay="{Math.min(i, 12) * 26}ms" class:now animate:flip={{ duration: still() ? 0 : 320 }} out:fade={{ duration: still() ? 0 : 140 }}>
      <button class="go" onclick={() => play(s)} aria-label={now && player.s.playing ? t('暂停 {0}', s.name) : t('播放 {0}', s.name)}>
        <span class="art"><Cover track={{ cover: null, album: s.name, title: '' }} />{#if now && player.s.playing}<span class="veil pulse" {@attach pulse} aria-hidden="true">▁▁▁▁</span>{/if}<span class="veil act" class:lone={!(now && player.s.playing)}><PlayGlyph playing={now && player.s.playing} size={20} /></span></span>
        <span class="words"><span class="cut name">{s.name}</span><span class="cut sub">{now && player.s.playing ? (on.waiting ? t('正在连…') : on.song || t('正在播放')) : host(s.url)}</span></span>
      </button>
      <button class="btn icon" aria-label={t('改 {0}', s.name)} title={t('改名字和地址')} onclick={() => (form = { ...s })}><Icon name="pen" size={16} /></button>
      <button class="btn icon" aria-label={t('删掉 {0}', s.name)} title={t('删掉')} onclick={() => send({ do: 'stationDrop', id: s.id })}><Icon name="remove" size={16} /></button>
    </div>
  {:else}
    {#if !form}<div class="none"><div class="pot"><Cover track={{ cover: null, album: '电台', title: '' }} /></div><p>{t('还没有电台。把你常听的台的播放地址填进来就行，陶音不自带台单。')}</p></div>{/if}
  {/each}
</div>

<style>
  .page {
    height: 100%;
    overflow: hidden scroll;
    padding: 0 var(--page) 168px;
  }
  .note {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin: 0 8px 14px;
    padding: 11px 16px;
    border-radius: 14px;
    background: var(--tint);
    font-size: 13px;
  }
  .box {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: 0 8px 14px;
  }
  .box .text {
    flex: 1 1 180px;
    width: auto;
  }
  .box .text:first-of-type {
    flex: 2 1 300px;
  }
  .station {
    display: flex;
    align-items: center;
    gap: 4px;
    padding-right: 6px;
    border-radius: 14px;
    transition: background-color 0.2s;
  }
  .station:hover {
    background: var(--hover);
  }
  .station.now {
    background: var(--tint);
  }
  .go {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 13px;
    min-width: 0;
    padding: 8px;
    border: 0;
    border-radius: 14px;
    background: none;
    text-align: left;
    transition: transform 0.5s var(--spring);
  }
  .go:global([data-down]) {
    transform: scale(0.99);
    transition-duration: 0.07s;
  }
  .art {
    position: relative;
    flex: none;
    width: 46px;
    height: 46px;
    border-radius: var(--r-tile);
  }
  .veil {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    border-radius: var(--r-tile);
    background: rgb(30 24 18 / 0.42);
    color: #fff;
    opacity: 0;
    transition: opacity 0.18s;
  }
  .station:hover .veil,
  .now .lone,
  .pulse,
  .go:focus-visible .act {
    opacity: 1;
  }
  .station:hover .pulse {
    opacity: 0;
  }
  .pulse {
    font: 13px/1 var(--mono);
    letter-spacing: -0.5px;
  }
  .words {
    display: grid;
    min-width: 0;
  }
  .name {
    font-weight: 500;
  }
  .now .name {
    color: var(--clay-text);
  }
  .sub {
    color: var(--soft);
    font-size: 12.5px;
  }
  .none {
    display: grid;
    justify-items: center;
    gap: 14px;
    padding: 60px 8px;
    color: var(--soft);
    text-align: center;
  }
  .pot {
    width: 88px;
    height: 88px;
    border-radius: var(--r-tile);
    opacity: 0.8;
  }
</style>
