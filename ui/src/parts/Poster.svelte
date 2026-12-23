<script lang="ts">
  // 把几句歌词做成一张图，存到自己选的地方
  import { invoke } from '@tauri-apps/api/core';
  import Choice from './Choice.svelte';
  import Cover from './Cover.svelte';
  import Sheet from './Sheet.svelte';
  import { t } from '../lib/lang.svelte';
  import { player, type Track } from '../lib/player.svelte';

  let { track, lines, start, onclose }: { track: Track; lines: { text: string; also: string }[]; start: number; onclose: () => void } = $props();
  const MOST = 10;
  const usable = $derived(lines.map((l, i) => ({ ...l, i })).filter((l) => l.text.trim()));
  // svelte-ignore state_referenced_locally
  let chosen = $state<number[]>(usable.filter((l) => l.i >= Math.max(0, start)).slice(0, 4).map((l) => l.i));
  let look = $state<'paper' | 'night' | 'glaze'>('paper');
  let art = $state<HTMLElement>();
  let canvas = $state<HTMLCanvasElement>();
  const flip = (i: number) => (chosen = chosen.includes(i) ? chosen.filter((x) => x !== i) : chosen.length < MOST ? [...chosen, i].sort((a, b) => a - b) : chosen);

  /** 封面：有图用图，没有就把那只陶罐画上去 */
  async function cover(): Promise<HTMLImageElement | null> {
    const from = art?.querySelector('img, svg');
    if (!from) return null;
    const img = new Image();
    if (from instanceof HTMLImageElement) {
      img.crossOrigin = 'anonymous';
      img.src = from.src;
    } else {
      const own = from.cloneNode(true) as SVGElement;
      own.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
      own.setAttribute('width', '600');
      own.setAttribute('height', '600');
      img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(own))}`;
    }
    return img.decode().then(() => img, () => null);
  }

  const W = 1080;
  const PAD = 110;
  function wrap(c: CanvasRenderingContext2D, text: string, width: number) {
    const out: string[] = [];
    let line = '';
    // 中日文一个字一个字断，西文按词断
    for (const part of text.match(/[\u2e80-\uffef]|[^\s\u2e80-\uffef]+\s*|\s+/g) ?? []) {
      if (line && c.measureText((line + part).trimEnd()).width > width) {
        out.push(line.trimEnd());
        line = part.trimStart();
      } else line += part;
    }
    return [...out, line.trimEnd()];
  }
  async function draw() {
    const c = canvas?.getContext('2d');
    if (!canvas || !c) return;
    const css = getComputedStyle(document.documentElement);
    const clay = css.getPropertyValue('--clay-deep').trim();
    const [paper, ink, soft, mark] = look === 'paper' ? ['#faf9f5', '#141413', '#7d786e', clay] : look === 'night' ? ['#1f1e1b', '#f3f0e8', '#a39e92', css.getPropertyValue('--clay').trim()] : [clay, '#fffaf3', 'rgb(255 250 243 / 0.75)', '#fffaf3'];
    const serif = css.getPropertyValue('--serif');
    const sans = css.getPropertyValue('--sans');
    // 旧系统的网页组件没有现成的圆角矩形
    const round = (c: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) => {
      c.moveTo(x + r, y);
      c.arcTo(x + w, y, x + w, y + h, r);
      c.arcTo(x + w, y + h, x, y + h, r);
      c.arcTo(x, y + h, x, y, r);
      c.arcTo(x, y, x + w, y, r);
      c.closePath();
    };
    const body = `500 54px ${serif}`;
    const small = `400 32px ${sans}`;
    const picked = chosen.map((i) => lines[i]).filter(Boolean);
    c.font = body;
    const rows = picked.map((l) => {
      c.font = body;
      const main = wrap(c, l.text, W - PAD * 2);
      c.font = small;
      return { main, also: l.also && player.prefs.lyricAlso ? wrap(c, l.also, W - PAD * 2) : [] };
    });
    const high = rows.reduce((n, r) => n + r.main.length * 78 + r.also.length * 46 + 26, 0);
    const H = Math.max(W, PAD + 40 + high + 90 + 132 + PAD);
    canvas.width = W;
    canvas.height = H;
    c.fillStyle = paper;
    c.fillRect(0, 0, W, H);
    c.fillStyle = mark;
    c.beginPath();
    round(c, PAD, PAD, 64, 10, 5);
    c.fill();
    let y = PAD + 40;
    c.textBaseline = 'middle';
    for (const r of rows) {
      c.fillStyle = ink;
      c.font = body;
      for (const s of r.main) c.fillText(s, PAD, (y += 78) - 30);
      c.fillStyle = soft;
      c.font = small;
      for (const s of r.also) c.fillText(s, PAD, (y += 46) - 18);
      y += 26;
    }
    const foot = H - PAD - 132;
    const img = await cover();
    if (img) {
      c.save();
      c.beginPath();
      round(c, PAD, foot, 132, 132, 32);
      c.clip();
      const side = Math.min(img.naturalWidth, img.naturalHeight) || 600;
      c.drawImage(img, ((img.naturalWidth || 600) - side) / 2, ((img.naturalHeight || 600) - side) / 2, side, side, PAD, foot, 132, 132);
      c.restore();
    }
    const cut = (s: string, w: number) => {
      if (c.measureText(s).width <= w) return s;
      let n = s.length;
      while (n > 1 && c.measureText(s.slice(0, n) + '…').width > w) n--;
      return s.slice(0, n) + '…';
    };
    c.fillStyle = ink;
    c.font = `500 38px ${serif}`;
    c.fillText(cut(track.title, W - PAD * 2 - 166), PAD + 166, foot + 44);
    c.fillStyle = soft;
    c.font = small;
    c.fillText(cut(track.artist || t('未知艺人'), W - PAD * 2 - 166), PAD + 166, foot + 94);
  }
  $effect(() => {
    void [chosen, look, canvas, art, player.prefs.lyricAlso];
    void draw();
  });

  async function save() {
    const blob = await new Promise<Blob | null>((r) => canvas!.toBlob(r, 'image/png'));
    if (!blob) return player.say(t('图片没能存下来，换个位置试试'));
    const png = [...new Uint8Array(await blob.arrayBuffer())];
    const done = await invoke<boolean | null>('picture', { name: track.title, png });
    if (done === null) return;
    player.say(done ? t('图片存好了') : t('图片没能存下来，换个位置试试'));
    if (done) onclose();
  }
</script>

<Sheet title={t('歌词做成图片')} wide {onclose}>
  <div class="two">
    <div class="view"><canvas bind:this={canvas} aria-label={t('图片预览')}></canvas><span class="art" bind:this={art} aria-hidden="true"><Cover {track} large /></span></div>
    <div class="side">
      <Choice label={t('底色')} value={look} options={[['paper', t('纸白')], ['night', t('夜色')], ['glaze', t('主色')]]} onchange={(v) => (look = v)} />
      <p class="dim">{t('点一行选上或去掉，最多 {0} 行', MOST)}</p>
      <div class="lines">
        {#each usable as l (l.i)}<button class:on={chosen.includes(l.i)} aria-pressed={chosen.includes(l.i)} onclick={() => flip(l.i)}>{l.text}</button>{/each}
      </div>
    </div>
  </div>
  {#snippet foot()}<button class="btn" onclick={onclose}>{t('取消')}</button><button class="btn clay" disabled={!chosen.length} onclick={() => void save()}>{t('存成图片')}</button>{/snippet}
</Sheet>

<style>
  .two {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 20px;
    padding-top: 6px;
  }
  .view {
    position: relative;
    display: grid;
    place-items: center;
    align-content: start;
  }
  canvas {
    max-width: 100%;
    max-height: 46vh;
    border-radius: 14px;
    box-shadow:
      0 0 0 1px var(--line),
      var(--shadow);
  }
  .art {
    position: absolute;
    width: 8px;
    height: 8px;
    overflow: hidden;
    visibility: hidden;
  }
  .side {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    min-width: 0;
  }
  .lines {
    width: 100%;
    max-height: 38vh;
    overflow: auto;
  }
  .lines button {
    display: block;
    width: 100%;
    padding: 6px 10px;
    border: 0;
    border-radius: 9px;
    background: none;
    color: var(--soft);
    text-align: left;
    overflow-wrap: anywhere;
  }
  .lines button:hover {
    background: var(--hover);
  }
  .lines .on {
    margin-bottom: 2px;
    background: var(--tint);
    color: var(--clay-text);
    font-weight: 500;
  }
  .dim {
    color: var(--soft);
    font-size: 12.5px;
  }
  @media (max-width: 640px) {
    .two {
      grid-template-columns: minmax(0, 1fr);
    }
    canvas {
      max-height: 26vh;
    }
  }
</style>
