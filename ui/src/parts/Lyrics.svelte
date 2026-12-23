<script lang="ts">
  // 歌词：跟着唱到哪走到哪，点一行就从那里放；可以手动滚着看，停手几秒后自己回来
  import Choice from './Choice.svelte';
  import Icon from './Icon.svelte';
  import Poster from './Poster.svelte';
  import { t } from '../lib/lang.svelte';
  import { player, send, still, type Track } from '../lib/player.svelte';

  let { track }: { track: Track } = $props();
  const p = $derived(player.prefs);
  $effect(() => {
    void p.lyricScript;
    send({ do: 'lyrics', id: track.id });
  });
  const lyric = $derived(player.lyrics?.id === track.id ? player.lyrics : null);
  const lines = $derived(lyric?.lines ?? []);

  let at = $state(-1);
  let box = $state<HTMLElement>();
  // 每一拍看一眼唱到第几行，换行了才动界面
  const find = () => {
    if (!lyric?.timed) return -1;
    const now = player.live - lyric.shift + 0.12;
    let [lo, hi] = [0, lines.length];
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (lines[mid].t <= now) lo = mid + 1;
      else hi = mid;
    }
    return lo - 1;
  };
  $effect(() => {
    void player.pos;
    void lines;
    const n = find();
    if (n !== at) at = n;
    return player.onFrame(() => {
      const n = find();
      if (n !== at) at = n;
    });
  });
  // 手动滚过之后先不抢
  let mine = 0;
  let hush = false;
  function scrolled() {
    if (!hush) mine = performance.now();
  }
  $effect(() => {
    const el = box?.children[at < 0 ? 0 : at] as HTMLElement | undefined;
    if (!box || !el || editing !== null || performance.now() - mine < 3500) return;
    const to = lyric?.timed ? el.offsetTop - box.clientHeight * 0.38 + el.offsetHeight / 2 : 0;
    hush = true;
    box.scrollTo({ top: to, behavior: still() ? 'auto' : 'smooth' });
    setTimeout(() => (hush = false), 700);
  });
  const song = $derived(track.id);
  $effect(() => {
    void song;
    mine = 0;
  });

  let poster = $state(false);
  // 图片那张纸要挪到最外层才能盖住播放条；挪动会丢焦点，补回来
  const lift = (el: HTMLElement) => {
    document.querySelector('.app')?.append(el);
    el.querySelector<HTMLElement>('.sheet')?.focus();
  };
  let editing = $state<string | null>(null);
  // 正在写的是哪首的词。写到一半换了歌也不收走，存的时候还是存给它
  let whose = $state.raw<Track>();
  const write = (text: string) => {
    whose = track;
    editing = text;
  };
  const setting = (change: Partial<typeof p>) => player.set(change);
  const shift = $derived(lyric?.shift ?? 0);
  function online() {
    player.busy = 'lyrics';
    send({ do: 'findLyrics', id: track.id });
  }
</script>

<div class="lyrics" style:--size="{p.lyricSize}">
  {#if editing !== null}
    <textarea bind:value={editing} spellcheck="false" aria-label={t('编辑歌词')} placeholder={t('把歌词贴在这里。前面带 [01:23.45] 这样的时间，就会跟着唱走。')} onkeydown={(e) => e.stopPropagation()}></textarea>
    <div class="row">
      <button class="btn clay" onclick={() => { send({ do: 'lyricSave', id: whose?.id ?? track.id, text: editing }); editing = null; }}>{t('存好')}</button>
      <button class="btn" onclick={() => (editing = null)}>{t('取消')}</button>
      <span class="dim">{whose && whose.id !== track.id ? `《${whose.title}》 · ` : ''}{t('只存在陶音里，不改音乐文件')}</span>
    </div>
  {:else if lyric && !lines.length}
    <div class="none">
      <p>{t('这首还没有歌词。')}</p>
      <div class="row">
        <button class="btn line" onclick={() => write('')}>{t('自己贴一份')}</button>
        {#if p.online}<button class="btn line" disabled={player.busy === 'lyrics'} onclick={online}><Icon name="globe" size={16} />{player.busy === 'lyrics' ? t('正在找…') : t('上网找')}</button>{/if}
      </div>
      <p class="dim">{p.online ? t('会把歌名和艺人发给 lrclib.net，别的不发。') : t('把同名的 .lrc 放在歌旁边也行。想上网找，先到设置里打开联网。')}</p>
    </div>
  {:else if lyric}
    <div class="lines" class:timed={lyric.timed} bind:this={box} onscroll={scrolled}>
      {#each lines as l, i}
        <button class:now={i === at} class:past={i < at} disabled={!lyric.timed} onclick={() => { mine = 0; player.seek(Math.max(0, l.t + shift)); }}>
          <span>{l.text || (lyric.timed ? '♪' : '\u00a0')}</span>{#if l.also && p.lyricAlso}<i>{l.also}</i>{/if}
        </button>
      {/each}
    </div>
    <div class="row tools">
      <button class="btn icon" aria-label={t('字小一点')} title={t('字小一点')} onclick={() => setting({ lyricSize: Math.max(0.7, +(p.lyricSize - 0.15).toFixed(2)) })}><small>A</small></button>
      <button class="btn icon" aria-label={t('字大一点')} title={t('字大一点')} onclick={() => setting({ lyricSize: Math.min(1.9, +(p.lyricSize + 0.15).toFixed(2)) })}><big>A</big></button>
      <Choice label={t('简繁')} value={p.lyricScript} options={[['as', t('原文')], ['hans', '简'], ['hant', '繁']]} onchange={(lyricScript) => setting({ lyricScript })} />
      {#if lines.some((l) => l.also)}<button class="btn" class:on={p.lyricAlso} aria-pressed={p.lyricAlso} onclick={() => setting({ lyricAlso: !p.lyricAlso })}>{t('翻译')}</button>{/if}
      {#if lyric.timed}
        <span class="shift"><button class="btn icon" aria-label={t('歌词早一点')} title={t('歌词早一点')} onclick={() => send({ do: 'lyricShift', id: track.id, by: -0.25 })}>−</button><button class="mono btn" title={t('点一下归零')} onclick={() => send({ do: 'lyricShift', id: track.id, by: 0 })}>{shift > 0 ? '+' : ''}{shift.toFixed(2)}s</button><button class="btn icon" aria-label={t('歌词晚一点')} title={t('歌词晚一点')} onclick={() => send({ do: 'lyricShift', id: track.id, by: 0.25 })}>+</button></span>
      {/if}
      <button class="btn icon" aria-label={t('编辑歌词')} title={t('编辑歌词')} onclick={() => write(lyric.raw)}><Icon name="pen" size={16} /></button>
      <button class="btn icon" aria-label={t('歌词做成图片')} title={t('歌词做成图片')} onclick={() => (poster = true)}><Icon name="picture" size={16} /></button>
    </div>
  {/if}
</div>

{#if poster && lines.length}<div class="out" {@attach lift}><Poster {track} {lines} start={at} onclose={() => (poster = false)} /></div>{/if}

<style>
  .out {
    display: contents;
  }
  .lyrics {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .lines {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden auto;
    padding: 12vh 6px 30vh 0;
    -webkit-mask-image: linear-gradient(transparent, #000 16%, #000 80%, transparent);
    mask-image: linear-gradient(transparent, #000 16%, #000 80%, transparent);
  }
  .lines::-webkit-scrollbar {
    width: 0;
  }
  .lines button {
    display: block;
    width: 100%;
    padding: calc(5px * var(--size)) 10px;
    border: 0;
    border-radius: 12px;
    background: none;
    color: var(--soft);
    font: 500 calc(19px * var(--size)) / 1.5 var(--serif);
    text-align: left;
    overflow-wrap: anywhere;
    transform-origin: 10px 50%;
    transition:
      color 0.35s,
      opacity 0.35s,
      transform 0.6s var(--spring);
  }
  .lines:not(.timed) {
    padding-top: 20px;
  }
  .lines:not(.timed) button {
    color: var(--ink);
    font-size: calc(16px * var(--size));
  }
  .timed button:hover {
    background: var(--hover);
  }
  /* 唱过的也要看得清，只淡一点点；译文本来就淡，不再叠一层 */
  .timed .past {
    opacity: 0.9;
  }
  .timed .past i {
    opacity: 1;
  }
  .timed button:global([data-down]) {
    transform: scale(0.985);
    transition-duration: 0.07s;
  }
  .timed .now {
    transform: scale(1.045);
    color: var(--clay-text);
  }
  i {
    display: block;
    font-family: var(--sans);
    font-size: 0.68em;
    font-weight: 400;
    font-style: normal;
    opacity: 0.94;
  }
  .row {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding-top: 10px;
  }
  .tools .btn {
    height: 28px;
  }
  .tools .btn.icon {
    width: 28px;
  }
  .shift {
    display: inline-flex;
    align-items: center;
  }
  .shift .mono {
    padding: 0 2px;
    font-size: 12px;
  }
  .none {
    margin: auto 0;
  }
  .dim {
    color: var(--soft);
    font-size: 12.5px;
  }
  textarea {
    flex: 1;
    width: 100%;
    min-height: 120px;
    padding: 12px 14px;
    border: 0;
    border-radius: 14px;
    background: var(--card);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: 13px/1.7 var(--mono);
    resize: none;
    -webkit-user-select: text;
    user-select: text;
  }
</style>
