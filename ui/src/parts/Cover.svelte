<script lang="ts">
  // 有封面用封面；没有就按专辑名“拉”一只陶罐，同一张专辑永远是同一只
  import { hash, player, type Track } from '../lib/player.svelte';

  let { track, large = false }: { track: Pick<Track, 'cover' | 'album' | 'title'>; large?: boolean } = $props();
  let failed = $state<string | null>(null);

  const glazes = [
    ['#e9dccb', '#c2694b', '#f6ede0'],
    ['#d5dccb', '#6f7f5c', '#eef1e4'],
    ['#cfdadf', '#5d7c8c', '#edf3f5'],
    ['#e6d3cf', '#8f4f48', '#f7ebe8'],
    ['#38332d', '#cf8465', '#f0e3d2'],
    ['#ead9b0', '#ad7a2b', '#fbf3de'],
  ];

  const pot = $derived.by(() => {
    let h = hash(track.album || track.title);
    const id = h;
    const r = (lo: number, hi: number) => {
      h = Math.imul(h ^ (h >>> 13), 1540483477) >>> 0;
      return lo + ((h >>> 8) % 1000) / 1000 * (hi - lo);
    };
    const neck = r(6, 15);
    const pts = [[neck + r(2, 6), 21], [neck, 31], [r(20, 32), 46], [r(18, 31), 64], [r(11, 18), 83]];
    const side = (m: number, list: number[][]) => {
      let d = '';
      for (let i = 0; i < list.length - 1; i++) {
        const [a, b, c, e] = [list[i - 1] ?? list[i], list[i], list[i + 1], list[i + 2] ?? list[i + 1]];
        const x = (v: number) => (50 + m * v).toFixed(1);
        d += `C${x(b[0] + (c[0] - a[0]) / 6)} ${(b[1] + (c[1] - a[1]) / 6).toFixed(1)} ${x(c[0] - (e[0] - b[0]) / 6)} ${(c[1] - (e[1] - b[1]) / 6).toFixed(1)} ${x(c[0])} ${c[1]}`;
      }
      return d;
    };
    const body = `M${50 - pts[0][0]} 21${side(-1, pts)}L${50 + pts[4][0]} 83${side(1, [...pts].reverse())}Z`;
    const bands = Array.from({ length: 2 + Math.floor(r(0, 3)) }, (_, i) => {
      const y = r(38, 46) + i * r(6, 9);
      const a = r(-3, 3);
      return { d: `M10 ${y}q20 ${a} 40 0t40 0`, w: r(0.9, 3) };
    });
    return { id, body, bands, moon: [r(18, 82), r(18, 40), r(9, 20)], glaze: glazes[Math.floor(r(0, 5.99))] };
  });
  const src = $derived(track.cover && failed !== track.cover ? player.art(track.cover, !large) : null);
  const clip = $props.id();
</script>

{#if src}
  <img class="tile" {src} alt="" draggable="false" decoding="async" onerror={() => (failed = track.cover)} />
{:else}
  <svg class="tile" viewBox="0 0 100 100" aria-hidden="true">
    <rect width="100" height="100" fill={pot.glaze[0]} />
    <circle cx={pot.moon[0]} cy={pot.moon[1]} r={pot.moon[2]} fill={pot.glaze[2]} opacity=".55" />
    <path d="M0 83H100V100H0z" fill={pot.glaze[1]} opacity=".16" />
    <clipPath id={clip}><path d={pot.body} /></clipPath>
    <path d={pot.body} fill={pot.glaze[1]} />
    <g clip-path="url(#{clip})" fill="none" stroke={pot.glaze[2]}>
      {#each pot.bands as b}<path d={b.d} stroke-width={b.w} opacity=".8" />{/each}
      <path d="M62 15q22 35 0 75" stroke="#000" stroke-width="26" opacity=".07" />
    </g>
  </svg>
{/if}

<style>
  img,
  svg {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: inherit;
  }
</style>
