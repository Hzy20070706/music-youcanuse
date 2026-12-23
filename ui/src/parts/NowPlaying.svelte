<script lang="ts">
  import { fade } from 'svelte/transition';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import Rings from './Rings.svelte';
  import { away, clock, hash, player, still, type Track } from '../lib/player.svelte';
  import { pan } from '../lib/gesture';
  import { drag } from '../lib/os';
  import { t } from '../lib/lang.svelte';
  import { hint } from '../lib/keys';
  import { invoke } from '@tauri-apps/api/core';
  import Choice from './Choice.svelte';
  import Lyrics from './Lyrics.svelte';
  import Memo from './Memo.svelte';
  import Notes from './Notes.svelte';
  import Similar from './Similar.svelte';
  import { artKey, coverIn, coverOut, faceIn, faceOut } from '../lib/move';

  let { track, side = $bindable(), onclose, onmini }: { track: Track; /** 右边看什么 */ side: 'about' | 'lyrics' | 'similar'; onclose: () => void; onmini: () => void } = $props();
  const face = $derived(player.prefs.face);

  // 每首歌换一个动词
  const verbs = ['揉泥中', '拉坯中', '慢烧中', '上釉中', '回响中', '转盘中', '开窑中', '晾坯中', '打磨中'] as const;
  const verb = $derived(t(verbs[hash(track.title) % verbs.length]));
  // 状态词像在终端里一样，一个字一个字打出来
  const said = $derived(player.s.radio?.waiting ? t('正在连…') : player.s.playing ? `${verb}…` : t('停在这里'));
  let typed = $state('');
  $effect(() => {
    const full = [...said];
    if (still()) return void (typed = said);
    typed = full[0];
    let n = 1;
    const timer = setInterval(() => {
      typed = full.slice(0, ++n).join('');
      if (n >= full.length) clearInterval(timer);
    }, 70);
    return () => clearInterval(timer);
  });
  const elapsed = $derived(clock(player.pos));
  const after = $derived.by(() => {
    const e = player.s.repeat === 'one' ? undefined : (player.queue[player.s.index + 1] ?? (player.s.repeat === 'all' ? player.queue[0] : undefined));
    return e && player.byId.get(e.id);
  });

  // 往下一拉就收起来
  let pulled = $state(0);
  const swipe: Parameters<typeof pan>[0] = {
    limit: { y: 120 },
    move: (_, d) => {
      pulled = d > 0 ? d : 0;
      player.peek = pulled > 0;
    },
    done: (_, way) => {
      if (way > 0) onclose();
      else pulled = 0;
      setTimeout(() => (player.peek = false), 450);
    },
  };

  const ROWS = 7;
  const BARS = ' ▁▂▃▄▅▆▇█';
  // 六个字形硬切，两头多停一拍：一颗泥点慢慢转成一张唱片
  const GLYPHS = [...'··∘○◎◉●●◉◎○∘'];
  let pre = $state<HTMLPreElement>();
  let spin = $state<HTMLElement>();
  let word = $state<HTMLElement>();
  const flat = Array(32).fill(0);
  function draw(bands: number[]) {
    let out = '';
    for (let r = ROWS - 1; r >= 0; r--) {
      for (const b of bands) {
        const v = Math.max(r ? 0 : 1, Math.round((b / 255) * ROWS * 8 - r * 8));
        out += BARS[Math.min(8, Math.max(0, v))];
      }
      out += '\n';
    }
    if (pre) pre.textContent = out;
  }
  $effect(() => {
    if (!pre) return;
    draw(flat);
    // 频谱、转圈、流光都由播放核心的节拍推着走，和圆环在同一次重绘里完成
    let cell = 0;
    let rested = true;
    return player.onFrame((b, beat) => {
      if (still()) {
        if (!rested) draw(flat);
        rested = true;
        return;
      }
      rested = false;
      draw(b);
      if (!player.s.playing || !spin || !word) return;
      if (beat % 3 === 0) spin.textContent = GLYPHS[(cell = (cell + 1) % GLYPHS.length)];
      if (beat % 2 === 0) word.style.backgroundPosition = `${130 - ((beat / 2) % 28) * 5.9}% 0`;
    });
  });
</script>

<div class="now" class:loose={!pulled} style:transform={pulled ? `translateY(${pulled}px) scale(${1 - pulled / 2600})` : null} style:border-radius={pulled ? `${Math.min(28, pulled / 3)}px` : null} {@attach pan(swipe)} transition:fade={{ duration: 200 }}>
  <div class="drag" {...drag}></div>
  <div class="corner">
    {#if !player.s.radio}<Choice label={t('右边看什么')} value={track.talk && side === 'similar' ? 'about' : side} options={track.talk ? [['about', t('正在播放')], ['lyrics', t('简介')]] : [['about', t('正在播放')], ['lyrics', t('歌词')], ['similar', t('相似')]]} onchange={(v) => (side = v)} />{/if}
    <button class="btn icon" class:on={player.strip} aria-pressed={player.strip} aria-label={t('桌面歌词')} title={t('桌面歌词')} onclick={() => { player.strip = !player.strip; void invoke('strip', { on: player.strip }); }}><Icon name="strip" /></button>
    <button class="btn icon" aria-label={t('迷你窗口')} title="{t('迷你窗口')}  {hint('mini')}" onclick={onmini}><Icon name="mini" /></button>
    <button class="btn icon" aria-label={t('收起正在播放')} onclick={onclose}><Icon name="down" /></button>
  </div>

  <div class="stage {face}">
    {#if face === 'rings'}<Rings />{/if}
    {#if face === 'disc'}<div class="disc"></div>{/if}
    <div class="art" in:coverIn={{ key: 'cover' }} out:coverOut={{ key: 'cover' }}>{#key artKey(track)}<div class="face" in:faceIn out:faceOut><Cover {track} large /></div>{/key}</div>
  </div>

  {#if player.s.radio}{@render about()}{:else if track.talk && side === 'lyrics'}<div class="other"><Notes {track} /></div>{:else if side === 'lyrics'}<div class="other"><Lyrics {track} /></div>{:else if side === 'similar' && !track.talk}<div class="other"><Similar {track} /></div>{:else}{@render about()}{/if}
</div>

{#snippet about()}
  <div class="words">
    <p class="mono status">
      <span class="spin" bind:this={spin} aria-hidden="true">◉</span>
      <span bind:this={word} class={player.s.playing ? 'shimmer beat' : ''}>{typed}</span>{#if typed !== said}<i class="caret" aria-hidden="true"></i>{/if}
      <span class="dim">{player.s.playing ? t('（{0} · 空格暂停）', elapsed) : t('（{0} · 空格继续）', elapsed)}</span>
    </p>
    {#key player.s.radio ? track.title : track.id}
      <h1 aria-label={track.title}>
        {#each [...track.title].slice(0, 80) as c, i}<span aria-hidden="true" style:animation-delay="{Math.min(i, 40) * 22}ms">{c}</span>{/each}
      </h1>
      <p class="by rise">{track.artist || t('未知艺人')}{track.album && !player.s.radio ? ` · ${track.album}` : ''}</p>
    {/key}
    <pre bind:this={pre} aria-hidden="true"></pre>
    <p class="mono dim">{track.format}{player.speed !== 1 ? ` · ${player.speed}×` : ''}{track.year ? ` · ${track.year}` : ''}</p>
    {#if !player.s.radio && !track.talk}<Memo {track} />{/if}
    {#if !player.s.radio && (after || (!track.talk && !away(track)))}
      <div class="after dim">{#if after}<span>{t('接下来')}</span> <b class="cut">{after.title}</b>{/if}{#if !track.talk && !away(track)}<button class="btn" title={t('先收起来两三周，换点别的听')} onclick={() => player.ask('tired', [track.id])}>{t('听腻了')}</button>{/if}</div>
    {/if}
  </div>
{/snippet}

<style>
  .now {
    position: absolute;
    inset: 0;
    z-index: 20;
    display: grid;
    grid-template-columns: minmax(0, 1.05fr) minmax(0, 1fr);
    align-items: center;
    gap: 3vw;
    padding: 44px 5vw 142px;
    background: var(--paper);
  }
  .loose {
    transition:
      transform 0.45s var(--spring),
      border-radius 0.3s;
  }
  .drag {
    position: absolute;
    inset: 0 0 auto;
    height: 48px;
  }
  .corner {
    position: absolute;
    top: 9px;
    right: 14px;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .other {
    height: 100%;
    min-height: 0;
    padding-top: 16px;
  }
  .disc {
    position: absolute;
    width: 82%;
    aspect-ratio: 1;
    border-radius: 50%;
    background:
      radial-gradient(circle, transparent 0 47%, rgb(255 255 255 / 0.05) 47.2% 47.6%, transparent 47.8% 58%, rgb(255 255 255 / 0.05) 58.2% 58.6%, transparent 58.8% 68%, rgb(255 255 255 / 0.05) 68.2%, transparent 68.6%),
      conic-gradient(from 30deg, #2a2623, #4a423b 12%, #2a2623 25%, #2a2623 50%, #4a423b 62%, #2a2623 75%);
    box-shadow: 0 14px 40px rgb(60 35 20 / 0.24);
  }
  .plain .art {
    width: 74%;
  }
  .stage {
    position: relative;
    display: grid;
    place-items: center;
    width: min(100%, calc(100vh - 200px));
    aspect-ratio: 1;
    margin: 0 auto;
  }
  .art {
    position: relative;
    width: 50%;
    aspect-ratio: 1;
    border-radius: var(--r-tile);
    box-shadow: 0 14px 40px rgb(60 35 20 / 0.24);
  }
  .face {
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }
  .spin {
    display: inline-block;
    width: 1.3em;
    color: var(--clay);
    font-family: var(--glyph);
    text-align: center;
  }
  .caret {
    display: inline-block;
    width: 0.55em;
    height: 1.05em;
    margin-left: 2px;
    background: var(--clay);
    vertical-align: -0.16em;
  }
  .beat {
    animation: none;
  }
  .status {
    font-size: 13px;
    white-space: nowrap;
  }
  .dim {
    color: var(--soft);
  }
  h1 {
    display: -webkit-box;
    overflow: hidden;
    margin: 14px 0 6px;
    padding-bottom: 0.08em;
    font-size: clamp(26px, 3.6vw, 46px);
    line-height: 1.22;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow-wrap: anywhere;
  }
  h1 span {
    animation: ink 0.5s var(--ease) both;
  }
  @keyframes ink {
    from {
      opacity: 0;
    }
  }
  .by {
    display: -webkit-box;
    overflow: hidden;
    color: var(--soft);
    font-size: 15px;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow-wrap: anywhere;
  }
  pre {
    margin: 24px 0 12px;
    color: var(--clay);
    font: clamp(9px, 1.3vw, 15px) / 1 var(--glyph);
    letter-spacing: 0.14em;
    height: 7.05em;
    overflow: hidden;
    contain: layout paint;
    will-change: transform;
  }
  .after {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 28px;
    margin-top: 12px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
    font-size: 12.5px !important;
  }
  .after span {
    flex: none;
  }
  .after .btn {
    flex: none;
    height: 28px;
    margin-left: auto;
    color: var(--soft);
    font-size: 12.5px;
  }
  .after b {
    color: var(--ink);
    font-weight: 400;
  }
  .words > .dim {
    font-size: 11.5px;
  }
  @media (max-width: 760px), (max-height: 600px) {
    .now {
      padding-inline: 28px;
      gap: 24px;
    }
    pre {
      margin: 14px 0 8px;
    }
    h1 {
      -webkit-line-clamp: 2;
      line-clamp: 2;
    }
    .status .dim {
      display: none;
    }
  }
</style>
