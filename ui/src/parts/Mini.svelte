<script lang="ts">
  // 迷你窗：一条小窗，浮在别的窗口上面
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import PlayGlyph from './PlayGlyph.svelte';
  import Slider from './Slider.svelte';
  import { t } from '../lib/lang.svelte';
  import { clock, player, send } from '../lib/player.svelte';

  let { onback }: { onback: () => void } = $props();
  const s = $derived(player.s);
  const song = $derived(player.current);
</script>

<div class="mini" data-tauri-drag-region>
  <span class="art">{#if song}<Cover track={song} />{/if}</span>
  <div class="mid" data-tauri-drag-region>
    <div class="cut title" data-tauri-drag-region>{song?.title ?? t('还没有在放的歌')}</div>
    <div class="cut sub" data-tauri-drag-region>{song ? song.artist || t('未知艺人') : ''}</div>
    <div class="keys">
      <button class="btn icon love" class:on={song?.loved} disabled={!player.song || player.song.talk} aria-label={song?.loved ? t('不再喜欢这首') : t('喜欢这首')} onclick={() => player.love()}><Icon name={song?.loved ? 'hearted' : 'heart'} size={17} /></button>
      <button class="btn icon" aria-label={t('上一首')} data-k="previous" disabled={!song} onclick={() => player.step(-1)}><Icon name="prev" /></button>
      <button class="play" aria-label={s.playing ? t('暂停') : t('播放')} data-k="play" disabled={!song} onclick={() => send({ do: 'toggle' })}><PlayGlyph playing={s.playing} size={20} /></button>
      <button class="btn icon" aria-label={t('下一首')} data-k="next" disabled={!song} onclick={() => player.step(1)}><Icon name="next" /></button>
      <button class="btn icon" aria-label={t('变回大窗口')} title={t('变回大窗口')} onclick={onback}><Icon name="mini" /></button>
    </div>
    <div class="bar"><span class="mono">{clock(player.pos)}</span><Slider label={t('播放进度')} value={s.dur ? player.pos / s.dur : 0} text={clock(player.pos)} step={s.dur ? 5 / s.dur : 0} disabled={!s.dur} onchange={(v) => player.seek(v * s.dur)} /><span class="mono">{s.radio ? t('直播') : clock(s.dur)}</span></div>
  </div>
</div>

<style>
  .mini {
    display: flex;
    align-items: center;
    gap: 14px;
    height: 100%;
    padding: 12px 16px 10px 14px;
    background: var(--card);
  }
  /* Mac 的红绿灯按钮在左上角，给它们让一行 */
  :global(:root[data-os='mac']) .mini {
    padding-top: 32px;
  }
  .art {
    flex: none;
    width: 100px;
    height: 100px;
    border-radius: var(--r-tile);
    background: var(--sunk);
    pointer-events: none;
  }
  .mid {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-weight: 550;
    line-height: 1.35;
  }
  .sub {
    min-height: 18px;
    color: var(--soft);
    font-size: 12px;
    line-height: 1.4;
  }
  .keys {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 2px -8px 0;
  }
  .play {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border: 0;
    border-radius: 50%;
    background: var(--clay);
    color: #fffdf8;
    transition: transform 0.55s var(--spring);
  }
  .play:global([data-down]) {
    transform: scale(0.9);
    transition-duration: 0.07s;
  }
  .play:disabled {
    background: var(--sunk);
    color: var(--faint);
  }
  .love.on {
    color: var(--clay);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--soft);
    font-size: 10.5px;
  }
</style>
