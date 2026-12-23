<script lang="ts" module>
  // 写给三个月后的话，写到一半去了别的页，回来还在
  let draft = { month: 0, text: '' };
</script>

<script lang="ts">
  // 猜你想听：几份今天的歌单，和一首一首的推荐。每首都写着为什么
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import Menu, { type Item } from './Menu.svelte';
  import PlayGlyph from './PlayGlyph.svelte';
  import Search, { type Go } from './Search.svelte';
  import { month, t } from '../lib/lang.svelte';
  import { mixName, mixNote, songMenu } from '../lib/actions';
  import { clock, player, reason, send, type Mix, type Track } from '../lib/player.svelte';
  import { drag } from '../lib/os';

  let { query = $bindable(), search = $bindable(), onplay, ongo, onlist, onmix, onstats }: { query: string; search?: HTMLInputElement; onplay: () => void; ongo: (to: Go) => void; onlist: () => void; onmix: (m: Mix) => void; onstats: () => void } = $props();

  // 上次看到第几批，今天之内接着
  const today = Math.floor(Date.now() / 60_000 - new Date().getTimezoneOffset()) / 1440 | 0;
  const kept = JSON.parse(localStorage.getItem('turn') ?? '{}');
  let turn = $state<number>(kept.day === today ? kept.turn : 0);
  // 刚打开、换一批、又听懂了一批歌的时候重算；切歌不重算，免得列表在眼前跳
  const heard = $derived(player.ears.done === player.ears.total ? player.ears.total : Math.floor(player.ears.done / 50));
  const size = $derived(player.tracks.length);
  const born = $derived(player.prefs.born);
  $effect(() => {
    void heard;
    void size;
    void born;
    send({ do: 'discover', turn });
    localStorage.setItem('turn', JSON.stringify({ day: today, turn }));
  });
  const song = (id: number) => player.byId.get(id);
  const picks = $derived((player.discover?.guess ?? []).flatMap((p) => { const s = song(p.id); return s ? [{ s, why: parts(p.why.map(reason).join(t('，#1')) || t('还没听过')) }] : []; }));
  // 理由里提到的歌名单独标出来：奇数段是歌名
  function parts(why: string) {
    return why.split(/(《[^》]*》|“[^”]*”|「[^」]*」)/);
  }
  // 换一批时图标转一圈，新来的一首一首落下来
  let turns = $state(0);
  const mixes = $derived((player.discover?.mixes ?? []).map((m) => ({ m, name: mixName(m), note: mixNote(m), four: covers(m.ids) })));
  const learning = $derived(player.ears.total > 0 && player.ears.done < player.ears.total && player.prefs.listen);

  function covers(ids: number[]) {
    const seen = new Set<string>();
    const out: Track[] = [];
    for (const id of ids) {
      const s = song(id);
      const k = s && (s.cover ?? (s.album || s.title));
      if (s && k && !seen.has(k)) {
        seen.add(k);
        out.push(s);
      }
      if (out.length === 4) break;
    }
    return out;
  }
  // 上个月的胶囊封好了，问一声要不要写一句
  let sealed = $state(0);
  const ask = $derived(player.discover?.ask && player.discover.ask !== sealed ? player.discover.ask : null);
  let note = $state('');
  $effect(() => {
    if (ask && draft.month === ask) note = draft.text;
  });
  function seal(text: string) {
    if (ask === null) return;
    send({ do: 'capsuleNote', month: ask, text });
    if (text.trim()) player.say(t('封好了，三个月后见'));
    sealed = ask;
    note = '';
    draft = { month: 0, text: '' };
    send({ do: 'discover', turn });
  }
  const see = (m: Mix) => m.kind === 'capsule' && send({ do: 'capsuleSeen', month: m.seed });
  let menu = $state<{ x: number; y: number; track: Track } | null>(null);
  const items = (s: Track): Item[] => songMenu([s]);
</script>

<div class="page">
  <div class="head" {...drag}>
    <div class="grow" {...drag}>
      <h1>{t('猜你想听')}</h1>
      <p>{learning ? t('正在听懂你的曲库，{0}/{1} 首', player.ears.done, player.ears.total) : t('只在这台电脑上算，听得越多越准')}</p>
    </div>
    <Search bind:query bind:box={search} {onplay} {ongo} {onlist} />
    <button class="btn line" onclick={onstats}><Icon name="chart" size={16} />{t('听歌统计')}</button>
  </div>

  {#if ask !== null}
    <form class="seal rise" onsubmit={(e) => { e.preventDefault(); seal(note); }}>
      <Icon name="clock" size={18} />
      <label for="seal">{t('{0}常听的歌封进时间胶囊了，三个月后打开。给那时的自己写一句？', month(ask))}</label>
      <input id="seal" class="text" maxlength="200" bind:value={note} oninput={(e) => (draft = { month: ask, text: e.currentTarget.value })} onkeydown={(e) => { if (!e.isComposing && e.keyCode !== 229 && e.key === 'Escape') { e.stopPropagation(); e.currentTarget.blur(); } }} />
      <button class="btn clay" disabled={!note.trim()}>{t('封上')}</button>
      <button type="button" class="btn" onclick={() => seal('')}>{t('不写了')}</button>
    </form>
  {/if}
  {#if mixes.length}
    <div class="mixes">
      {#each mixes as { m, name, note, four }, i (m.kind + m.seed)}
        <div class="mix rise" style:animation-delay="{i * 35}ms">
          <button class="open" onclick={() => { see(m); onmix(m); }} aria-label={t('打开{0}', name)}>
            <span class="art" class:one={four.length < 4}>{#each four.length < 4 ? four.slice(0, 1) : four as s (s.id)}<span><Cover track={s} large /></span>{/each}</span>
            <span class="cut name">{name}</span>
            <span class="cut note">{note}</span>
          </button>
          <button class="go" aria-label={t('播放{0}', name)} onclick={() => { see(m); player.play(m.ids.flatMap((i) => song(i) ?? [])); }}><PlayGlyph playing={false} size={18} /></button>
        </div>
      {/each}
    </div>
  {/if}

  <div class="bar">
    <h2>{t('这些你可能想听')}</h2>
    <button class="btn" onclick={() => { turn++; turns++; }}><span class="spin" style:transform="rotate({turns * 360}deg)"><Icon name="fresh" size={16} /></span>{t('换一批')}</button>
    <button class="btn clay" disabled={!picks.length} onclick={() => player.play(picks.map((p) => p.s))}>{t('全部播放')}</button>
  </div>
  <div class="picks" role="list" aria-label={t('猜你想听')}>
    {#each picks as { s, why }, i (s.id)}
      {@const now = s.id === player.s.current}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div class="pick rise" style:animation-delay="{Math.min(i, 14) * 18}ms" class:now role="listitem" oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY, track: s }; }} ondblclick={() => (now ? send({ do: 'toggle' }) : player.play(picks.map((p) => p.s), i))}>
        <button class="art" aria-label={now && player.s.playing ? t('暂停 {0}', s.title) : t('播放 {0}', s.title)} onclick={() => (now ? send({ do: 'toggle' }) : player.play(picks.map((p) => p.s), i))}><Cover track={s} /><span class="veil tile"><PlayGlyph playing={now && player.s.playing} size={20} /></span></button>
        <div class="words">
          <div class="cut title">{s.title}</div>
          <div class="cut sub">{s.artist || t('未知艺人')}</div>
          <div class="cut why">{#each why as w, k}{#if k % 2}<b>{w}</b>{:else}{w}{/if}{/each}</div>
        </div>
        <span class="mono time">{clock(s.secs)}</span>
        <button class="btn icon" aria-label={t('不想听这首')} title={t('不想听这首')} onclick={() => { send({ do: 'snooze', ids: [s.id], days: 30 }); player.say(t('30 天内不再推荐《{0}》', s.title)); send({ do: 'discover', turn }); }}><Icon name="close" size={15} /></button>
      </div>
    {/each}
  </div>
</div>
{#if menu}{#key menu}<Menu title={menu.track.title} items={items(menu.track)} x={menu.x} y={menu.y} onclose={() => (menu = null)} />{/key}{/if}

<style>
  .page {
    height: 100%;
    overflow: hidden scroll;
    padding: 0 var(--page) 168px;
  }
  .seal {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 10px;
    margin: 0 8px 16px;
    padding: 12px 14px;
    border-radius: 16px;
    background: var(--card);
    box-shadow: inset 0 0 0 1px var(--line);
    font-size: 13px;
  }
  .seal label {
    flex: 1 1 280px;
  }
  .seal .text {
    flex: 1 1 220px;
    width: auto;
  }
  /* 一排放不下就横着滑 */
  .mixes {
    display: flex;
    gap: 18px;
    margin: -5px -22px 0;
    padding: 5px 30px 8px;
    overflow: auto hidden;
  }
  .mixes::-webkit-scrollbar {
    height: 0;
  }
  .mix {
    position: relative;
    flex: 1 0 142px;
    max-width: 190px;
    min-width: 0;
  }
  .open {
    display: block;
    width: 100%;
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
    transition: transform 0.5s var(--spring);
  }
  .open:global([data-down]) {
    transform: scale(0.965);
    transition-duration: 0.07s;
  }
  .open > span {
    display: block;
  }
  .open .art {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4%;
    aspect-ratio: 1;
    margin-bottom: 8px;
  }
  .open .art.one {
    display: block;
  }
  .open .art > span {
    display: block;
    min-width: 0;
    aspect-ratio: 1;
    border-radius: var(--r-tile);
  }
  /* 悬停时四块陶片轻轻散开，按下去又收拢 */
  .open .art > span {
    transition: translate 0.55s var(--spring);
  }
  .mix:hover .art:not(.one) > span {
    translate: var(--dx) var(--dy);
  }
  .art > span:nth-child(odd) {
    --dx: -2.5px;
  }
  .art > span:nth-child(even) {
    --dx: 2.5px;
  }
  .art > span:nth-child(-n + 2) {
    --dy: -2.5px;
  }
  .art > span:nth-child(n + 3) {
    --dy: 2.5px;
  }
  .mix:hover .one > span {
    translate: 0 -3px;
  }
  .mix .open:global([data-down]) .art > span {
    translate: 0 0;
    transition-duration: 0.08s;
  }
  .name {
    font-weight: 500;
  }
  .note,
  .sub,
  .time {
    color: var(--soft);
    font-size: 12.5px;
  }
  .go {
    position: absolute;
    top: 0;
    right: 0;
    margin: calc(100% - 46px) 8px 0 0;
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--clay);
    color: #fffdf8;
    box-shadow: 0 2px 10px rgb(40 24 14 / 0.3);
    opacity: 0;
    translate: 0 6px;
    transition:
      opacity 0.2s,
      translate 0.4s var(--spring),
      scale 0.4s var(--spring);
  }
  .mix:hover .go,
  .go:focus-visible {
    opacity: 1;
    translate: 0 0;
  }
  .go:global([data-down]) {
    scale: 0.88;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 20px 8px 8px;
  }
  .bar h2 {
    flex: 1;
    font-size: 19px;
  }
  .picks {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 330px), 1fr));
    gap: 2px 10px;
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 8px;
    border-radius: 16px;
    transition: background-color 0.18s;
  }
  .pick:hover {
    background: var(--hover);
  }
  .pick .art {
    position: relative;
    flex: none;
    width: 48px;
    height: 48px;
    padding: 0;
    border: 0;
    border-radius: var(--r-tile);
    background: var(--sunk);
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
  .pick:hover .veil,
  .art:focus-visible .veil {
    opacity: 1;
  }
  .words {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-weight: 500;
  }
  .now .title,
  .why b {
    color: var(--clay-text);
  }
  .why {
    color: var(--soft);
    font-size: 12px;
  }
  .why b {
    font-weight: 500;
  }
  .spin {
    display: inline-flex;
    transition: transform 0.7s var(--spring);
  }
  .pick > .btn {
    margin-left: -6px;
    opacity: 0;
  }
  .pick:hover > .btn,
  .pick > .btn:focus-visible {
    opacity: 1;
  }
  .pick .art {
    transition: scale 0.4s var(--spring);
  }
  .pick .art:global([data-down]) {
    scale: 0.93;
    transition-duration: 0.07s;
  }
</style>
