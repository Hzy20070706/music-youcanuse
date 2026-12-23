<script lang="ts">
  // 桌面歌词：一条小窗，写着正在唱的这句和下一句。按住能拖走
  import { invoke } from '@tauri-apps/api/core';
  import { events } from '../lib/events';
  import { onMount } from 'svelte';
  import { fly } from 'svelte/transition';
  import Icon from './Icon.svelte';
  import PlayGlyph from './PlayGlyph.svelte';
  import { speech, t } from '../lib/lang.svelte';
  import { send, still, type Lyrics, type OnAir, type Prefs, type Track } from '../lib/player.svelte';

  let track = $state.raw<Track | null>(null);
  let lyric = $state.raw<Lyrics | null>(null);
  let playing = $state(false);
  let theme = $state('system');
  let at = $state(-1);
  let id: number | null = null;
  // 歌放到哪，按收到的位置和本机时钟自己往前推，不用每一帧都来问
  let base = { pos: 0, when: 0, speed: 1 };
  let speeds = { speed: 1, talkSpeed: 1 };
  const pace = (t: Track | null) => (t?.talk ? speeds.talkSpeed : speeds.speed);
  let timer = 0;
  const now = () => base.pos + (playing ? ((performance.now() - base.when) / 1000) * base.speed : 0);

  function plan() {
    clearTimeout(timer);
    if (!lyric?.timed) return void (at = -1);
    const pos = now() - lyric.shift + 0.12;
    const next = lyric.lines.findIndex((l) => l.t > pos);
    at = (next < 0 ? lyric.lines.length : next) - 1;
    if (playing && next >= 0) timer = window.setTimeout(plan, Math.max(30, ((lyric.lines[next].t - pos) / base.speed) * 1000 + 10));
  }
  const dark = matchMedia('(prefers-color-scheme: dark)');
  let sys = $state(dark.matches);
  dark.addEventListener('change', (e) => (sys = e.matches));
  $effect(() => {
    document.documentElement.dataset.theme = theme === 'system' ? (sys ? 'dark' : 'light') : theme;
  });

  onMount(() => {
    void events<{ kind: string } & Record<string, unknown>>((e) => {
      if (e.kind === 'state') {
        const s = e as unknown as { radio: OnAir | null; current: number | null; playing: boolean; pos: number; theme: string };
        playing = s.playing;
        theme = s.theme;
        base = { ...base, pos: s.pos, when: performance.now() };
        if (s.radio) {
          // 电台没有歌词，写它说的歌名和台名
          id = -1;
          lyric = null;
          track = { id, title: s.radio.song || s.radio.name, artist: s.radio.waiting ? t('正在连…') : s.radio.song ? s.radio.name : t('电台') } as Track;
        } else if (s.current !== id) {
          id = s.current;
          lyric = null;
          if (id !== null) {
            send({ do: 'lyrics', id });
            if (track?.id !== id) send({ do: 'peek' });
          }
        }
        plan();
      } else if (e.kind === 'tracks') {
        const hit = (e.tracks as Track[]).find((x) => x.id === id) ?? (id === null ? (e.tracks as Track[])[0] : undefined);
        if (hit) {
          // 播客和歌各有各的快慢
          base = { pos: now(), when: performance.now(), speed: pace(hit) };
          track = hit;
          plan();
        }
      } else if (e.kind === 'lyrics' && (e as unknown as Lyrics).id === id) {
        lyric = e as unknown as Lyrics;
        plan();
      } else if (e.kind === 'prefs') {
        const p = e as unknown as Prefs;
        speeds = p;
        speech.set(p.language);
        document.documentElement.dataset.accent = p.accent;
        base = { pos: now(), when: performance.now(), speed: pace(track) };
      }
    }).then(() => send({ do: 'peek' }));
  });
  const line = $derived(lyric?.lines[at]);
  const main = $derived(line?.text || (track && track.id === id ? track.title : t('陶音')));
  const under = $derived(line ? line.also || lyric!.lines[at + 1]?.text || '' : (track?.artist ?? ''));
</script>

<div class="strip" data-tauri-drag-region>
  {#key main}<p class="cut one" data-tauri-drag-region in:fly={{ y: 8, duration: still() ? 0 : 260 }}>{main}</p>{/key}
  <p class="cut two" data-tauri-drag-region>{under}</p>
  <div class="keys">
    <button class="btn icon" aria-label={t('上一首')} onclick={() => send({ do: 'previous' })}><Icon name="prev" size={16} /></button>
    <button class="btn icon" aria-label={playing ? t('暂停') : t('播放')} onclick={() => send({ do: 'toggle' })}><PlayGlyph {playing} size={18} /></button>
    <button class="btn icon" aria-label={t('下一首')} onclick={() => send({ do: 'next' })}><Icon name="next" size={16} /></button>
    <button class="btn icon" aria-label={t('关掉桌面歌词')} onclick={() => void invoke('strip', { on: false })}><Icon name="close" size={15} /></button>
  </div>
</div>

<style>
  .strip {
    display: grid;
    align-content: center;
    height: 100%;
    padding: 8px 22px;
    background: var(--card);
    text-align: center;
  }
  .one {
    color: var(--clay-text);
    font: 500 25px/1.4 var(--serif);
  }
  .two {
    min-height: 21px;
    color: var(--soft);
    font-size: 14px;
  }
  .keys {
    position: absolute;
    top: 50%;
    right: 10px;
    display: flex;
    padding: 2px;
    border-radius: 12px;
    background: var(--card);
    box-shadow: var(--shadow);
    opacity: 0;
    translate: 0 -50%;
    transition: opacity 0.2s;
  }
  .strip:hover .keys,
  .keys:focus-within {
    opacity: 1;
  }
</style>
