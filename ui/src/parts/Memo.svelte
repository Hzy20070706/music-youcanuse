<script lang="ts">
  // 这首歌让我想起……：给一首歌留一句话，下次放到它时淡淡地出现
  import { t } from '../lib/lang.svelte';
  import { player, send, type Track } from '../lib/player.svelte';

  let { track }: { track: Track } = $props();
  // 写到一半歌换了也不打断，写完还是记在原来那首上
  let edit = $state<{ id: number; title: string; text: string } | null>(null);

  function save() {
    const e = edit;
    edit = null;
    if (!e) return;
    const text = e.text.trim().replace(/\s+/g, ' ');
    if (text === (player.byId.get(e.id)?.memo ?? '')) return;
    send({ do: 'memo', id: e.id, text });
    player.say(text ? t('记下了，下次放到《{0}》时会出现', e.title) : t('擦掉了'));
  }
  function key(e: KeyboardEvent) {
    // 拼音还没选字时，回车和 Esc 归输入法管
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Escape') {
      e.stopPropagation();
      edit = null;
    } else if (e.key === 'Enter') save();
  }
  $effect(() => save);
</script>

{#if edit}
  <div class="memo">
    {#if edit.id !== track.id}<span class="cut of">《{edit.title}》</span>{/if}
    <input class="text" maxlength="200" {@attach (el) => el.focus()} aria-label={t('《{0}》让我想起……', edit.title)} placeholder={t('这首歌让我想起……')} bind:value={edit.text} onblur={save} onkeydown={key} />
  </div>
{:else}
  {#key track.id}
    <button class="memo line rise" class:blank={!track.memo} title={track.memo ? t('改这句话') : undefined} onclick={() => (edit = { id: track.id, title: track.title, text: track.memo })}>{track.memo || t('这首歌让我想起……')}</button>
  {/key}
{/if}

<style>
  .memo {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 34px;
    margin-top: 10px;
  }
  .line {
    display: -webkit-box;
    overflow: hidden;
    padding: 5px 0;
    border: 0;
    background: none;
    color: var(--soft);
    font: 400 15px/1.6 var(--serif);
    text-align: left;
    overflow-wrap: anywhere;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .line:hover {
    color: var(--ink);
  }
  .blank {
    font: 400 12.5px/1.9 var(--sans);
  }
  .of {
    flex: 0 1 auto;
    max-width: 40%;
    color: var(--soft);
    font-size: 12.5px;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
</style>
