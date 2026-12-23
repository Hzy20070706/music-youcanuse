<script lang="ts">
  // 歌曲信息，也在这里改标签。选了好几首时，只改填了的那几项
  import { invoke } from '@tauri-apps/api/core';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import Sheet from './Sheet.svelte';
  import Switch from './Switch.svelte';
  import { stars } from '../lib/actions';
  import { day, t, type Key } from '../lib/lang.svelte';
  import { choose, clock, player, send, whole } from '../lib/player.svelte';

  let { ids, onclose }: { ids: number[]; onclose: () => void } = $props();
  const list = $derived(ids.flatMap((i) => player.byId.get(i) ?? []));
  const one = $derived(list.length === 1 ? list[0] : null);
  $effect(() => {
    if (one) send({ do: 'detail', id: one.id });
  });
  const sound = $derived(one && player.detail?.id === one.id ? player.detail.sound : null);
  const NOTES = ['C', 'C♯', 'D', 'E♭', 'E', 'F', 'F♯', 'G', 'A♭', 'A', 'B♭', 'B'];

  type Field = 'title' | 'artist' | 'album' | 'genre' | 'year' | 'no' | 'disc';
  const FIELDS: [Field, Key][] = [['title', '歌名'], ['artist', '艺人#1'], ['album', '专辑#1'], ['genre', '流派'], ['year', '年份'], ['no', '曲序'], ['disc', '第几张碟']];
  // 大家都一样的先填上，不一样的留空
  const same = (f: Field) => (new Set(list.map((s) => s[f])).size === 1 ? String(list[0][f] || '') : '');
  // svelte-ignore state_referenced_locally
  const before = Object.fromEntries(FIELDS.map(([f]) => [f, same(f)])) as Record<Field, string>;
  let now = $state({ ...before });
  let cover = $state<string | null>(null);
  // 默认只改曲库，不碰音乐文件；选过一次就记住
  let file = $state(localStorage.getItem('writeTags') === '1');
  $effect(() => localStorage.setItem('writeTags', file ? '1' : '0'));
  let find = $state('');
  let swap = $state('');
  const changed = $derived(FIELDS.filter(([f]) => now[f] !== before[f]).map(([f]) => f));
  const swaps = $derived(find ? list.filter((s) => s.title.includes(find)) : []);
  const ready = $derived(changed.length > 0 || cover !== null || swaps.length > 0);

  function save() {
    const edit: Record<string, unknown> = {};
    for (const f of changed) edit[f] = f === 'year' || f === 'no' || f === 'disc' ? whole(now[f]) : now[f];
    if (cover) edit.cover = cover;
    // 只换歌名里的字时，不碰没有这几个字的歌
    const some = Object.keys(edit).length ? ids : swaps.map((s) => s.id);
    if (swaps.length) edit.swap = [find, swap];
    if (some.length) send({ do: 'tag', ids: some, edit, file });
    onclose();
  }
  const facts = $derived(
    !one
      ? []
      : [
          [t('格式'), one.format],
          [t('时长'), clock(one.secs)],
          sound?.bpm ? [t('节奏'), t('每分钟 {0} 拍', Math.round(sound.bpm))] : null,
          sound ? [t('调性'), sound.minor ? t('{0} 小调', NOTES[sound.key]) : t('{0} 大调', NOTES[sound.key])] : null,
          sound ? [t('响度'), `${sound.lufs.toFixed(1)} LUFS`] : null,
          [t('听过'), one.plays ? t('{0} 次', one.plays) : t('还没听过')],
          one.last ? [t('上次听'), day(one.last)] : null,
          one.added ? [t('加进来'), day(one.added)] : null,
        ].filter((x) => x !== null),
  );
</script>

<Sheet title={one ? t('歌曲信息') : t('改 {0} 首的信息', list.length)} {onclose}>
  {#if one}
    <div class="top">
      <span class="art"><Cover track={one} large /></span>
      <dl>{#each facts as [k, v]}<dt>{k}</dt><dd class="cut">{v}</dd>{/each}</dl>
    </div>
    <div class="acts">
      <span class="rate" role="radiogroup" aria-label={t('打分')}>{#each [1, 2, 3, 4, 5] as n}<button role="radio" aria-checked={one.rating === n} aria-label={stars(n)} class:on={n <= one.rating} onclick={() => send({ do: 'rate', ids, to: one.rating === n ? 0 : n })}><Icon name="star" size={18} /></button>{/each}</span>
      <button class="btn line" onclick={async () => (cover = (await choose('image')) ?? cover)}>{cover ? t('已选好图片') : t('换封面')}</button>
      {#if player.prefs.online && one.album}<button class="btn line" onclick={() => send({ do: 'findCover', id: one.id })}><Icon name="globe" size={16} />{t('上网找封面')}</button>{/if}
      {#if one.mine && !one.start && !one.end}<button class="btn line" onclick={() => { send({ do: 'reread', ids: [one.id] }); onclose(); }}>{t('用回文件里写的')}</button>{/if}
      <button class="btn line" onclick={() => void invoke('show', { path: one.path })}>{t('看文件')}</button>
    </div>
  {:else}
    <p class="dim">{t('留空的不动。填了的，这 {0} 首都会改成一样。', list.length)}</p>
  {/if}
  <div class="form">
    {#each FIELDS.filter(([f]) => one || (f !== 'title' && f !== 'no')) as [f, name]}
      <label><span>{t(name)}</span><input class="text" bind:value={now[f]} inputmode={f === 'year' || f === 'no' || f === 'disc' ? 'numeric' : undefined} placeholder={!one && !before[f] ? t('不一样') : ''} spellcheck="false" /></label>
    {/each}
    {#if !one}
      <label><span>{t('歌名里找')}</span><input class="text" bind:value={find} spellcheck="false" /></label>
      <label><span>{t('换成')}</span><input class="text" bind:value={swap} placeholder={find ? t('会改 {0} 首', swaps.length) : ''} spellcheck="false" /></label>
    {/if}
  </div>
  {#if one}<p class="dim path">{one.path}</p>{/if}
  {#snippet foot()}
    <span class="write"><Switch on={file} label={t('同时写进音乐文件')} onchange={(v) => (file = v)} />{t('同时写进音乐文件')}</span>
    <button class="btn" onclick={onclose}>{t('取消')}</button>
    <button class="btn clay" disabled={!ready} onclick={save}>{t('存好')}</button>
  {/snippet}
</Sheet>

<style>
  .top {
    display: flex;
    gap: 18px;
    padding: 6px 0 12px;
  }
  .art {
    flex: none;
    width: 118px;
    height: 118px;
    border-radius: var(--r-tile);
  }
  dl {
    display: grid;
    flex: 1;
    grid-template-columns: max-content minmax(0, 1fr);
    align-content: center;
    gap: 2px 14px;
    font-size: 13px;
  }
  dt {
    color: var(--soft);
  }
  dd {
    margin: 0;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding-bottom: 14px;
  }
  .rate {
    display: flex;
    margin-right: auto;
  }
  .rate button {
    padding: 4px 2px;
    border: 0;
    background: none;
    color: var(--faint);
    transition: scale 0.4s var(--spring);
  }
  .rate button:global([data-down]) {
    scale: 0.8;
  }
  .rate .on {
    color: var(--clay);
  }
  .rate .on :global(path) {
    fill: currentColor;
  }
  .form {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px 14px;
  }
  .form label:first-child {
    grid-column: 1 / -1;
  }
  label span {
    display: block;
    padding-bottom: 3px;
    color: var(--soft);
    font-size: 12px;
  }
  .dim {
    color: var(--soft);
    font-size: 12.5px;
  }
  p.dim:first-child {
    padding-bottom: 12px;
  }
  .path {
    margin-top: 14px;
    overflow-wrap: anywhere;
    -webkit-user-select: text;
    user-select: text;
  }
  .write {
    display: flex;
    align-items: center;
    gap: 9px;
    margin-right: auto;
    font-size: 13px;
  }
</style>
