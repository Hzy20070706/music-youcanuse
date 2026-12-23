<script lang="ts">
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import PlayGlyph from './PlayGlyph.svelte';
  import Slider from './Slider.svelte';
  import { hint } from '../lib/keys';
  import { t as say } from '../lib/lang.svelte';
  import { keepOpen } from '../lib/cone';
  import { pan } from '../lib/gesture';
  import { clock, player, send, still } from '../lib/player.svelte';
  import { fade } from 'svelte/transition';
  import { artKey, coverIn, coverOut } from '../lib/move';

  let { open, queueOpen, soundOpen, onopen, onqueue, onsound }: { open: boolean; queueOpen: boolean; soundOpen: boolean; onopen: () => void; onqueue: () => void; onsound: () => void } = $props();

  const s = $derived(player.s);
  const t = $derived(player.current);
  const elapsed = $derived(clock(player.pos));
  let rest = $state(false);
  // 切歌时文字往哪边滑，看队列是往前走还是往回走
  let dir = $state(1);
  let was = { index: 0, id: null as number | null };
  let sweep = $state(false);
  $effect.pre(() => {
    if (s.current !== was.id) {
      dir = s.index < was.index ? -1 : 1;
      sweep = was.id !== null;
      setTimeout(() => (sweep = false), 380);
    }
    was = { index: s.index, id: s.current };
  });
  const slide = (_: Element, o: { dir: number; quick?: boolean }) => ({
    duration: still() ? 0 : o.quick ? 150 : 380,
    css: (t: number) => {
      const k = 1 - (1 - t) ** 3;
      return `opacity:${k};transform:translateX(${(1 - k) * 18 * o.dir}px)`;
    },
  });

  // 上一首、下一首：点一下切歌，按住变成快退快进，越按越快
  let timer = 0;
  let skimmed = false;
  const stop = () => clearTimeout(timer);
  const holdable = (d: 1 | -1) => ({
    onpointerdown: (e: PointerEvent) => {
      if (e.button) return;
      skimmed = false;
      let n = 0;
      const go = () => {
        skimmed = true;
        send({ do: 'seekBy', by: d * Math.min(12, 3 + n++ * 0.7) });
        timer = window.setTimeout(go, 220);
      };
      stop();
      timer = window.setTimeout(go, 420);
    },
    onpointerup: stop,
    onpointerleave: stop,
    onpointercancel: stop,
    onclick: () => {
      if (!skimmed && t?.talk) send({ do: 'seekBy', by: d > 0 ? 30 : -15 });
      else if (!skimmed) player.step(d);
      skimmed = false;
    },
  });
  let turns = $state(0);

  // 在播放条上左右滑切歌，往上滑展开，往下滑收起；跟手，没滑够就弹回去
  let pull = $state({ x: 0, y: 0, on: false });
  // 横滑和弹回的时候，封面和字只在卡片里面动，不滑出边
  let inside = $state(false);
  let calm = 0;
  const swipe: Parameters<typeof pan>[0] = {
    limit: { x: 72, y: 96 },
    move: (axis, v) => {
      clearTimeout(calm);
      inside = axis === 'x';
      if (axis === 'x') pull = { x: Math.sign(v) * Math.min(90, Math.abs(v)) * 0.6, y: 0, on: true };
      else pull = { x: 0, y: (open ? Math.max(0, v) : Math.min(0, v)) * 0.16, on: true };
    },
    done: (axis, way) => {
      pull = { x: 0, y: 0, on: false };
      calm = window.setTimeout(() => (inside = false), 520);
      if (!t || !way) return;
      if (axis === 'x') player.step(way < 0 ? 1 : -1);
      else if (way < 0 !== open) onopen();
    },
  };
  let mini: HTMLElement | undefined = $state();

  const BARS = ' ▁▂▃▄▅▆▇█';
  const FLAT = '▁'.repeat(12);
  // 大频谱展开时不画小的；平时和进度条在同一拍更新，只触发一次重绘
  $effect(() =>
    player.onFrame((b, beat) => {
      if (!mini || open || beat % 3) return;
      if (still()) {
        if (mini.textContent !== FLAT) mini.textContent = FLAT;
        return;
      }
      let line = '';
      for (let i = 1; i < 25; i += 2) line += BARS[Math.round((Math.max(b[i], b[i + 1]) / 255) * 7) + 1];
      mini.textContent = line;
    }),
  );
  // 窄窗口里音量收成一个按钮，悬停弹出滑块；斜着移过去也不会半路关掉
  let peek = $state(false);
  const guard = (el: HTMLElement) => {
    if (peek) return keepOpen(el.querySelector('button')!, el.querySelector('.pop')!, () => (peek = false));
  };
  const wheel = (e: WheelEvent) => {
    if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
    e.preventDefault();
    e.stopPropagation();
    player.volumeBy(-Math.sign(e.deltaY) * 0.03);
  };
  const repeatTip = $derived({ off: say('循环：关'), all: say('循环整个队列'), one: say('单曲循环') }[s.repeat]);
</script>

<section class="card slab" class:loose={!pull.on} aria-label={say('播放控制')} data-drop="next" style:--dx="{pull.x}px" style:--dy="{pull.y}px" {@attach pan(swipe)}>
  <div class="hint">{say('松手，排到下一首')}</div>
  <div class="top">
    <button class="what" class:inside disabled={!t} onclick={onopen} aria-label={open ? say('收起正在播放') : say('展开正在播放')}>
      <span class="slot">
        {#if t && !open}
          <span class="art" in:coverIn={{ key: 'cover' }} out:coverOut={{ key: 'cover' }}>{#key artKey(t)}<span class="face" transition:fade={{ duration: 260 }}><Cover track={t} /></span>{/key}</span>
        {:else if t}
          <Icon name="down" />
        {/if}
      </span>
      <span class="stack">{#key s.radio?.id ?? s.current}<span class="words" in:slide={{ dir }} out:slide={{ dir: -dir, quick: true }}>
        <span class="cut title">{t?.title ?? say('还没有在放的歌')}</span>
        <span class="cut sub">{t ? t.artist || say('未知艺人') : say('挑一首，双击就能听')}</span>
      </span>{/key}</span>
    </button>

    <div class="keys">
      <button class="btn icon" data-tip={t?.talk ? say('后退 15 秒') : `${say('上一首')}  ${hint('previous')}`} aria-label={t?.talk ? say('后退 15 秒') : say('上一首')} data-k="previous" disabled={!t} {...holdable(-1)}>{#if t?.talk}<span class="leap"><Icon name="earlier" size={24} /><b>15</b></span>{:else}<Icon name="prev" size={19} />{/if}</button>
      <button class="play" data-k="play" aria-label={s.playing ? say('暂停') : say('播放')} disabled={!t} onclick={() => send({ do: 'toggle' })}><PlayGlyph playing={s.playing} /></button>
      <button class="btn icon" data-tip={t?.talk ? say('前进 30 秒') : `${say('下一首')}  ${hint('next')}`} aria-label={t?.talk ? say('前进 30 秒') : say('下一首')} data-k="next" disabled={!t} {...holdable(1)}>{#if t?.talk}<span class="leap"><Icon name="later" size={24} /><b>30</b></span>{:else}<Icon name="next" size={19} />{/if}</button>
    </div>

    <div class="side">
      <span class="mini" bind:this={mini} class:off={!s.playing} class:gone={open} aria-hidden="true">▁▁▁▁▁▁▁▁▁▁▁▁</span>
      <button class="btn icon love" class:on={t?.loved} disabled={!t || !!s.radio || t.talk} aria-pressed={t?.loved ?? false} data-tip="{t?.loved ? say('不再喜欢') : say('喜欢')}  {hint('love')}" aria-label={t?.loved ? say('不再喜欢这首') : say('喜欢这首')} data-k="love" onclick={() => player.love()}><Icon name={t?.loved ? 'hearted' : 'heart'} /></button>
      <button class="btn icon" class:on={s.shuffle} aria-pressed={s.shuffle} data-tip="{say('随机播放')}  {hint('shuffle')}" aria-label={say('随机播放')} data-k="shuffle" onclick={() => send({ do: 'shuffle' })}><Icon name="shuffle" /></button>
      <button class="btn icon rep" class:on={s.repeat !== 'off'} data-tip="{repeatTip}  {hint('repeat')}" aria-label={repeatTip} data-k="repeat" onclick={() => { turns++; send({ do: 'repeat' }); }}>
        <span class="spin" style:transform="rotate({turns * 180}deg)"><Icon name="repeat" /></span>{#if s.repeat === 'one'}<b>1</b>{/if}
      </button>
      <div class="vol" class:peek onwheel={wheel} role="group" aria-label={say('音量')} onpointerenter={() => (peek = true)} {@attach guard}>
        <button class="btn icon" data-tip="{say('静音')}  {hint('mute')}" aria-label={s.muted ? say('取消静音') : say('静音')} data-k="mute" onclick={() => send({ do: 'mute' })}><svg class="horn" class:mute={s.muted || s.volume === 0} style:--v={s.volume} width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 9.500v5h3.500L12 18.500v-13L7.500 9.500z" /><path class="wave" class:up={s.volume > 0.02} d="M15.500 9a4.200 4.200 0 0 1 0 6" /><path class="wave" class:up={s.volume > 0.5} d="M18 6.500a8 8 0 0 1 0 11" /><path class="cross" d="M16 9.500l5 5M21 9.500l-5 5" /></svg></button>
        <span class="pop"><Slider label={say('音量')} magnet value={s.muted ? 0 : s.volume} text="{Math.round(s.volume * 100)}%" bubble={(v) => `${Math.round(v * 100)}%`} flash={player.nudge} oninput={(to) => send({ do: 'volume', to })} /></span>
      </div>
      <button class="btn icon tune" class:on={soundOpen || s.sleep !== 0 || s.a !== null || player.speed !== 1} aria-pressed={soundOpen} data-tip="{say('声音')}  {hint('sound')}" aria-label={say('声音')} data-k="sound" onclick={onsound}><Icon name="sound" /></button>
      <button class="btn icon tip-end" class:on={queueOpen} aria-pressed={queueOpen} data-tip="{say('播放队列')}  {hint('queue')}" aria-label={say('播放队列')} data-k="queue" onclick={onqueue}><Icon name="queue" /></button>
    </div>
  </div>

  <div class="bar">
    <span class="mono">{elapsed}</span>
    <Slider
      label={say('播放进度')}
      {sweep}
      value={s.dur ? player.pos / s.dur : 0}
      text={say('{0}，共 {1}', elapsed, clock(s.dur))}
      marks={s.dur ? [s.a, s.b].flatMap((x) => (x === null ? [] : [x / s.dur])) : []}
      step={s.dur ? 5 / s.dur : 0}
      disabled={!s.dur}
      bubble={(v) => clock(v * s.dur)}
      onchange={(v) => player.seek(v * s.dur)}
    />
    {#if s.radio}<span class="mono total live" class:beat={!s.radio.waiting && s.playing}>{say('直播')}</span>{:else}<button class="mono total" aria-label={rest ? say('改看总时长') : say('改看剩余时间')} onclick={() => (rest = !rest)}>{rest ? `-${clock(Math.max(0, Math.ceil(s.dur - player.pos)))}` : clock(s.dur)}</button>{/if}
  </div>
</section>

<style>
  .card {
    width: min(100%, 880px);
    margin: 0 auto;
    padding: 12px 14px 8px;
    --slab: var(--slab-card);
    border-radius: var(--r-card);
    background: var(--card);
    box-shadow:
      var(--shadow);
    position: relative;
    pointer-events: auto;
    touch-action: none;
    transform: translateY(var(--dy));
    will-change: transform;
  }
  .top {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: 12px;
  }
  .leap {
    position: relative;
    display: grid;
    place-items: center;
  }
  .leap b {
    position: absolute;
    top: 9px;
    font-size: 7.5px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .what {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 0;
    border: 0;
    border-radius: 10px;
    background: none;
    text-align: left;
    transition: transform 0.5s var(--spring);
  }
  .inside {
    clip-path: inset(-12px -12px -12px -14px round 24px);
  }
  .what:global([data-down]) {
    transform: scale(0.975);
    transition-duration: 0.07s;
  }
  .slot {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    color: var(--soft);
    width: 46px;
    height: 46px;
    border-radius: var(--r-tile);
    background: var(--sunk);
  }
  .art {
    position: absolute;
    inset: 0;
    border-radius: var(--r-tile);
  }
  .face {
    position: absolute;
    inset: 0;
    border-radius: var(--r-tile);
  }
  .slot,
  .stack {
    transform: translateX(var(--dx));
  }
  .live {
    color: var(--soft);
  }
  .live.beat {
    color: var(--clay-text);
  }
  .loose,
  .loose .slot,
  .loose .stack {
    transition: transform 0.5s var(--spring);
  }
  .stack {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .stack > .words {
    grid-area: 1 / 1;
  }
  .spin {
    display: grid;
    transition: transform 0.6s var(--spring);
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
  .wave,
  .cross {
    transform-origin: 12px 12px;
    transition:
      opacity 0.2s,
      transform 0.4s var(--spring);
  }
  .wave {
    opacity: 0;
    transform: scale(0.75);
  }
  .wave.up {
    opacity: 1;
    transform: none;
  }
  .horn.mute .wave {
    opacity: 0;
    transform: scale(0.6);
  }
  .cross {
    opacity: 0;
    transform: scale(0.5);
    transform-origin: 18px 12px;
  }
  .horn.mute .cross {
    opacity: 1;
    transform: none;
  }
  .words,
  .words > span {
    display: block;
    min-width: 0;
  }
  .title {
    font-weight: 550;
  }
  .sub {
    color: var(--soft);
    font-size: 12.5px;
  }
  .keys,
  .side,
  .vol,
  .bar {
    display: flex;
    align-items: center;
  }
  .keys {
    gap: 8px;
  }
  .play {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    border: 0;
    border-radius: 50%;
    background: var(--clay);
    color: #fffdf8;
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.22),
      0 2px 8px rgb(169 88 62 / 0.32);
    transition:
      transform 0.55s var(--spring),
      background-color 0.18s,
      box-shadow 0.3s var(--ease);
  }
  .play:hover {
    transform: scale(1.045);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.22),
      0 4px 14px rgb(169 88 62 / 0.4);
  }
  .play:global([data-down]) {
    transform: scale(0.9);
    background: var(--clay-deep);
    box-shadow: inset 0 2px 5px rgb(80 30 15 / 0.35);
    transition-duration: 0.07s;
  }
  .play:disabled {
    background: var(--sunk);
    color: var(--faint);
    box-shadow: none;
    transform: none;
  }
  .side {
    justify-content: flex-end;
    gap: 2px;
    min-width: 0;
  }
  .mini {
    width: 100px;
    margin-right: 8px;
    overflow: hidden;
    contain: strict;
    height: 13px;
    color: var(--clay);
    font: 12px/1 var(--glyph);
    letter-spacing: 1px;
    white-space: pre;
    transition: opacity 0.4s;
  }
  .mini.off {
    opacity: 0.35;
  }
  .mini.gone {
    opacity: 0;
  }
  .rep b {
    position: absolute;
    top: 12px;
    left: 14.5px;
    font: 700 8px/10px var(--sans);
  }
  .vol {
    width: 116px;
    padding-right: 8px;
  }
  .pop {
    display: flex;
    flex: 1;
  }
  .bar {
    gap: 10px;
    margin-top: 6px;
    color: var(--soft);
    font-size: 11px;
  }
  .bar .mono {
    min-width: 34px;
  }
  .bar .total {
    position: relative;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    text-align: right;
  }
  /* 字小，能点的地方大一圈 */
  .bar .total::after {
    content: '';
    position: absolute;
    inset: -6px -8px;
  }
  .bar .total:hover {
    color: var(--ink);
  }
  .bar .total:global([data-down]) {
    color: var(--ink);
    scale: 0.92;
  }
  @media (max-width: 1060px) {
    .mini {
      display: none;
    }
  }
  @media (max-width: 760px) {
    .vol {
      position: relative;
      width: auto;
      padding: 0;
    }
    .pop {
      position: absolute;
      right: -34px;
      bottom: calc(100% + 14px);
      width: 176px;
      padding: 9px 16px;
      border: 0 solid transparent;
      border-image: var(--slab-menu) 25 fill / 25px stretch;
      border-radius: var(--r-menu);
      box-shadow:
        var(--shadow);
      opacity: 0;
      transform: translateY(8px) scale(0.96);
      transform-origin: 70% 100%;
      visibility: hidden;
      transition:
        transform 0.2s var(--ease),
        opacity 0.15s,
        visibility 0s 0.2s;
    }
    .peek .pop,
    .vol:focus-within .pop,
    .pop:has(:global(.lit)) {
      opacity: 1;
      transform: none;
      visibility: visible;
      transition:
        transform 0.42s var(--spring),
        opacity 0.15s;
    }
    .vol :global([data-tip]::after) {
      display: none;
    }
    .top {
      gap: 6px;
    }
    .keys {
      gap: 3px;
    }
  }
  /* 再窄就放不下了：随机、循环让出位置（按 S、R 照样能用），不然会盖住“下一首” */
  @media (max-width: 720px) {
    .side :global([data-k='shuffle']),
    .side :global([data-k='repeat']) {
      display: none;
    }
  }
</style>
