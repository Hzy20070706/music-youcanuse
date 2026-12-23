<script lang="ts">
  let {
    value,
    label,
    text,
    step = 0.05,
    disabled = false,
    bubble,
    flash = 0,
    magnet = false,
    sweep = false,
    marks = [],
    oninput,
    onchange,
  }: {
    value: number;
    label: string;
    text: string;
    step?: number;
    disabled?: boolean;
    bubble?: (v: number) => string;
    flash?: number;
    /** 两头有吸力：快到 0 或 100% 时吸过去 */
    magnet?: boolean;
    /** 换歌时让进度滑回起点，而不是跳回去 */
    sweep?: boolean;
    /** 轨道上的小记号：A-B 反复的两头 */
    marks?: number[];
    oninput?: (v: number) => void;
    onchange?: (v: number) => void;
  } = $props();

  let el: HTMLDivElement;
  let drag = $state<number | null>(null);
  let hover = $state(0);
  let over = $state(0);
  let lit = $state(false);
  $effect(() => {
    if (!flash) return;
    lit = true;
    const t = setTimeout(() => (lit = false), 900);
    return () => clearTimeout(t);
  });
  const tip = $derived(drag ?? (lit ? value : hover));
  const shown = $derived(Math.min(1, Math.max(0, drag ?? value)));

  function at(e: PointerEvent) {
    const r = el.getBoundingClientRect();
    const raw = (e.clientX - r.left) / r.width;
    hover = Math.min(1, Math.max(0, raw));
    // 拖过头时轨道跟着让一点点，松手弹回
    const past = raw < 0 ? raw * r.width : raw > 1 ? (raw - 1) * r.width : 0;
    over = drag === null ? 0 : Math.sign(past) * Math.min(7, Math.sqrt(Math.abs(past)) * 0.8);
    if (magnet && hover < 0.03) hover = 0;
    if (magnet && hover > 0.97) hover = 1;
    return hover;
  }
  let last = 0;
  function down(e: PointerEvent) {
    if (disabled || e.button) return;
    el.setPointerCapture(e.pointerId);
    last = e.clientX;
    drag = at(e);
    oninput?.(drag);
  }
  function move(e: PointerEvent) {
    // 按住 Shift 拖，走得只有五分之一快
    const v = drag !== null && e.shiftKey ? Math.min(1, Math.max(0, drag + ((e.clientX - last) / el.clientWidth) * 0.2)) : at(e);
    last = e.clientX;
    if (drag !== null) {
      drag = v;
      oninput?.(v);
    }
  }
  function up() {
    if (drag === null) return;
    onchange?.(drag);
    drag = null;
    over = 0;
  }
  function key(e: KeyboardEvent) {
    const by = { ArrowLeft: -step, ArrowDown: -step, ArrowRight: step, ArrowUp: step }[e.key];
    if (by === undefined || e.metaKey || e.ctrlKey) return;
    e.preventDefault();
    e.stopPropagation();
    const v = Math.min(1, Math.max(0, value + by));
    oninput?.(v);
    onchange?.(v);
  }
</script>

<div
  bind:this={el}
  class="slider"
  class:drag={drag !== null}
  class:disabled
  class:lit
  class:sweep
  role="slider"
  tabindex={disabled ? -1 : 0}
  aria-label={label}
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={Math.round(shown * 100)}
  aria-valuetext={text}
  aria-disabled={disabled}
  onmousedown={(e) => e.preventDefault()}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onkeydown={key}
>
  <div class="track" style:transform="translateX({over}px)">
    <div class="fill" style:transform="translateX({(shown - 1) * 100}%)"></div>
  </div>
  {#each marks as m}<div class="rail" style:transform="translateX({m * 100}%)"><u></u></div>{/each}
  <div class="rail" style:transform="translateX({shown * 100}%)"><i></i></div>
  {#if bubble && !disabled}
    <div class="rail tip" style:transform="translateX({tip * 100}%)"><b class="mono">{bubble(tip)}</b></div>
  {/if}
</div>

<style>
  .slider {
    position: relative;
    flex: 1;
    height: 20px;
    border-radius: 8px;
    touch-action: none;
  }
  /* 看着还是那么细，能按到的地方上下各多几个像素 */
  .slider::before {
    position: absolute;
    inset: -3px 0;
    content: '';
  }
  .disabled {
    pointer-events: none;
    opacity: 0.6;
  }
  .track {
    position: absolute;
    inset: 8px 0;
    overflow: hidden;
    border-radius: 9px;
    background: var(--sunk);
    transition:
      inset 0.4s var(--spring),
      transform 0.5s var(--spring);
  }
  .slider:hover .track,
  .drag .track {
    inset: 6.5px 0;
  }
  .drag .track {
    transition-duration: 0.12s;
  }
  .fill {
    width: 100%;
    height: 100%;
    border-radius: inherit;
    background: var(--clay);
    will-change: transform;
  }
  .sweep:not(.drag) .fill,
  .sweep:not(.drag) .rail:not(.tip) {
    transition: transform 0.34s var(--ease);
  }
  .rail {
    position: absolute;
    inset: 0;
    pointer-events: none;
    will-change: transform;
  }
  i {
    position: absolute;
    top: 3px;
    left: -7px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #fffefb;
    box-shadow:
      0 0 0 1px rgb(60 40 25 / 0.14),
      0 1px 4px rgb(60 40 25 / 0.25);
    transform: scale(0);
    transition: transform 0.42s var(--spring);
  }
  .slider:hover i,
  .lit i,
  .slider:focus-visible i {
    transform: scale(1);
  }
  .drag i {
    transform: scale(1.22) !important;
  }
  u {
    position: absolute;
    top: 3px;
    left: -1px;
    width: 2px;
    height: 14px;
    border-radius: 1px;
    background: var(--ink);
  }
  .tip b {
    position: absolute;
    bottom: 22px;
    left: 0;
    padding: 1px 7px;
    border-radius: 6px;
    background: var(--tip);
    color: #f3f0e8;
    font-size: 11px;
    font-weight: 400;
    opacity: 0;
    transform: translate(-50%, 4px) scale(0.92);
    transition:
      opacity 0.15s,
      transform 0.35s var(--spring);
  }
  .slider:hover .tip b,
  .lit .tip b,
  .drag .tip b {
    opacity: 1;
    transform: translate(-50%, 0);
  }
</style>
