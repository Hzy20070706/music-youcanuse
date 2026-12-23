<script lang="ts">
  import { tick } from 'svelte';
  // 只画看得见的几行，上万首也不卡
  import { onMount } from 'svelte';
  import { fly } from 'svelte/transition';
  import { putIn, queueUp, remove, songMenu, stars } from '../lib/actions';
  import { hint } from '../lib/keys';
  import { t as say } from '../lib/lang.svelte';
  import { mac } from '../lib/os';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import Menu from './Menu.svelte';
  import PlayGlyph from './PlayGlyph.svelte';
  import { carry } from '../lib/gesture';
  import { clock, player, send, still, type List, type Track, pulse } from '../lib/player.svelte';

  export type By = 'title' | 'artist' | 'album' | 'secs' | 'added' | 'plays' | 'last' | 'year' | 'rating';
  export type Sort = { by: By; down: boolean } | null;
  let { tracks, header, sort, onsort, album = false, list }: { /** 专辑页：封面在页头，每行只写曲序 */ album?: boolean; tracks: Track[]; header?: import('svelte').Snippet; sort?: Sort; onsort?: (s: Sort) => void; /** 正开着的歌单：可以拖着排、可以移出 */ list?: List } = $props();

  // 点一下升序，再点降序，第三下回到原来的顺序
  const turn = (by: By) => onsort?.(sort?.by !== by ? { by, down: false } : sort.down ? null : { by, down: true });

  const mixed = $derived(new Set(tracks.map((t) => t.artist)).size > 1);

  const ROW = $derived(album && !mixed ? 44 : 56);
  let top = $state(0);
  let height = $state(600);
  let headHeight = $state(0);
  // 选中的歌；anchor 是 Shift 连选的起点
  let picked = $state.raw(new Set<number>());
  let anchor = 0;
  let menu = $state<{ tracks: Track[]; x: number; y: number } | null>(null);
  const one = (id: number) => (picked = new Set([id]));
  const chosen = $derived(picked.size > 1 ? tracks.filter((t) => picked.has(t.id)) : []);
  function choose(e: MouseEvent, i: number) {
    const id = tracks[i].id;
    if (e.shiftKey) {
      const [a, b] = [Math.min(anchor, i), Math.max(anchor, i)];
      picked = new Set(tracks.slice(a, b + 1).map((t) => t.id));
      return;
    }
    anchor = i;
    if (mac ? e.metaKey : e.ctrlKey) {
      const next = new Set(picked);
      if (!next.delete(id)) next.add(id);
      picked = next;
    } else one(id);
  }

  const inset = $derived(headHeight);
  const from = $derived(Math.max(0, Math.floor((top - inset) / ROW) - 4));
  const to = $derived(Math.min(tracks.length, Math.ceil((top - inset + height) / ROW) + 4));

  // 正在放的那一行有一层淡淡的底色；换歌时底色滑到下一行，隔得太远就直接过去
  const nowAt = $derived(tracks.findIndex((t) => t.id === player.s.current));
  let glide = $state(false);
  let wasAt = -1;
  $effect.pre(() => {
    glide = wasAt >= 0 && nowAt >= 0 && Math.abs(nowAt - wasAt) < 14;
    wasAt = nowAt;
  });
  // 刚打开这一页时，前面几行依次浮上来；之后滚动不再重复
  let fresh = $state(true);
  onMount(() => {
    const t = setTimeout(() => (fresh = false), 700);
    return () => clearTimeout(t);
  });

  // 正在放的那首滚出了视野，就浮出一颗圆按钮，点一下滚回去
  let box: HTMLElement;
  const CARD = 130;
  const orderable = $derived(!!list && !list.rule && !sort);
  const away = $derived.by(() => {
    if (nowAt < 0) return 0;
    const y = inset + nowAt * ROW - top;
    return y + ROW < (onsort ? 40 : 0) ? -1 : y > height - CARD ? 1 : 0;
  });
  export function reveal() {
    if (nowAt < 0) return;
    const to = Math.max(0, inset + nowAt * ROW - (height - CARD) / 2);
    // 隔得太远就先跳到附近再滑过去，免得一路飞
    if (Math.abs(to - box.scrollTop) > height * 2) box.scrollTop = to + Math.sign(box.scrollTop - to) * height;
    box.scrollTo({ top: to, behavior: still() ? 'auto' : 'smooth' });
    one(tracks[nowAt].id);
    anchor = nowAt;
  }

  const play = (i: number) =>
    tracks[i].id === player.s.current ? send({ do: 'toggle' }) : player.play(tracks, i);

  function openMenu(e: MouseEvent, track: Track) {
    e.preventDefault();
    e.stopPropagation();
    if (!picked.has(track.id)) one(track.id);
    menu = { tracks: chosen.length > 1 ? chosen : [track], x: e.clientX, y: e.clientY };
  }
  // 把一行歌拖到播放条上是“下一首”，拖到队列里是“加到末尾”
  function lift(e: PointerEvent, t: Track) {
    if (e.button || e.shiftKey || e.pointerType === 'touch' || (e.target as Element).closest('.tools')) return;
    const many = picked.has(t.id) && chosen.length > 1 ? chosen : [t];
    const ids = many.map((x) => x.id);
    const art = (e.currentTarget as Element).querySelector('.art > .tile:not(.veil)') ?? document.querySelector('.big .tile')!;
    carry(
      e,
      () => {
        const card = document.createElement('div');
        const name = document.createElement('span');
        const pic = document.createElement('span');
        card.className = 'ghost';
        name.className = 'cut';
        name.textContent = many.length > 1 ? say('{0} 首', many.length) : t.title;
        pic.append(art.cloneNode(true));
        card.append(pic, name);
        return card;
      },
      (where) => {
        if (where === 'next' || where === 'end') return queueUp(ids, where === 'next');
        const [kind, n] = where.split(':');
        const to = kind === 'list' && player.lists.find((l) => l.id === Number(n));
        if (to) putIn(to, ids);
        else if (kind === 'row' && list) {
          // 放到第 n 行前面
          const before = tracks[Number(n)]?.id;
          if (before !== undefined && ids.includes(before)) return;
          const rest = list.ids.filter((x) => !ids.includes(x));
          const at = before === undefined ? rest.length : rest.indexOf(before);
          rest.splice(at < 0 ? rest.length : at, 0, ...ids);
          send({ do: 'listOrder', id: list.id, ids: rest });
        }
      },
    );
  }
  function key(e: KeyboardEvent, i: number) {
    if (e.target !== e.currentTarget) return;
    // 只算眼前看得见的：全选之后又搜索，筛掉的那些不能一起动
    const many = chosen.length > 1 && picked.has(tracks[i].id) ? chosen.map((t) => t.id) : [tracks[i].id];
    if (e.key === 'Enter') play(i);
    else if (e.key.toLowerCase() === 'a' && (mac ? e.metaKey : e.ctrlKey)) {
      picked = new Set(tracks.map((t) => t.id));
      e.preventDefault();
      e.stopPropagation();
    } else if (e.key === 'Delete' || (mac && e.key === 'Backspace')) {
      if (list && !list.rule) {
        send({ do: 'listTake', id: list.id, ids: many });
        player.say(say('从“{0}”里移出了 {1} 首', list.name, many.length), true);
      } else if (!list) remove(many);
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      const row = e.currentTarget as HTMLElement;
      const next = (e.key === 'ArrowDown' ? row.nextElementSibling : row.previousElementSibling) as HTMLElement | null;
      e.preventDefault();
      e.stopPropagation();
      if (next?.classList.contains('row')) {
        next.focus();
        const to = i + (e.key === 'ArrowDown' ? 1 : -1);
        if (e.shiftKey) picked = new Set(tracks.slice(Math.min(anchor, to), Math.max(anchor, to) + 1).map((t) => t.id));
        else {
          one(tracks[to].id);
          anchor = to;
        }
      }
      else if (e.key === 'ArrowUp') return document.querySelector<HTMLElement>('.search input')?.focus();
    } else if (['Home', 'End', 'PageUp', 'PageDown'].includes(e.key)) {
      const page = Math.max(1, Math.floor((height - 200) / ROW));
      const to = { Home: 0, End: tracks.length - 1, PageUp: i - page, PageDown: i + page }[e.key] ?? i;
      e.preventDefault();
      e.stopPropagation();
      void leap(Math.max(0, Math.min(tracks.length - 1, to)));
    }
  }
  /** 键盘一下子走很远：先滚过去，等那行画出来再给焦点 */
  async function leap(to: number) {
    box.scrollTop = to === 0 ? 0 : inset + to * ROW - (height - CARD) / 2;
    top = box.scrollTop;
    await tick();
    box.querySelector<HTMLElement>(`[aria-posinset="${to + 1}"]`)?.focus();
    one(tracks[to].id);
    anchor = to;
  }
  // Tab 只在列表里停一次，不然几千行要按几千下才走得出去。停在上次走到的、正在放的，或者第一行
  let last = $state(-1);
  const stop = $derived([last, nowAt].find((x) => x >= from && x < to) ?? from);
</script>

<div class="scroll" class:one={album} class:mixed bind:this={box} bind:clientHeight={height} onscroll={(e) => { top = e.currentTarget.scrollTop; menu = null; }}>
  <div bind:offsetHeight={headHeight} class:stick={onsort} class:afloat={top > 6}>
    {@render header?.()}
    {#if onsort && tracks.length}
      <div class="row cols">
        <span></span>
        {#each [['title', say('标题')], ['album', say('专辑#1')], ['secs', say('时长')]] as [By, string][] as [by, name]}
          <button class="btn {by}" class:on={sort?.by === by} aria-label={say('按{0}排序', name)} onclick={() => turn(by)}>{name}<b class:down={sort?.down} class:lit={sort?.by === by}>↑</b></button>
        {/each}
      </div>
    {/if}
  </div>
  <div class="body" style:height="{tracks.length * ROW}px">
    {#if nowAt >= 0}<i class="mark" class:glide style:height="{ROW}px" style:transform="translateY({nowAt * ROW}px)"></i>{/if}
    <div role="list" class:fresh aria-label={say('歌曲')} style:transform="translateY({from * ROW}px)">
      {#each tracks.slice(from, to) as t, n (t.id)}
        {@const i = from + n}
        {@const now = t.id === player.s.current}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
        <div
          class="row"
          class:now
          class:picked={picked.has(t.id)}
          class:gone={player.gone.has(t.id)}
          style:--n={fresh ? n : null}
          role="listitem"
          tabindex={i === stop ? 0 : -1}
          aria-setsize={tracks.length}
          aria-posinset={i + 1}
          aria-current={now ? 'true' : undefined}
          onfocus={() => (last = i)}
          data-drop={orderable ? `row:${i}` : undefined}
          onclick={(e) => choose(e, i)}
          ondblclick={(e) => !e.shiftKey && play(i)}
          onkeydown={(e) => key(e, i)}
          onpointerdown={(e) => lift(e, t)}
          oncontextmenu={(e) => openMenu(e, t)}
        >
          <button class="art" tabindex="-1" aria-label={now && player.s.playing ? say('暂停 {0}', t.title) : say('播放 {0}', t.title)} onclick={() => play(i)}>
            {#if album}<span class="mono no">{t.no || i + 1}</span>{:else}<Cover track={t} />{/if}
            {#if now}<span class="veil pulse tile" class:rest={!player.s.playing} {@attach pulse} aria-hidden="true">▁▁▁▁</span>{/if}
            <span class="veil act tile"><PlayGlyph playing={now && player.s.playing} size={20} /></span>
          </button>
          <div class="name">
            <div class="cut title">{t.title}{#if t.rating}<span class="stars" aria-label={stars(t.rating)}>{'★'.repeat(t.rating)}</span>{/if}</div>
            {#if !album || mixed}<div class="cut sub">{player.gone.has(t.id) ? say('文件不在原处了') : t.artist || say('未知艺人')}</div>{/if}
          </div>
          {#if !album}<div class="cut album">{t.album}</div>{/if}
          <div class="mono time">{clock(t.secs)}</div>
          <div class="tools">
          <button class="btn icon love" class:on={t.loved} tabindex="-1" aria-label={t.loved ? say('不再喜欢') : say('喜欢')} aria-pressed={t.loved} onclick={() => player.love(t)}><Icon name={t.loved ? 'hearted' : 'heart'} size={16} /></button>
          <button class="btn icon dots" tabindex="-1" aria-label={say('更多操作')} onclick={(e) => openMenu(e, t)}><Icon name="more" /></button>
          </div>
        </div>
      {/each}
    </div>
  </div>
</div>

{#if away && !player.toast}
  <button class="back-to" aria-label={say('回到正在放的歌')} title="{say('回到正在放的歌')}  {hint('reveal')}" onclick={reveal} transition:fly={{ y: 10, duration: still() ? 0 : 240 }}><span class:up={away < 0}><Icon name="down" size={17} /></span></button>
{/if}
{#if menu}
  {#key menu}<Menu title={menu.tracks.length > 1 ? say('选了 {0} 首', menu.tracks.length) : menu.tracks[0].title} items={songMenu(menu.tracks, list)} x={menu.x} y={menu.y} onclose={() => (menu = null)} />{/key}
{/if}

<style>
  .scroll {
    height: 100%;
    overflow: hidden scroll;
    padding: 0 var(--page) 168px;
  }
  .body {
    position: relative;
    contain: strict;
  }
  .row {
    display: grid;
    grid-template-columns: 40px minmax(0, 1.25fr) minmax(0, 1fr) 52px 68px;
    align-items: center;
    gap: 14px;
    height: 56px;
    padding: 0 8px;
    border-radius: 16px;
    transition:
      background-color 0.18s var(--ease),
      transform 0.5s var(--spring);
  }
  /* 按下整行时微微一沉；按的是行里的按钮就只动按钮 */
  .row:not(.cols):active:not(:has(button:active)) {
    background: var(--press);
    transform: scale(0.992);
    transition-duration: 0.07s;
  }
  .stick {
    position: sticky;
    top: -14px;
    z-index: 5;
    margin: 0 calc(-1 * var(--page));
    padding: 0 var(--page);
    background: var(--paper);
    transition: box-shadow 0.25s;
  }
  .stick.afloat {
    box-shadow: 0 1px 0 var(--line);
  }
  .cols {
    height: 30px !important;
    background: none !important;
  }
  .cols .btn {
    justify-content: flex-start;
    height: 24px;
    margin-left: -7px;
    padding: 0 7px;
    gap: 3px;
    border-radius: 6px;
    font-size: 12px;
    justify-self: start;
  }
  .cols .secs {
    margin: 0 -7px 0 0;
    justify-self: end;
    white-space: nowrap;
  }
  .cols b {
    width: 0;
    overflow: hidden;
    font-weight: 400;
    opacity: 0;
    transition:
      transform 0.45s var(--spring),
      opacity 0.2s;
  }
  .cols b.lit {
    width: auto;
    opacity: 1;
  }
  .cols b.down {
    transform: rotate(180deg);
  }
  .row:hover {
    background: var(--hover);
  }
  .row.picked {
    background: var(--press);
  }
  .row:focus-visible {
    outline-offset: -2px;
    box-shadow: none;
  }
  .art {
    position: relative;
    width: 40px;
    height: 40px;
    padding: 0;
    border: 0;
    border-radius: var(--r-tile);
    background: var(--sunk);
    transition: transform 0.5s var(--spring);
  }
  .art:global([data-down]) {
    transform: scale(0.9);
    transition-duration: 0.07s;
  }
  .back-to {
    position: absolute;
    bottom: 128px;
    left: calc(50% - 18px);
    z-index: 41;
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--card);
    color: var(--ink);
    box-shadow:
      inset 0 0 0 1px var(--line),
      var(--shadow);
    scale: 1;
    transition: scale 0.5s var(--spring);
  }
  .back-to:global([data-down]) {
    scale: 0.88;
    transition-duration: 0.07s;
  }
  .back-to span {
    display: grid;
    transition: rotate 0.45s var(--spring);
  }
  .back-to .up {
    rotate: 180deg;
  }
  .mark {
    position: absolute;
    inset: 0 0 auto;
    border-radius: 16px;
    background: var(--tint);
    animation: soak 0.3s;
  }
  .one .mark {
    border-radius: 12px;
  }
  .mark.glide {
    transition: transform 0.6s var(--spring);
  }
  @keyframes soak {
    from {
      opacity: 0;
    }
  }
  .fresh .row {
    animation: float 0.42s var(--ease) backwards;
    animation-delay: calc(min(var(--n), 14) * 18ms);
  }
  @keyframes float {
    from {
      opacity: 0;
      transform: translateY(9px);
    }
  }
  /* 专辑页 */
  .one .row {
    grid-template-columns: 34px minmax(0, 1fr) 52px 68px;
    border-radius: 12px;
  }
  .one:not(.mixed) .row {
    height: 44px;
  }
  .one .art {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    background: none;
  }
  .no {
    color: var(--soft);
    font-size: 12.5px;
  }
  .one .veil {
    background: none;
    color: var(--clay-text);
  }
  .one .row.now .no,
  .one .row:hover .no {
    opacity: 0;
  }
  .veil {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    border-radius: inherit;
    background: rgb(28 22 18 / 0.52);
    color: #fffaf3;
    opacity: 0;
    transition: opacity 0.18s;
  }
  .pulse {
    opacity: 1;
    color: #f0b79d;
    font: 11px/1 var(--glyph);
    letter-spacing: 1px;
    contain: strict;
  }
  .pulse.rest {
    color: rgb(255 250 243 / 0.65);
  }
  .row:hover .act {
    opacity: 1;
  }
  .row:hover .pulse {
    opacity: 0;
  }
  .title {
    font-weight: 500;
  }
  .stars {
    margin-left: 7px;
    color: var(--clay-text);
    font-size: 10px;
    letter-spacing: 1px;
    vertical-align: 1px;
  }
  .row:global([data-over]) {
    box-shadow: inset 0 2px 0 var(--clay);
  }
  .now .title {
    color: var(--clay-text);
  }
  .sub,
  .album,
  .time {
    color: var(--soft);
    font-size: 12.5px;
  }
  .time {
    text-align: right;
    font-size: 12px;
  }
  .tools {
    display: flex;
  }
  .dots,
  .love {
    opacity: 0;
  }
  .love.on {
    color: var(--clay);
  }
  .love.on :global(svg) {
    animation: beat 0.5s var(--spring);
  }
  @keyframes beat {
    from {
      transform: scale(0.4);
    }
  }
  /* 文件不在原处了 */
  .gone > :not(.tools) {
    opacity: 0.45;
  }
  .row:hover .tools > *,
  .picked .tools > *,
  .love.on {
    opacity: 1;
  }
  @media (max-width: 760px) {
    .row {
      grid-template-columns: 40px minmax(0, 1fr) 52px 68px;
      gap: 12px;
    }
    .album {
      display: none;
    }
  }
</style>
