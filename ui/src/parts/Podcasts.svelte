<script lang="ts">
  // 播客：订的节目、下载好的几集、翻开一个节目看它的每一集。只在点了按钮时联网，下载好的断网也能听
  import { invoke } from '@tauri-apps/api/core';
  import Choice from './Choice.svelte';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import Menu, { type Item } from './Menu.svelte';
  import PlayGlyph from './PlayGlyph.svelte';
  import Spinner from './Spinner.svelte';
  import Switch from './Switch.svelte';
  import { queueUp } from '../lib/actions';
  import { t, when as day } from '../lib/lang.svelte';
  import { drag } from '../lib/os';
  import { choose, clock, player, send, span, type Episode } from '../lib/player.svelte';

  const show = $derived(player.shows.find((s) => s.id === player.pod));
  const face = (s: { cover: string | null; title: string }) => ({ cover: s.cover, album: s.title, title: s.title });

  // 订一个：像地址就直接订，不像就按名字去找
  let adding = $state(false);
  let text = $state('');
  const address = $derived(/^[a-z]+:\/\/\S+$/i.test(text.trim()) || /^[^\s/]+\.[a-z]{2,}(\/\S*)?$/i.test(text.trim()));
  const online = () => player.prefs.online || (player.say(t('播客要联网，先在设置里打开')), false);
  function submit(e: Event) {
    e.preventDefault();
    if (text.trim()) address ? subscribe(text.trim()) : find();
  }
  function subscribe(url: string) {
    if (!online()) return;
    player.busy = url;
    send({ do: 'podAdd', url });
  }
  function find() {
    if (!online()) return;
    player.busy = 'find';
    send({ do: 'podFind', q: text.trim() });
  }
  function look(id: number) {
    if (!online()) return;
    player.busy = 'look';
    send({ do: 'podLook', id });
  }
  // 订好以后把小窗收起来
  $effect(() => {
    if (player.pod) {
      adding = false;
      text = '';
      player.podFound = null;
    }
  });
  const had = $derived(new Set(player.shows.map((s) => s.url)));

  let menu = $state<{ x: number; y: number; title: string; items: Item[] } | null>(null);
  const under = (e: MouseEvent) => {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    return e.type === 'contextmenu' ? { x: e.clientX, y: e.clientY } : { x: r.left, y: r.bottom + 6 };
  };
  function more(e: MouseEvent) {
    menu = {
      ...under(e),
      title: t('播客'),
      items: [
        { label: t('读订阅列表…'), icon: 'into', note: 'OPML', run: () => void choose('opml').then((path) => path && online() && ((player.busy = 'look'), send({ do: 'podRead', path }))) },
        ...(player.shows.length ? [{ label: t('存一份订阅列表…'), icon: 'out', note: 'OPML', run: () => void invoke('feeds') } as Item] : []),
      ],
    };
  }

  // 一集能做的事
  const now = $derived(player.song?.talk ? player.song.id : 0);
  function play(e: Episode) {
    if (e.track && e.track === now) return send({ do: 'toggle' });
    if (!e.track) return online() ? send({ do: 'podGet', id: e.id, play: true }) : undefined;
    // 后面接着放同一个节目里下载好、没听完的
    const rest = player.kept.filter((k) => k.show === e.show && !k.done && k.date > e.date).reverse();
    send({ do: 'play', ids: [e.track, ...rest.map((k) => k.track)], start: 0 });
  }
  function menuOf(e: Episode, ev: MouseEvent) {
    ev.preventDefault();
    ev.stopPropagation();
    const track = e.track && player.byId.get(e.track);
    menu = {
      ...under(ev),
      title: e.title,
      items: [
        ...(track
          ? ([
              { label: t('下一首播放'), icon: 'playNext', run: () => queueUp([e.track], true) },
              { label: t('加到队列末尾'), icon: 'queue', run: () => queueUp([e.track], false) },
            ] as Item[])
          : [{ label: t('下载'), icon: 'into', run: () => online() && send({ do: 'podGet', id: e.id, play: false }) } as Item]),
        { label: e.done ? t('标成没听过') : t('标成听过了'), icon: 'check', run: () => send({ do: 'podDone', ids: [e.id], on: !e.done }) },
        ...(track
          ? ([
              { label: t('文件在哪'), icon: 'folder', run: () => void invoke('show', { path: track.path }) },
              'line',
              { label: t('删掉下载的文件'), icon: 'remove', run: () => send({ do: 'podFree', id: e.id }) },
            ] as Item[])
          : []),
      ],
    };
  }

  // 翻开的节目：挑着看、搜一搜，多了分批显示
  let only = $state<'all' | 'left' | 'kept'>('all');
  let q = $state('');
  let most = $state(60);
  let open = $state(0);
  let sure = $state(false);
  let long = $state(false);
  $effect(() => {
    void player.pod;
    [only, q, most, open, sure, long] = ['all', '', 60, 0, false, false];
  });
  const all = $derived(player.episodes?.show === player.pod ? player.episodes.list : []);
  const list = $derived.by(() => {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    return all.filter((e) => (only === 'all' || (only === 'left' ? !e.done : e.track)) && words.every((w) => `${e.title} ${e.about}`.toLowerCase().includes(w)));
  });
  const kept = $derived([...player.kept].sort((a, b) => +a.done - +b.done || +!a.at - +!b.at || b.date - a.date));
  const under2 = (e: Episode) => [e.date ? day(e.date) : '', e.secs ? span(e.secs) : ''].filter(Boolean).join(' · ');
</script>

{#snippet row(e: Episode, named: boolean)}
  {@const on = !!e.track && e.track === now}
  {@const wait = player.getting.indexOf(e.id)}
  {@const heard = on ? player.pos : e.at}
  <div class="ep" class:now={on} class:done={e.done} oncontextmenu={(ev) => menuOf(e, ev)} role="group" aria-label={e.title}>
    <button class="go" onclick={() => play(e)} title={e.track ? undefined : t('下载并播放')} aria-label={on && player.s.playing ? t('暂停 {0}', e.title) : e.track ? t('播放 {0}', e.title) : t('下载并播放 {0}', e.title)}>
      <span class="dial" style:--k={wait === 0 ? (player.part.id === e.id ? player.part.part : 0) : e.secs && heard ? heard / e.secs : 0} class:load={wait >= 0}><PlayGlyph playing={on && player.s.playing} size={17} /></span>
    </button>
    <button class="words" aria-expanded={open === e.id} onclick={() => (open = open === e.id ? 0 : e.id)}>
      <span class="name">{#if e.fresh}<i class="dot" title={t('新的')}></i>{/if}{e.title}</span>
      <span class="sub">{named ? `${player.shows.find((s) => s.id === e.show)?.title} · ` : ''}{under2(e)}{#if e.done}<b>{t('听完了')}</b>{:else if heard > 5}<b>{t('听到 {0}', clock(heard))}</b>{/if}{#if wait === 0}<b>{t('下载中 {0}%', Math.round((player.part.id === e.id ? player.part.part : 0) * 100))}</b>{:else if wait > 0}<b>{t('排着队')}</b>{/if}</span>
      {#if open === e.id}<span class="about rise">{e.about || t('这一集没写简介。')}</span>{/if}
    </button>
    {#if wait >= 0}<button class="btn icon" aria-label={t('不下载了')} title={t('不下载了')} onclick={() => send({ do: 'podStop', id: e.id })}><Icon name="close" size={16} /></button>
    {:else if !e.track}<button class="btn icon" aria-label={t('下载 {0}', e.title)} title={t('下载')} onclick={() => online() && send({ do: 'podGet', id: e.id, play: false })}><Icon name="into" size={16} /></button>
    {:else}<span class="have" title={t('已下载')}><Icon name="check" size={15} /></span>{/if}
    <button class="btn icon" aria-label={t('更多')} onclick={(ev) => menuOf(e, ev)}><Icon name="more" size={16} /></button>
  </div>
{/snippet}

<div class="page">
  {#if show}
    <div class="head tall" {...drag}>
      <button class="btn icon" aria-label={t('返回')} onclick={() => player.openPod(0)}><Icon name="back" /></button>
      <div class="big"><Cover track={face(show)} large /></div>
      <div class="grow">
        <h1 class="cut">{show.title}</h1>
        <p>{[show.author !== show.title ? show.author : '', t('{0} 集', show.count)].filter(Boolean).join(' · ')}</p>
        {#if show.about}<button class="blurb" class:long onclick={() => (long = !long)}>{show.about}</button>{/if}
        <div class="acts">
          {#if sure}<span class="ask">{t('下载好的文件也会一起删掉。')}</span><button class="btn clay" onclick={() => send({ do: 'podDrop', id: show.id })}>{t('退订')}</button><button class="btn" onclick={() => (sure = false)}>{t('取消')}</button>
          {:else}<button class="btn clay" disabled={!all.length} onclick={() => { const e = all.find((x) => x.at) ?? all.find((x) => !x.done) ?? all[0]; play(e); }}>{all.some((x) => x.at) ? t('接着听') : t('听最新的')}</button><button class="btn line" disabled={player.busy === 'look'} onclick={() => look(show.id)}>{#if player.busy === 'look'}<Spinner />{:else}<Icon name="fresh" size={16} />{/if}{t('看看有没有新的')}</button><button class="btn" onclick={() => (sure = true)}>{t('退订…')}</button>{/if}
        </div>
      </div>
    </div>
    <div class="tools">
      <Choice label={t('看哪些')} value={only} options={[['all', t('全部')], ['left', t('没听完')], ['kept', t('已下载')]]} onchange={(v) => { only = v; most = 60; }} />
      <input class="text" type="search" bind:value={q} spellcheck="false" aria-label={t('在这个节目里找')} placeholder={t('在这个节目里找')} />
    </div>
    {#each list.slice(0, most) as e (e.id)}{@render row(e, false)}{:else}{#if player.episodes}<p class="empty">{t('这里没有。')}</p>{/if}{/each}
    {#if list.length > most}<button class="btn line rest" onclick={() => (most += 100)}>{t('再显示 {0} 集', Math.min(100, list.length - most))}</button>{/if}
  {:else}
    <div class="head" {...drag}>
      <div class="grow" {...drag}>
        <h1>{t('播客')}</h1>
        <p>{player.shows.length ? t('订了 {0} 个', player.shows.length) : t('下载好的，断网也能听')}</p>
      </div>
      {#if player.shows.length}<button class="btn icon" disabled={player.busy === 'look'} aria-label={t('看看有没有新的')} title={t('看看有没有新的')} onclick={() => look(0)}>{#if player.busy === 'look'}<Spinner />{:else}<Icon name="fresh" />{/if}</button>{/if}
      <button class="btn icon" aria-label={t('更多')} title={t('更多')} onclick={more}><Icon name="more" /></button>
      {#if !adding}<button class="btn clay" onclick={() => (adding = true)}>{t('订一个播客')}</button>{/if}
    </div>

    {#if !player.prefs.online}
      <div class="note"><span>{t('订阅和下载要联网。打开后，也只在你点按钮时才连。')}</span><Switch on={false} label={t('允许联网')} onchange={(on) => player.set({ online: on })} /></div>
    {/if}

    {#if adding}
      <form class="box rise" onsubmit={submit}>
        <!-- svelte-ignore a11y_autofocus -->
        <input class="text" bind:value={text} autofocus spellcheck="false" aria-label={t('播客的名字或地址')} placeholder={t('播客的名字，或者节目单（RSS）的地址')} />
        <button class="btn clay" disabled={!text.trim() || !!player.busy}>{#if player.busy}<Spinner />{/if}{address ? t('订阅') : t('找一找')}</button>
        <button class="btn" type="button" onclick={() => { adding = false; player.podFound = null; }}>{t('取消')}</button>
        <small>{t('按名字找，会把这几个字发给苹果公开的播客目录，不用账号，别的都不发。')}</small>
      </form>
      {#if player.podFound}
        {#each player.podFound.found as [name, who, url], i (url + i)}
          <div class="hit rise" style:animation-delay="{i * 25}ms"><span class="pic"><Cover track={{ cover: null, album: name, title: name }} /></span><span class="words"><span class="cut name">{name}</span><span class="cut sub">{who}</span></span>
            {#if had.has(url)}<span class="have"><Icon name="check" size={15} />{t('订过了')}</span>{:else}<button class="btn line" disabled={!!player.busy} onclick={() => subscribe(url)}>{#if player.busy === url}<Spinner />{/if}{t('订阅')}</button>{/if}</div>
        {:else}<p class="empty">{t('没有找到“{0}”。试试别的写法，或者直接填节目单的地址。', player.podFound.q)}</p>{/each}
      {/if}
    {/if}

    {#if player.shows.length}
      <div class="grid">
        {#each player.shows as s, i (s.id)}
          <button class="show rise" style:animation-delay="{Math.min(i, 12) * 22}ms" onclick={() => player.openPod(s.id)}>
            <span class="art"><Cover track={face(s)} large />{#if s.fresh}<b class="badge mono" title={t('{0} 集新的', s.fresh)}>{s.fresh}</b>{/if}</span>
            <span class="cut name">{s.title}</span><span class="cut sub">{s.date ? day(s.date) : t('{0} 集', s.count)}</span>
          </button>
        {/each}
      </div>
      {#if kept.length}
        <h2>{t('下载好的')}</h2>
        {#each kept as e (e.id)}{@render row(e, true)}{/each}
      {/if}
    {:else if !adding}
      <div class="none"><div class="pot"><Cover track={{ cover: null, album: '播客', title: '' }} /></div><p>{t('还没有订播客。按名字找，或者填节目单的地址。从别的软件搬过来，点右上角的“⋯”读订阅列表。')}</p></div>
    {/if}
  {/if}
</div>

{#if menu}<Menu {...menu} onclose={() => (menu = null)} />{/if}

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
    flex: 1 1 260px;
    width: auto;
  }
  .box small {
    flex: 1 0 100%;
    color: var(--soft);
    font-size: 12px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(138px, 1fr));
    gap: 18px 16px;
    padding: 4px 8px 10px;
  }
  .show {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
  }
  .art {
    position: relative;
    display: block;
    aspect-ratio: 1;
    margin-bottom: 8px;
    border-radius: var(--r-tile);
    transition:
      transform 0.5s var(--spring),
      box-shadow 0.3s;
  }
  .show > * {
    flex: none;
    width: 100%;
  }
  .show:hover .art {
    transform: translateY(-3px);
  }
  .show:global([data-down]) .art {
    transform: scale(0.97);
    transition-duration: 0.07s;
  }
  .badge {
    position: absolute;
    top: 7px;
    right: 7px;
    min-width: 22px;
    padding: 2px 6px;
    border-radius: 11px;
    background: var(--clay);
    color: #fff;
    font-size: 11.5px;
    font-weight: 500;
    text-align: center;
  }
  h2 {
    margin: 20px 8px 6px;
    font-size: 17px;
  }
  .big {
    flex: none;
    width: 148px;
    height: 148px;
    border-radius: var(--r-tile);
  }
  .blurb {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    max-width: 640px;
    margin: 6px 0 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--soft);
    font-size: 12.5px;
    text-align: left;
    white-space: pre-line;
  }
  .blurb.long {
    -webkit-line-clamp: 12;
    line-clamp: 12;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 12px;
  }
  .ask {
    font-size: 13px;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin: 6px 8px 8px;
  }
  .tools .text {
    width: 220px;
  }
  .ep,
  .hit {
    display: flex;
    align-items: flex-start;
    gap: 4px;
    padding: 4px 6px 4px 4px;
    border-radius: 14px;
    transition: background-color 0.2s;
  }
  .ep {
    content-visibility: auto;
    contain-intrinsic-size: auto 60px;
  }
  .hit {
    align-items: center;
    gap: 12px;
    padding: 7px 8px;
  }
  .pic {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: var(--r-tile);
  }
  .ep:hover {
    background: var(--hover);
  }
  .ep.now {
    background: var(--tint);
  }
  .ep > .btn,
  .ep > .have {
    margin-top: 6px;
  }
  .go {
    flex: none;
    padding: 6px;
    border: 0;
    border-radius: 50%;
    background: none;
    transition: transform 0.5s var(--spring);
  }
  .go:global([data-down]) {
    transform: scale(0.9);
    transition-duration: 0.07s;
  }
  /* 圆圈一圈是整集，深色的一段是听到哪；下载时是下到哪 */
  .dial {
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border-radius: 50%;
    background:
      radial-gradient(closest-side, var(--paper) calc(100% - 3px), transparent calc(100% - 2px)),
      conic-gradient(var(--clay) calc(var(--k) * 360deg), var(--line) 0);
    color: var(--ink);
    transition: color 0.2s;
  }
  .go:hover .dial,
  .now .dial {
    color: var(--clay-text);
  }
  .words {
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 0;
    padding: 7px 6px;
    border: 0;
    background: none;
    text-align: left;
  }
  .hit .words {
    padding: 0;
  }
  .name {
    font-weight: 500;
  }
  .ep .name {
    overflow-wrap: anywhere;
  }
  .now .name {
    color: var(--clay-text);
  }
  .done .name {
    color: var(--soft);
    font-weight: 400;
  }
  .sub {
    color: var(--soft);
    font-size: 12.5px;
  }
  .sub b {
    margin-left: 8px;
    color: var(--clay-text);
    font-weight: 500;
  }
  .done .sub b {
    color: var(--soft);
  }
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 7px;
    border-radius: 50%;
    background: var(--clay);
    vertical-align: 2px;
  }
  .about {
    max-width: 700px;
    padding: 6px 0 4px;
    color: var(--soft);
    font-size: 13px;
    line-height: 1.65;
    white-space: pre-line;
    user-select: text;
  }
  .have {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    min-width: 34px;
    height: 34px;
    color: var(--clay-text);
    font-size: 12.5px;
  }
  .rest {
    display: flex;
    margin: 12px auto;
  }
  .empty {
    padding: 22px 8px;
    color: var(--soft);
    font-size: 13px;
  }
  .none {
    display: grid;
    justify-items: center;
    gap: 14px;
    padding: 60px 8px;
    color: var(--soft);
    text-align: center;
  }
  .none p {
    max-width: 420px;
  }
  .pot {
    width: 88px;
    height: 88px;
    border-radius: var(--r-tile);
    opacity: 0.8;
  }
</style>
