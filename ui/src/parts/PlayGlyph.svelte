<script lang="ts">
  // 播放三角和暂停双杠之间的形变：两块四边形，由弹簧推着走
  import { Spring } from 'svelte/motion';
  import { still } from '../lib/player.svelte';

  let { playing, size = 22 }: { playing: boolean; size?: number } = $props();

  const play = [8, 5.5, 13.2, 8.7, 13.2, 15.3, 8, 18.5, 12.6, 8.3, 18.6, 12, 18.6, 12, 12.6, 15.7];
  const pause = [7.4, 6, 9.6, 6, 9.6, 18, 7.4, 18, 14.4, 6, 16.6, 6, 16.6, 18, 14.4, 18];
  const t = new Spring(0, { stiffness: 0.22, damping: 0.62 });
  $effect(() => void t.set(playing ? 1 : 0, { instant: still() }));

  const d = $derived.by(() => {
    const p = play.map((v, i) => (v + (pause[i] - v) * t.current).toFixed(2));
    return `M${p[0]} ${p[1]}L${p[2]} ${p[3]}L${p[4]} ${p[5]}L${p[6]} ${p[7]}ZM${p[8]} ${p[9]}L${p[10]} ${p[11]}L${p[12]} ${p[13]}L${p[14]} ${p[15]}Z`;
  });
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" aria-hidden="true">
  <path {d} />
</svg>
