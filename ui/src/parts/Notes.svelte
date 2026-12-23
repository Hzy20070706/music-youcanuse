<script lang="ts">
  // 这一集的简介。里面写着的时间点得动
  import { player, type Track } from '../lib/player.svelte';
  import { t } from '../lib/lang.svelte';
  let { track }: { track: Track } = $props();
  const about = $derived(player.kept.find((e) => e.track === track.id)?.about ?? '');
  const secs = (s: string) => s.split(':').reduce((all, p) => all * 60 + +p, 0);
  // 时间点夹在文字里：偶数格是文字，奇数格是时间。前面紧挨着数字或冒号的不算
  const cut = (text: string) => {
    const out = [''];
    let at = 0;
    for (const m of text.matchAll(/\d{1,2}(?::\d{2}){1,2}(?![\d:])/g)) {
      if (/[\d:]/.test(text[m.index - 1] ?? '')) continue;
      out[out.length - 1] += text.slice(at, m.index);
      out.push(m[0], '');
      at = m.index + m[0].length;
    }
    out[out.length - 1] += text.slice(at);
    return out;
  };
  const parts = $derived(cut(about));
</script>

<div class="notes">
  {#if about}{#each parts as p, i}{#if i % 2 && secs(p) < track.secs}<button class="mono" onclick={() => player.seek(secs(p))}>{p}</button>{:else}{p}{/if}{/each}{:else}{t('这一集没写简介。')}{/if}
</div>

<style>
  .notes {
    max-height: 100%;
    overflow: hidden auto;
    padding: 6vh 12px 6vh 4px;
    color: var(--soft);
    font-size: 15px;
    line-height: 1.8;
    white-space: pre-line;
    user-select: text;
    mask-image: linear-gradient(transparent, #000 7%, #000 90%, transparent);
  }
  button {
    padding: 0 5px;
    border: 0;
    border-radius: 6px;
    background: var(--tint);
    color: var(--clay-text);
    font-size: 0.88em;
    transition: transform 0.4s var(--spring);
  }
  button:global([data-down]) {
    transform: scale(0.94);
  }
</style>
