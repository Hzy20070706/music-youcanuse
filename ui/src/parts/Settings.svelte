<script lang="ts">
  // 设置
  import { invoke } from '@tauri-apps/api/core';
  import Choice from './Choice.svelte';
  import Icon from './Icon.svelte';
  import Sheet from './Sheet.svelte';
  import Switch from './Switch.svelte';
  import { LANGS, t, type Key } from '../lib/lang.svelte';
  import { mac, os } from '../lib/os';
  import { player, send, still, whole, type Prefs } from '../lib/player.svelte';

  let { onclose, onkeys, ondupes }: { onclose: () => void; onkeys: () => void; ondupes: () => void } = $props();
  const p = $derived(player.prefs);
  const set = (change: Partial<Prefs>) => player.set(change);
  send({ do: 'devices' });
  let sure = $state(false);
  const thisYear = new Date().getFullYear();
  const born = $derived(p.born);
  const teens = $derived(born ? player.tracks.filter((x) => x.year >= born + 10 && x.year <= born + 19).length : 0);

  // 上面的分页：点一下滑到那一段，自己滚的时候也跟着走
  const PARTS: [string, Key][] = [['look', '外观'], ['play', '播放#1'], ['library', '曲库'], ['privacy', '隐私'], ['about', '关于']];
  let part = $state('look');
  let box: HTMLElement | null = null;
  let hold = 0;
  const marks = () => [...(box?.querySelectorAll<HTMLElement>('h3[data-part]') ?? [])];
  const follow = (el: HTMLElement) => {
    box = el.closest<HTMLElement>('.in');
    const see = () => {
      if (!box || performance.now() < hold) return;
      const end = box.scrollTop + box.clientHeight >= box.scrollHeight - 4;
      part = (end ? marks().at(-1) : marks().findLast((h) => h.offsetTop - box!.scrollTop < 70))?.dataset.part ?? 'look';
    };
    box?.addEventListener('scroll', see, { passive: true });
    return () => box?.removeEventListener('scroll', see);
  };
  function jump(to: string) {
    part = to;
    hold = performance.now() + 700;
    const h = marks().find((h) => h.dataset.part === to);
    if (h && box) box.scrollTo({ top: to === 'look' ? 0 : h.offsetTop - 14, behavior: still() ? 'auto' : 'smooth' });
  }
  const ACCENTS: [string, Key][] = [['clay', '陶土'], ['moss', '苔'], ['lake', '湖'], ['plum', '梅'], ['gold', '栗']];
</script>

{#snippet row(name: string, note: string, on: boolean, change: (on: boolean) => void)}
  <div class="row"><span>{name}{#if note}<small>{note}</small>{/if}</span><Switch {on} label={name} onchange={change} /></div>
{/snippet}

{#snippet tabs()}<Choice label={t('设置')} value={part} options={PARTS.map(([k, n]): [string, string] => [k, t(n)])} onchange={jump} />{/snippet}

<Sheet title={t('设置')} wide {onclose} {tabs}>
  <h3 data-part="look" {@attach follow}>{t('语言和外观')}</h3>
  <div class="row"><span>{t('语言')}</span><select aria-label={t('语言')} value={p.language} onchange={(e) => set({ language: e.currentTarget.value })}><option value="system">{t('跟随系统')}</option>{#each Object.entries(LANGS) as [k, name]}<option value={k}>{name}</option>{/each}</select></div>
  <div class="row"><span>{t('深浅')}</span><Choice label={t('深浅')} value={player.s.theme} options={[['system', t('跟随系统')], ['light', t('浅色')], ['dark', t('深色')]]} onchange={(to) => { player.s = { ...player.s, theme: to }; send({ do: 'theme', to }); }} /></div>
  <div class="row"><span>{t('主色')}</span><span class="dots" role="radiogroup" aria-label={t('主色')}>{#each ACCENTS as [a, name]}<button role="radio" aria-checked={p.accent === a} aria-label={t(name)} title={t(name)} data-dot={a} onclick={() => set({ accent: a })}></button>{/each}</span></div>
  <div class="row"><span>{t('大小')}</span><Choice label={t('大小')} value={p.zoom} options={[[0.9, t('小')], [1, t('标准')], [1.12, t('大')], [1.25, t('更大')]]} onchange={(zoom) => set({ zoom })} /></div>
  <div class="row"><span>{t('正在播放的画面')}</span><Choice label={t('正在播放的画面')} value={p.face} options={[['rings', t('圆环')], ['disc', t('唱片')], ['plain', t('只有封面')]]} onchange={(face) => set({ face })} /></div>

  <h3 data-part="play">{t('播放#1')}</h3>
  <div class="row"><span>{t('从哪里出声')}</span><select aria-label={t('从哪里出声')} value={p.device} onchange={(e) => set({ device: e.currentTarget.value })}><option value="">{t('跟随系统')}</option>{#each player.devices as [id, name]}<option value={id}>{name}</option>{/each}{#if p.device && !player.devices.some(([id]) => id === p.device)}<option value={p.device}>{t('上次选的设备（现在不在）')}</option>{/if}</select></div>
  {@render row(t('队列放完，接着放相似的歌'), '', p.autoplay, (autoplay) => set({ autoplay }))}
  {@render row(t('很长的音频从上次停的地方接着放'), t('20 分钟以上的有声书、混音'), p.resume, (resume) => set({ resume }))}
  {@render row(t('换歌时发系统通知'), t('正看着陶音的时候不发'), p.notify, (notify) => set({ notify }))}
  {@render row(t('全局快捷键'), mac ? t('在别的程序里也能用：⌥⌘ 加空格、左右、上下、L') : t('在别的程序里也能用：Ctrl+Alt 加空格、左右、上下、L'), p.global, (global) => set({ global }))}
  {#if os === 'windows'}{@render row(t('点 × 收到托盘，不退出'), '', p.tray, (tray) => set({ tray }))}{/if}
  <div class="row"><span>{t('快捷键')}</span><button class="btn line" onclick={onkeys}><Icon name="keys" size={16} />{t('查看和更改')}</button></div>

  <h3 data-part="library">{t('曲库')}</h3>
  {#each player.folders as f}
    <div class="row folder"><Icon name="folder" size={16} /><span class="cut" title={f}>{f}</span><button class="btn" onclick={() => send({ do: 'dropFolder', path: f })}>{t('不再自动看')}</button></div>
  {:else}
    <p class="dim">{t('还没有加过文件夹。加过的文件夹里有了新歌，会自动加进来。')}</p>
  {/each}
  <div class="acts">
    <button class="btn line" onclick={() => { send({ do: 'look' }); }}>{t('看看有没有新歌')}</button>
    <button class="btn line" onclick={() => send({ do: 'reread', ids: [] })}>{t('重读所有标签')}</button>
    <button class="btn line" onclick={ondupes}>{t('找重复的歌')}</button>
  </div>

  <h3 data-part="privacy">{t('推荐和隐私')}</h3>
  {@render row(t('在后台听曲库里的歌'), player.ears.done < player.ears.total ? t('已经听懂 {0}/{1} 首。算节奏、音色和响度，只在这台电脑上', player.ears.done, player.ears.total) : t('{0} 首都听过了。算节奏、音色和响度，只在这台电脑上', player.ears.total), p.listen, (listen) => set({ listen }))}
  {@render row(t('记下听过什么'), t('猜你想听、统计和时间胶囊要用。只存在这台电脑上'), p.history, (history) => set({ history }))}
  <div class="row"><span>{t('收听记录')}{#if sure}<small>{t('时间胶囊和写在里面的话也会一起清掉，不能撤销')}</small>{/if}</span>{#if sure}<span class="acts tight"><button class="btn clay" onclick={() => { send({ do: 'clearHistory' }); player.guessAgain(); sure = false; }}>{t('确定清空')}</button><button class="btn" onclick={() => (sure = false)}>{t('取消')}</button></span>{:else}<button class="btn line" onclick={() => (sure = true)}>{t('清空')}</button>{/if}</div>
  <div class="row"><span>{t('出生年份')}<small>{born ? t('猜你想听里会有“十几岁时的歌”，曲库里那些年的歌有 {0} 首，满 5 首才出现', teens) : t('填了以后，猜你想听里会有“十几岁时的歌”。只存在这台电脑上')}</small></span><input class="text year" type="number" min="1900" max={thisYear} aria-label={t('出生年份')} placeholder={t('没填')} value={born || ''} onchange={(e) => { const y = whole(e.currentTarget.value); const ok = y >= 1900 && y <= thisYear; set({ born: ok ? y : 0 }); if (!ok) e.currentTarget.value = ''; }} /></div>
  {@render row(t('允许联网'), t('关着时陶音完全不联网。打开后只在你点了按钮时才连：找歌词或封面，发一次歌名、艺人和专辑名；听电台、订播客，连它们自己的地址；按名字找播客，发那几个字'), p.online, (online) => set({ online }))}

  {@render row(t('听完的播客，下次打开时删掉文件'), t('只删陶音自己下载的，听到哪了还记着'), p.tidy, (tidy) => set({ tidy }))}

  <h3 data-part="about">{t('关于')}</h3>
  <div class="row"><span>{t('陶音')} 0.4<small>{t('自己用的本地播放器，MIT 许可')}</small></span><button class="btn line" onclick={() => void invoke('show', { path: null })}>{t('打开数据文件夹')}</button></div>
</Sheet>

<style>
  h3 {
    margin: 18px 0 4px;
    color: var(--clay-text);
    font-size: 12.5px;
    font-weight: 500;
  }
  h3:first-child {
    margin-top: 2px;
  }
  .year {
    flex: none;
    width: 96px;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 18px;
    min-height: 44px;
    padding: 5px 0;
    border-bottom: 1px solid var(--line);
  }
  small {
    display: block;
    color: var(--soft);
    font-size: 12px;
  }
  .folder span {
    flex: 1;
  }
  .folder {
    gap: 10px;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 10px;
  }
  .tight {
    padding: 0;
  }
  .dim {
    padding: 8px 0 0;
    color: var(--soft);
    font-size: 12.5px;
  }
  .dots {
    display: flex;
    gap: 9px;
  }
  .dots button {
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--dot);
    transition: scale 0.4s var(--spring);
  }
  .dots button:global([data-down]) {
    scale: 0.82;
  }
  .dots button[aria-checked='true'] {
    box-shadow:
      0 0 0 2px var(--card),
      0 0 0 4px var(--dot);
  }
  [data-dot='clay'] { --dot: #cc785c; }
  [data-dot='moss'] { --dot: #7b8f5f; }
  [data-dot='lake'] { --dot: #5f8b9c; }
  [data-dot='plum'] { --dot: #a3687e; }
  [data-dot='gold'] { --dot: #b08340; }
</style>
