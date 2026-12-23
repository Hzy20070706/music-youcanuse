<script lang="ts">
  // 声音：快慢、反复、定时、均衡器、响度、过渡
  import Choice from './Choice.svelte';
  import Icon from './Icon.svelte';
  import Panel from './Panel.svelte';
  import Slider from './Slider.svelte';
  import Switch from './Switch.svelte';
  import { backOut } from 'svelte/easing';
  import { Tween } from 'svelte/motion';
  import { t, type Key } from '../lib/lang.svelte';
  import { clock, player, send, still, type Tone } from '../lib/player.svelte';

  let { open, onclose }: { open: boolean; onclose: () => void } = $props();
  const p = $derived(player.prefs);
  const s = $derived(player.s);
  const tone = (change: Partial<Tone>) => player.set({ tone: { ...p.tone, on: true, ...change } });

  const HZ = ['31', '62', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'];
  const PRESETS: [Key, number[]][] = [
    ['原声', [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]],
    ['低音多一点', [6, 5, 4, 2, 0, 0, 0, 0, 0, 0]],
    ['人声清楚', [-2, -2, -1, 1, 3, 4, 3, 2, 0, -1]],
    ['流行', [-1, 1, 3, 4, 2, 0, -1, -1, 0, 1]],
    ['摇滚', [5, 4, 2, 0, -1, -1, 1, 3, 4, 4]],
    ['古典', [3, 2, 1, 0, 0, 0, -1, -1, 1, 3]],
    ['电子', [5, 4, 1, 0, -2, 1, 0, 1, 4, 5]],
    ['原声吉他', [3, 3, 2, 1, 1, 1, 2, 3, 2, 1]],
    ['深夜小声', [4, 3, 1, 0, 0, 1, 2, 3, 2, 1]],
    ['有声书', [-6, -5, -2, 1, 3, 4, 3, 1, -2, -4]],
  ];
  const preset = $derived(PRESETS.find(([, eq]) => eq.every((g, i) => g === p.tone.eq[i]))?.[0]);
  const db = (v: number) => `${v > 0 ? '+' : ''}${v.toFixed(v % 1 ? 1 : 0)}`;

  // 均衡器的一根竖条
  function lift(i: number) {
    return (el: HTMLElement) => {
      const at = (e: PointerEvent) => {
        const r = el.getBoundingClientRect();
        const v = (1 - (e.clientY - r.top) / r.height) * 24 - 12;
        const g = Math.max(-12, Math.min(12, Math.round(v * 2) / 2));
        const eq = [...player.prefs.tone.eq];
        eq[i] = Math.abs(g) < 0.8 ? 0 : g;
        tone({ eq });
      };
      const down = (e: PointerEvent) => {
        if (e.button) return;
        held = true;
        el.setPointerCapture(e.pointerId);
        at(e);
        el.addEventListener('pointermove', at);
      };
      const up = () => {
        held = false;
        el.removeEventListener('pointermove', at);
      };
      el.addEventListener('pointerdown', down);
      el.addEventListener('pointerup', up);
      el.addEventListener('pointercancel', up);
    };
  }
  function nudge(e: KeyboardEvent, i: number) {
    const by = { ArrowUp: 1, ArrowDown: -1 }[e.key];
    if (!by) return;
    e.preventDefault();
    e.stopPropagation();
    const eq = [...p.tone.eq];
    eq[i] = Math.max(-12, Math.min(12, eq[i] + by));
    tone({ eq });
  }

  // 换预设时，十个钮连着曲线一起滑过去；手拖着的时候紧跟手指
  let held = false;
  const lie = new Tween([...player.prefs.tone.eq], { duration: 420, easing: backOut });
  $effect(() => {
    void lie.set([...p.tone.eq], held || still() ? { duration: 0 } : undefined);
  });
  // 十个点连成一条平滑的线，横坐标 0 到 100，上下各 12 分贝
  const curve = $derived.by(() => {
    const at = lie.current.map((g, i) => [i * 10 + 5, 50 - g * (50 / 12)]);
    let d = `M0 ${at[0][1]}L${at[0].join(' ')}`;
    for (let i = 1; i < at.length; i++) {
      const [a, b] = [at[i - 1], at[i]];
      d += `C${a[0] + 5} ${a[1]} ${b[0] - 5} ${b[1]} ${b.join(' ')}`;
    }
    return `${d}L100 ${at[9][1]}`;
  });

  // 定时剩多少，开着的时候每秒看一下
  let left = $state(0);
  $effect(() => {
    if (!open || !player.sleepAt) return void (left = 0);
    const see = () => (left = Math.max(0, (player.sleepAt - Date.now()) / 1000));
    see();
    const timer = setInterval(see, 1000);
    return () => clearInterval(timer);
  });
  const SPEEDS = [0.75, 1, 1.25, 1.5, 2];
</script>

<Panel {open} label={t('声音')}>
  <header><h2>{t('声音')}</h2><button class="btn icon" aria-label={t('关闭声音')} onclick={onclose}><Icon name="close" /></button></header>
  {#if open}
    <div class="in">
      <h3>{t('这一首')}</h3>
      <div class="line"><span>{player.song?.talk ? t('播客的速度') : t('速度')}</span><b class="mono">{player.speed.toFixed(2)}×</b></div>
      <Slider label={t('速度')} value={(player.speed - 0.5) / 1.5} text="{player.speed.toFixed(2)}×" step={0.05 / 1.5} bubble={(v) => `${(0.5 + v * 1.5).toFixed(2)}×`} onchange={(v) => player.setSpeed(Math.round((0.5 + v * 1.5) * 20) / 20)} />
      <div class="chips">{#each SPEEDS as v}<button class="chip" class:on={player.speed === v} aria-pressed={player.speed === v} onclick={() => player.setSpeed(v)}>{v}×</button>{/each}</div>
      <div class="line"><span>{t('升降调')}</span><span class="step"><button class="btn icon" aria-label={t('降半音')} onclick={() => player.set({ pitch: Math.max(-6, p.pitch - 1) })}>−</button><b class="mono">{db(p.pitch)}</b><button class="btn icon" aria-label={t('升半音')} onclick={() => player.set({ pitch: Math.min(6, p.pitch + 1) })}>+</button></span></div>
      <div class="line">
        <span>{t('A-B 反复')}</span>
        <span class="ab">
          <button class="chip" class:on={s.a !== null} disabled={s.current === null} onclick={() => send({ do: 'loop', a: player.live, b: null })}>A{s.a !== null ? ` ${clock(s.a)}` : ''}</button>
          <button class="chip" class:on={s.b !== null} disabled={s.current === null || s.a === null} onclick={() => send({ do: 'loop', a: s.a, b: player.live })}>B{s.b !== null ? ` ${clock(s.b)}` : ''}</button>
          {#if s.a !== null || s.b !== null}<button class="btn icon" aria-label={t('取消反复')} onclick={() => send({ do: 'loop', a: null, b: null })}><Icon name="close" size={14} /></button>{/if}
        </span>
      </div>

      <h3>{t('睡眠定时')}</h3>
      <div class="chips">
        {#each [15, 30, 45, 60] as m}<button class="chip" onclick={() => send({ do: 'sleep', mins: m })}>{t('{0} 分钟', m)}</button>{/each}
        <button class="chip" class:on={s.sleep < 0} aria-pressed={s.sleep < 0} onclick={() => send({ do: 'sleep', mins: s.sleep < 0 ? 0 : -1 })}>{t('放完这首')}</button>
      </div>
      {#if s.sleep > 0}<div class="line"><span class="dim">{t('{0} 后慢慢轻下去，然后停', clock(left))}</span><button class="btn" onclick={() => send({ do: 'sleep', mins: 0 })}>{t('取消')}</button></div>{/if}

      <h3>{t('均衡器')}<Switch on={p.tone.on} label={t('均衡器')} onchange={(on) => player.set({ tone: { ...p.tone, on } })} /></h3>
      <div class="eq" class:off={!p.tone.on}>
        <svg class="curve" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><path class="fill" d="{curve}V50H0Z" /><path d={curve} /></svg>
        {#each p.tone.eq as g, i}
          {@const y = lie.current[i]}
          <div class="band">
            <div class="pole" role="slider" tabindex="0" aria-label={t('{0} 赫兹', HZ[i])} aria-orientation="vertical" aria-valuemin="-12" aria-valuemax="12" aria-valuenow={g} aria-valuetext="{db(g)} dB" onkeydown={(e) => nudge(e, i)} ondblclick={() => { const eq = [...p.tone.eq]; eq[i] = 0; tone({ eq }); }} {@attach lift(i)}>
              <b style:top="{50 - y * (50 / 12)}%"></b>
            </div>
            <span>{HZ[i]}</span>
          </div>
        {/each}
      </div>
      <div class="chips">{#each PRESETS as [name, eq]}<button class="chip" class:on={p.tone.on && preset === name} aria-pressed={p.tone.on && preset === name} onclick={() => tone({ eq })}>{t(name)}</button>{/each}</div>
      <div class="line"><span>{t('整体音量')}</span><b class="mono">{db(p.tone.preamp)} dB</b></div>
      <Slider label={t('整体音量')} value={(p.tone.preamp + 12) / 24} text="{db(p.tone.preamp)} dB" step={1 / 24} onchange={(v) => tone({ preamp: Math.round(v * 24 - 12) })} />
      <div class="line"><span>{t('声场宽窄')}</span><b class="mono">{Math.round(p.tone.width * 100)}%</b></div>
      <Slider label={t('声场宽窄')} value={p.tone.width / 2} text="{Math.round(p.tone.width * 100)}%" onchange={(v) => tone({ width: Math.abs(v - 0.5) < 0.03 ? 1 : +(v * 2).toFixed(2) })} />
      <div class="line"><span>{t('左右平衡')}</span><b class="mono">{p.tone.balance === 0 ? t('居中') : (p.tone.balance < 0 ? 'L ' : 'R ') + Math.round(Math.abs(p.tone.balance) * 100)}</b></div>
      <Slider label={t('左右平衡')} value={(p.tone.balance + 1) / 2} text={String(Math.round(p.tone.balance * 100))} onchange={(v) => tone({ balance: Math.abs(v - 0.5) < 0.03 ? 0 : +(v * 2 - 1).toFixed(2) })} />
      <div class="line"><span>{t('房间感')}</span><b class="mono">{Math.round(p.tone.room * 100)}%</b></div>
      <Slider label={t('房间感')} magnet value={p.tone.room} text="{Math.round(p.tone.room * 100)}%" onchange={(v) => tone({ room: +v.toFixed(2) })} />
      <div class="line"><span>{t('压低人声')}<small>{t('跟着唱用，录音不同效果不同')}</small></span><Switch on={p.tone.on && p.tone.karaoke} label={t('压低人声')} onchange={(karaoke) => tone({ karaoke })} /></div>

      <h3>{t('歌与歌之间')}</h3>
      <div class="line"><span>{t('叠着过渡')}</span><b class="mono">{p.fade ? t('{0} 秒', p.fade) : t('不叠，无缝接上')}</b></div>
      <Slider label={t('叠着过渡')} magnet value={p.fade / 12} text={t('{0} 秒', p.fade)} step={1 / 12} bubble={(v) => t('{0} 秒', Math.round(v * 12))} onchange={(v) => player.set({ fade: Math.round(v * 12) })} />
      <div class="line"><span>{t('跳过头尾静音')}</span><Switch on={p.trim} label={t('跳过头尾静音')} onchange={(trim) => player.set({ trim })} /></div>
      <div class="line"><span>{t('响度对齐')}<small>{t('不会一首响一首轻')}</small></span></div>
      <Choice label={t('响度对齐')} value={p.level} options={[['off', t('关')], ['track', t('每首一样')], ['album', t('按专辑')]]} onchange={(level) => player.set({ level })} />
    </div>
  {/if}
</Panel>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 10px 4px 18px;
  }
  h2 {
    font-size: 18px;
  }
  .in {
    flex: 1;
    overflow: hidden auto;
    padding: 0 18px 18px;
  }
  h3 {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 16px 0 6px;
    color: var(--clay-text);
    font-size: 12.5px;
    font-weight: 500;
  }
  h3:first-child {
    margin-top: 4px;
  }
  .in :global(.slider) {
    margin-bottom: 4px;
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-height: 32px;
    font-size: 13px;
  }
  .line b {
    color: var(--soft);
    font-size: 12px;
    font-weight: 400;
  }
  small {
    display: block;
    color: var(--soft);
    font-size: 11.5px;
  }
  .dim {
    color: var(--soft);
  }
  .step,
  .ab {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .step b {
    min-width: 24px;
    text-align: center;
  }
  .step .btn,
  .ab .btn {
    width: 26px;
    height: 26px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 2px 0 6px;
  }
  .eq {
    position: relative;
    display: grid;
    grid-template-columns: repeat(10, 1fr);
    padding: 6px 0 8px;
  }
  .eq > *,
  .band > * {
    transition: opacity 0.25s;
  }
  .eq.off > :not(.band),
  .eq.off .band > :not(span) {
    opacity: 0.45;
  }
  .band {
    display: grid;
    justify-items: center;
    gap: 5px;
    color: var(--soft);
    font-size: 10px;
  }
  .pole {
    position: relative;
    width: 22px;
    height: 96px;
    border-radius: 8px;
    touch-action: none;
  }
  .pole::before {
    content: '';
    position: absolute;
    inset: 0 9px;
    border-radius: 2px;
    background: var(--sunk);
  }
  .curve {
    position: absolute;
    top: 6px;
    left: 0;
    width: 100%;
    height: 96px;
    overflow: visible;
    pointer-events: none;
  }
  .curve path {
    fill: none;
    stroke: var(--clay);
    stroke-width: 2;
    vector-effect: non-scaling-stroke;
  }
  .curve .fill {
    fill: var(--clay);
    stroke: none;
    opacity: 0.16;
  }
  .pole b {
    position: absolute;
    left: 4px;
    width: 14px;
    height: 14px;
    margin-top: -7px;
    border-radius: 50%;
    background: #fffefb;
    box-shadow:
      0 0 0 1px rgb(60 40 25 / 0.14),
      0 1px 4px rgb(60 40 25 / 0.25);
    transition: scale 0.35s var(--spring);
  }
  .pole:hover b {
    scale: 1.12;
  }
</style>
