<script lang="ts">
  // 听歌统计：听了多久、听了谁、什么时候听
  import Choice from './Choice.svelte';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { Tween } from 'svelte/motion';
  import { cubicOut } from 'svelte/easing';
  import { speech, t } from '../lib/lang.svelte';
  import { drag } from '../lib/os';
  import { player, send, span, still } from '../lib/player.svelte';

  let { onback }: { onback: () => void } = $props();
  let days = $state(30);
  $effect(() => {
    void player.tracks;
    send({ do: 'stats', days });
  });
  const s = $derived(player.stats?.stats);
  const song = (id: number) => player.byId.get(id);
  const most = $derived(Math.max(1, ...(s?.bars ?? [])));
  const peak = $derived(Math.max(1, ...(s?.hours ?? [])));
  const busiest = $derived(s && s.secs > 0 ? s.hours.indexOf(Math.max(...s.hours)) : -1);
  const minutes = (m: number) => span(m * 60);

  // 指到哪一格，标题右边就写那一格
  let point = $state<{ on: 'days' | 'hours'; i: number } | null>(null);
  const label = (i: number) => {
    const d = new Date();
    const back = (s?.bars.length ?? 1) - 1 - i;
    if (s?.step === 'day') d.setDate(d.getDate() - back);
    else d.setDate(d.getDate() - back * 30); // 核心按 30 天一格算
    return d.toLocaleDateString(speech.now, s?.step === 'day' ? { month: 'short', day: 'numeric' } : { year: 'numeric', month: 'short' });
  };
  // 滑过时按横坐标算是第几格，矮的格子也指得到
  const aim = (on: 'days' | 'hours', n: number) => ({
    onpointermove: (e: PointerEvent) => {
      const r = (e.currentTarget as Element).getBoundingClientRect();
      const i = Math.max(0, Math.min(n - 1, Math.floor(((e.clientX - r.left) / r.width) * n)));
      if (point?.on !== on || point.i !== i) point = { on, i };
    },
    onpointerleave: () => (point = null),
  });
  // 换时间段时数字滚过去
  const roll = new Tween([0, 0, 0, 0], { duration: 520, easing: cubicOut });
  $effect(() => {
    if (s) void roll.set([s.secs, s.plays, s.songs, s.streak], still() ? { duration: 0 } : undefined);
  });
  const sum = $derived(roll.current.map(Math.round));
</script>

<div class="page">
  <div class="head" {...drag}>
    <button class="btn icon" aria-label={t('返回')} onclick={onback}><Icon name="back" /></button>
    <div class="grow" {...drag}>
      <h1>{t('听歌统计')}</h1>
      <p>{player.prefs.history ? t('记录只存在这台电脑上') : t('现在没有在记，可以到设置里打开')}</p>
    </div>
    <Choice label={t('看多久')} value={days} options={[[7, t('一周')], [30, t('一个月')], [365, t('一年')], [0, t('全部')]]} onchange={(d) => (days = d)} />
  </div>
  {#if s && s.secs > 0}
    <div class="sums">
      <div><b>{span(sum[0])}</b><span>{t('一共听了')}</span></div>
      <div><b>{sum[1]}</b><span>{t('听完的次数')}</span></div>
      <div><b>{sum[2]}</b><span>{t('不同的歌')}</span></div>
      <div><b>{sum[3]}</b><span>{t('连着听了几天')}</span></div>
    </div>
    <div class="two">
      <section>
        <h2>{s.step === 'day' ? t('每天听多久') : t('每个月听多久')}{#if point?.on === 'days'}<small>{label(point.i)} · {minutes(s.bars[point.i] ?? 0)}</small>{/if}</h2>
        <div class="bars" {...aim('days', s.bars.length)} role="img" aria-label={t('最多的一格是 {0}', minutes(most))}>{#each s.bars as m, i}<i class:last={i === s.bars.length - 1} class:at={point?.on === 'days' && point.i === i} style:height="{Math.max(m > 0 ? 3 : 1, (m / most) * 100)}%" style:animation-delay="{(i / s.bars.length) * 260}ms"></i>{/each}</div>
        <div class="axis mono"><span>{label(0)}</span><span>{label(s.bars.length - 1)}</span></div>
      </section>
      <section>
        <h2>{busiest < 0 ? t('什么时候听') : t('你最常在 {0} 点多听', busiest)}{#if point?.on === 'hours'}<small>{point.i}:00 · {minutes(s.hours[point.i] ?? 0)}</small>{/if}</h2>
        <div class="bars" {...aim('hours', 24)} role="img" aria-label={t('一天 24 小时')}>{#each s.hours as m, i}<i class:last={i === busiest} class:at={point?.on === 'hours' && point.i === i} style:height="{Math.max(m > 0 ? 3 : 1, (m / peak) * 100)}%" style:animation-delay="{i * 11}ms"></i>{/each}</div>
        <div class="axis mono"><span>0</span><span>6</span><span>12</span><span>18</span><span>24</span></div>
      </section>
    </div>
    <div class="two">
      <section>
        <h2>{t('听得最多的歌')}</h2>
        {#each s.tracks.slice(0, 10) as [id, n], i (id)}
          {@const x = song(id)}
          {#if x}<button class="top rise" style:--k={n / s.tracks[0][1]} style:animation-delay="{i * 24}ms" onclick={() => player.play(s.tracks.flatMap(([id]) => song(id) ?? []), i)}><em class="mono">{i + 1}</em><span class="art"><Cover track={x} /></span><span class="words"><span class="cut">{x.title}</span><span class="cut sub">{x.artist || t('未知艺人')}</span></span><span class="n">{t('{0} 次', n)}</span></button>{/if}
        {:else}<p class="sub">{t('还没有听完过一首')}</p>{/each}
      </section>
      <section>
        <h2>{t('听得最多的艺人')}</h2>
        {#each s.artists as [id, , secs], i (id)}
          {@const x = song(id)}
          {#if x}<button class="top rise" style:--k={secs / s.artists[0][2]} style:animation-delay="{i * 24}ms" onclick={() => player.visit({ artist: x.artist })}><em class="mono">{i + 1}</em><span class="art"><Cover track={x} /></span><span class="words"><span class="cut">{x.artist}</span></span><span class="n">{span(secs)}</span></button>{/if}
        {/each}
        {#if s.albums.length}
          <h2 class="more">{t('听得最多的专辑')}</h2>
          {#each s.albums.slice(0, 5) as [id, , secs], i (id)}
            {@const x = song(id)}
            {#if x}<button class="top rise" style:--k={secs / s.albums[0][2]} style:animation-delay="{i * 24}ms" onclick={() => player.visit({ album: x.album })}><em class="mono">{i + 1}</em><span class="art"><Cover track={x} /></span><span class="words"><span class="cut">{x.album}</span></span><span class="n">{span(secs)}</span></button>{/if}
          {/each}
        {/if}
      </section>
    </div>
  {:else if s}
    <p class="none">{t('这段时间还没有听歌的记录。放几首再来看。')}</p>
  {/if}
</div>

<style>
  .page {
    height: 100%;
    overflow: hidden scroll;
    padding: 0 var(--page) 168px;
  }
  .sums {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 10px;
    padding: 0 8px 22px;
  }
  .sums div {
    padding: 14px 16px;
    border-radius: 18px;
    background: var(--side);
  }
  .sums b {
    display: block;
    font: 500 24px/1.3 var(--serif);
  }
  .sums span,
  .sub {
    color: var(--soft);
    font-size: 12.5px;
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 28px;
    padding: 0 8px 24px;
  }
  section {
    min-width: 0;
  }
  h2 {
    margin-bottom: 10px;
    font-size: 17px;
  }
  .more {
    margin-top: 18px;
  }
  .bars {
    display: flex;
    align-items: flex-end;
    gap: 3px;
    height: 110px;
    border-bottom: 1px solid var(--line);
  }
  .bars i {
    flex: 1;
    min-width: 0;
    border-radius: 4px 4px 0 0;
    background: var(--clay);
    opacity: 0.45;
    transform-origin: bottom;
    animation: grow 0.55s var(--spring) backwards;
    transition:
      height 0.5s var(--spring),
      opacity 0.15s;
  }
  @keyframes grow {
    from {
      transform: scaleY(0);
    }
  }
  h2 small {
    margin-left: 10px;
    color: var(--clay-text);
    font: 400 12.5px var(--sans);
  }
  .bars .at,
  .bars .last {
    opacity: 1;
  }
  .axis {
    display: flex;
    justify-content: space-between;
    padding-top: 4px;
    color: var(--soft);
    font-size: 11px;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    padding: 6px 8px;
    border: 0;
    border-radius: 13px;
    background: none;
    text-align: left;
    position: relative;
  }
  /* 名次的长短：一条细线，按最多的那个算 */
  .top::after {
    content: '';
    position: absolute;
    left: 71px;
    bottom: 3px;
    width: calc((100% - 84px) * var(--k));
    height: 2px;
    border-radius: 1px;
    background: var(--clay);
    opacity: 0.28;
    transition: width 0.5s var(--spring);
  }
  .top:hover {
    background: var(--hover);
  }
  .top:global([data-down]) {
    background: var(--press);
  }
  em {
    flex: none;
    width: 18px;
    color: var(--soft);
    font-size: 12px;
    font-style: normal;
    text-align: right;
  }
  .art {
    flex: none;
    width: 34px;
    height: 34px;
    border-radius: var(--r-tile);
  }
  .words {
    flex: 1;
    min-width: 0;
  }
  .words > span {
    display: block;
  }
  .n {
    flex: none;
    color: var(--soft);
    font-size: 12.5px;
  }
  .none {
    padding: 50px 8px;
    color: var(--soft);
    text-align: center;
  }
  @media (max-width: 860px) {
    .two {
      grid-template-columns: 1fr;
    }
    .sums {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
