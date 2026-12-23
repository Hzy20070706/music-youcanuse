<script lang="ts">
  // 和正在放的这首像的歌，写着像在哪
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { queueUp } from '../lib/actions';
  import { t } from '../lib/lang.svelte';
  import { player, reason, send, type Track } from '../lib/player.svelte';

  let { track }: { track: Track } = $props();
  $effect(() => {
    void player.ears.done;
    send({ do: 'similar', id: track.id });
  });
  const picks = $derived((player.similar?.id === track.id ? player.similar.picks : []).flatMap((p) => { const s = player.byId.get(p.id); return s ? [{ s, why: p.why.map(reason).join(t('，#1')) }] : []; }));
</script>

<div class="similar">
  <header><h2>{t('和它像的歌')}</h2><button class="btn line" disabled={!picks.length} onclick={() => send({ do: 'radio', id: track.id })}><Icon name="radio" size={16} />{t('一路放下去')}</button></header>
  <div class="list" role="list" aria-label={t('和它像的歌')}>
    {#each picks as { s, why }, i (s.id)}
      <div class="item rise" style:animation-delay="{Math.min(i, 14) * 22}ms" role="listitem">
        <button class="go" onclick={() => player.play([s])} aria-label={t('播放 {0}', s.title)}>
          <span class="art"><Cover track={s} /></span>
          <span class="words"><span class="cut">{s.title}<i>{' · '}{s.artist || t('未知艺人')}</i></span><span class="cut why">{why}</span></span>
        </button>
        <button class="btn icon" aria-label={t('下一首播放')} title={t('下一首播放')} onclick={() => queueUp([s.id], true)}><Icon name="playNext" size={16} /></button>
      </div>
    {:else}
      <p>{t('曲库里还没有和它像的歌。')}</p>
    {/each}
  </div>
</div>

<style>
  .similar {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 4px 8px 9px;
  }
  h2 {
    font-size: 18px;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow: hidden auto;
  }
  .item {
    display: flex;
    align-items: center;
    border-radius: 14px;
  }
  .item:hover {
    background: var(--hover);
  }
  .go {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 11px;
    min-width: 0;
    padding: 7px 9px;
    border: 0;
    background: none;
    text-align: left;
    transition: transform 0.5s var(--spring);
  }
  .go:global([data-down]) {
    transform: scale(0.97);
    transition-duration: 0.07s;
  }
  .art {
    flex: none;
    width: 38px;
    height: 38px;
    border-radius: var(--r-tile);
  }
  .words,
  .words > span {
    display: block;
    min-width: 0;
  }
  .words {
    flex: 1;
  }
  i {
    color: var(--soft);
    font-style: normal;
  }
  .why {
    color: var(--clay-text);
    font-size: 12px;
  }
  .item > .btn {
    margin-right: 5px;
    opacity: 0;
  }
  .item:hover > .btn,
  .item > .btn:focus-visible {
    opacity: 1;
  }
  p {
    padding: 14px 10px;
    color: var(--soft);
  }
</style>
