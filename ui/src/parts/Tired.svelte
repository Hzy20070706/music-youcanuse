<script lang="ts">
  // 听腻了：先看看最近还听过什么，点一首就换过去；腻了的那首收起来两三周
  import Cover from './Cover.svelte';
  import Sheet from './Sheet.svelte';
  import { t } from '../lib/lang.svelte';
  import { player, send } from '../lib/player.svelte';

  let { id, onclose }: { id: number; onclose: () => void } = $props();
  $effect(() => send({ do: 'lately', id }));
  const song = $derived(player.byId.get(id));
  const name = $derived(song?.title ?? '');
  const others = $derived(player.lately?.id === id ? player.lately.ids.flatMap((i) => (i === player.s.current ? [] : (player.byId.get(i) ?? []))) : []);
  const playing = $derived(!player.s.radio && player.s.current === id);

  function away(to?: number) {
    send({ do: 'tired', id, to: to ?? null });
    player.guessAgain();
    player.say(t('《{0}》收起来了，两三周后回来', name), true);
    onclose();
  }
</script>

<Sheet title={t('听腻了')} {onclose}>
  {#if others.length}
    <p>{t('最近一个月你还听过这些。点一首就换过去，《{0}》先收起来两三周，到时候自己回来。', name)}</p>
    <div class="list">
      {#each others as s (s.id)}
        <button onclick={() => away(s.id)} aria-label={t('换成《{0}》', s.title)}>
          <span class="art"><Cover track={s} /></span>
          <span class="words"><span class="cut">{s.title}</span><span class="cut sub">{s.artist || t('未知艺人')}</span></span>
        </button>
      {/each}
    </div>
  {:else}
    <p>{t('《{0}》先收起来两三周，不推荐，随机也会跳过，到时候自己回来。', name)}</p>
  {/if}
  {#snippet foot()}
    <button class="btn" onclick={onclose}>{t('取消')}</button>
    <button class="btn clay" onclick={() => away()}>{playing ? t('收起来，放下一首') : t('收起来')}</button>
  {/snippet}
</Sheet>

<style>
  p {
    padding: 4px 0 10px;
    color: var(--soft);
    font-size: 13px;
    line-height: 1.7;
    overflow-wrap: anywhere;
  }
  .list {
    margin: 0 -9px;
  }
  .list button {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    min-width: 0;
    padding: 7px 9px;
    border: 0;
    border-radius: 14px;
    background: none;
    text-align: left;
  }
  .list button:hover {
    background: var(--hover);
  }
  .art {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: var(--r-tile);
  }
  .words,
  .words > span {
    display: block;
    min-width: 0;
  }
  .sub {
    color: var(--soft);
    font-size: 12px;
  }
</style>
