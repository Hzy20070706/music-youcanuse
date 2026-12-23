<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import { onMount, tick } from 'svelte';
  import { fly } from 'svelte/transition';
  import { mixName, mixNote, unnamed } from './lib/actions';
  import { pan, pinch } from './lib/gesture';
  import { actionOf, chord, type Action } from './lib/keys';
  import { collate, t, type Key } from './lib/lang.svelte';
  import { flyFrom } from './lib/move';
  import { drag, mac } from './lib/os';
  import { byAlbum, pick, player, send, span, type List, type Mix, type Track } from './lib/player.svelte';
  import { tap } from './lib/press';
  import Cover from './parts/Cover.svelte';
  import Discover from './parts/Discover.svelte';
  import Edit from './parts/Edit.svelte';
  import Groups, { type By as Split } from './parts/Groups.svelte';
  import Help from './parts/Help.svelte';
  import Icon from './parts/Icon.svelte';
  import Menu, { type Item } from './parts/Menu.svelte';
  import Mini from './parts/Mini.svelte';
  import NowPlaying from './parts/NowPlaying.svelte';
  import PlayerCard from './parts/PlayerCard.svelte';
  import Podcasts from './parts/Podcasts.svelte';
  import Grid from './parts/Grid.svelte';
  import Radio from './parts/Radio.svelte';
  import Queue from './parts/Queue.svelte';
  import RuleEdit from './parts/RuleEdit.svelte';
  import Search, { type Go } from './parts/Search.svelte';
  import Settings from './parts/Settings.svelte';
  import SideBar, { VIEWS, type View } from './parts/SideBar.svelte';
  import Sound from './parts/Sound.svelte';
  import Tired from './parts/Tired.svelte';
  import Stats from './parts/Stats.svelte';
  import TrackList, { type By, type Sort } from './parts/TrackList.svelte';

  /** 从某一页点进去的地方 */
  const home = (path: string) => path.replace(/[^/\\]*$/, '');
  type Place = { is: 'album' | 'artist' | 'genre' | 'year'; name: string } | { is: 'list'; id: number } | { is: 'mix'; mix: Mix } | { is: 'stats' } | { is: 'dupes' };

  let view = $state<View>(VIEWS.find((v) => v === localStorage.getItem('view')) ?? 'songs');
  // 点进去的路，返回时一层层退
  let trail = $state.raw<Place[]>([]);
  const place = $derived(trail.at(-1) ?? null);
  const album = $derived(place?.is === 'album' ? place.name : null);
  let query = $state('');
  let nowOpen = $state(false);
  let side = $state<'about' | 'lyrics' | 'similar'>('about');
  let panel = $state<'queue' | 'sound' | null>(null);
  let sheet = $state<{ is: 'help' } | { is: 'settings' } | { is: 'tired'; id: number } | { is: 'edit'; ids: number[] } | { is: 'rule'; list?: List; smart?: boolean; ids?: number[] } | null>(null);
  let small = $state(false);
  let dropping = $state(false);
  let search = $state<HTMLInputElement>();
  // 上次怎么排、停在哪一页，下次打开还是那样
  const kept = localStorage.getItem('sort');
  let sort = $state<Sort>(kept ? JSON.parse(kept) : null);
  $effect(() => localStorage.setItem('sort', JSON.stringify(sort)));
  $effect(() => localStorage.setItem('view', view));
  let songs = $state<{ reveal(): void }>();

  // 自己先按字面找，拼音、繁简这些等核心回话补上，几毫秒的事
  const hits = $derived(player.found && player.found.q === query && query.trim() ? new Map(player.found.ids.map((id, i) => [id, i])) : null);
  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const all = view === 'loved' ? player.tracks.filter((s) => s.loved) : player.tracks;
    if (!q) return all;
    return all.filter((s) => hits?.has(s.id) || `${s.title}\n${s.artist}\n${s.album}`.toLowerCase().includes(q));
  });
  const text = (by: By): by is 'title' | 'album' | 'artist' => by === 'title' || by === 'album' || by === 'artist';
  function arrange(list: Track[], s: Sort) {
    if (!s) return list;
    const { by } = s;
    const out = [...list].sort((a, b) => (text(by) ? collate(a[by], b[by]) : a[by] - b[by]));
    return s.down ? out.reverse() : out;
  }
  // 搜索时像的排前面，除非自己定了怎么排
  const sorted = $derived(sort || !hits ? arrange(filtered, sort) : [...filtered].sort((a, b) => (hits.get(a.id) ?? 1e9) - (hits.get(b.id) ?? 1e9)));
  const albums = $derived.by(() => {
    const map = new Map<string, Track[]>();
    for (const s of filtered) {
      const list = map.get(s.album);
      if (list) list.push(s);
      else map.set(s.album, [s]);
    }
    return [...map].sort(([a], [b]) => (a ? (b ? collate(a, b) : -1) : 1));
  });
  const songOf = (ids: number[]) => ids.flatMap((id) => player.byId.get(id) ?? []);
  // 同名同艺人、长短差不多的算重复
  const dupes = $derived.by(() => {
    if (place?.is !== 'dupes') return [];
    const map = new Map<string, Track[]>();
    for (const s of player.tracks) {
      const k = `${s.title.toLowerCase().replace(/[\s\p{P}]+/gu, '')}\n${s.artist.toLowerCase()}`;
      (map.get(k) ?? map.set(k, []).get(k)!).push(s);
    }
    return [...map.values()].flatMap((l) => (l.length > 1 ? l.filter((a) => l.some((b) => b !== a && Math.abs(a.secs - b.secs) < 4)) : []));
  });
  const list = $derived(place?.is === 'list' ? player.lists.find((l) => l.id === place.id) : undefined);
  const inside = $derived.by((): Track[] => {
    if (!place) return [];
    switch (place.is) {
      case 'album':
        // 同一张专辑里可能有好几位艺人，所以按文件夹和曲号排，不按艺人
        return player.tracks.filter((s) => s.album === place.name).sort((a, b) => collate(home(a.path), home(b.path)) || a.disc - b.disc || a.no - b.no);
      case 'artist':
      case 'genre':
        return player.tracks.filter((s) => s[place.is as 'artist' | 'genre'] === place.name);
      case 'year':
        return player.tracks.filter((s) => (s.year ? String(Math.floor(s.year / 10) * 10) : '') === place.name);
      case 'list':
        return list ? songOf(list.ids) : [];
      case 'mix':
        return songOf(place.mix.ids);
      case 'dupes':
        return dupes;
      default:
        return [];
    }
  });
  // 点进去的页各自排各自的，不和曲库的排法混在一起
  let innerSort = $state<Sort>(null);
  const shownInside = $derived(arrange(inside, innerSort));
  const heading = $derived.by(() => {
    if (!place) return '';
    switch (place.is) {
      case 'artist':
        return place.name || t('未知艺人');
      case 'genre':
        return place.name || t('没写流派');
      case 'year':
        return place.name ? t('{0} 年代', place.name) : t('没写年份');
      case 'list':
        return list?.name ?? '';
      case 'mix':
        return mixName(place.mix);
      case 'dupes':
        return t('重复的歌');
      default:
        return '';
    }
  });
  const shelf = $derived.by(() => {
    if (place?.is !== 'artist') return [];
    const map = new Map<string, Track>();
    for (const s of inside) if (s.album && (!map.has(s.album) || (!map.get(s.album)!.cover && s.cover))) map.set(s.album, s);
    return [...map.values()];
  });
  const seconds = (l: Track[]) => l.reduce((n, s) => n + s.secs, 0);
  const artists = (l: Track[]) => {
    const names = [...new Set(l.map((s) => s.artist).filter(Boolean))];
    return names.length > 1 ? t('群星') : (names[0] ?? t('未知艺人'));
  };

  const hour = new Date().getHours();
  const hello: Key = hour < 5 ? '夜深了，想听点什么？' : hour < 11 ? '早上好，想听点什么？' : hour < 14 ? '中午好，想听点什么？' : hour < 18 ? '下午好，想听点什么？' : '晚上好，想听点什么？';

  const dark = matchMedia('(prefers-color-scheme: dark)');
  let systemDark = $state(dark.matches);
  $effect(() => {
    const s = player.s.theme;
    const theme = s === 'system' ? (systemDark ? 'dark' : 'light') : s;
    document.documentElement.dataset.theme = theme;
    if (!mac) void invoke('look', { dark: theme === 'dark' });
  });

  $effect(() => {
    player.covered = nowOpen;
    if (!player.current) nowOpen = false;
  });
  // 歌单删掉了，别停在空页上
  $effect(() => {
    if (place?.is === 'list' && player.loaded && !list) trail = trail.slice(0, -1);
  });

  onMount(() => {
    player.visit = (to) => {
      nowOpen = false;
      query = '';
      if (to.list !== undefined) enter({ is: 'list', id: to.list });
      else if (to.album !== undefined) enter({ is: 'album', name: to.album });
      else if (to.artist !== undefined) enter({ is: 'artist', name: to.artist });
      else if (to.genre !== undefined) enter({ is: 'genre', name: to.genre });
    };
    player.ask = (what, ids) => (sheet = what === 'tired' ? { is: 'tired', id: ids[0] } : what === 'edit' ? { is: 'edit', ids } : { is: 'rule', ids });
    dark.addEventListener('change', (e) => (systemDark = e.matches));
    // 窗口先藏着，内容画好再显示。藏着的时候 requestAnimationFrame 不会触发，所以不能靠它
    void player.start().finally(() => setTimeout(() => void invoke('ready'), 30));
    void getCurrentWebview().onDragDropEvent(({ payload }) => {
      dropping = payload.type === 'enter' || payload.type === 'over';
      if (payload.type !== 'drop') return;
      const sheets = payload.paths.filter((p) => /\.m3u8?$/i.test(p));
      const rest = payload.paths.filter((p) => !sheets.includes(p));
      sheets.forEach((path) => send({ do: 'listImport', path }));
      if (rest.length) send({ do: 'import', paths: rest });
    });
  });

  function enter(p: Place) {
    returned = false;
    innerSort = null;
    // 又点了现在这一页，不多走一步
    if (JSON.stringify(place) !== JSON.stringify(p)) trail = [...trail, p];
  }
  const goto = (to: Go) => player.visit(to);

  // 封面在格子和专辑页之间来回飞
  let from: DOMRect | null = null;
  function openAlbum(name: string, e: MouseEvent) {
    from = (e.currentTarget as Element).querySelector('.art')!.getBoundingClientRect();
    enter({ is: 'album', name });
  }
  const land = (el: HTMLElement) => {
    if (from) flyFrom(el, from);
    from = null;
  };
  let scrolled = 0;
  let returned = $state(false);
  function leave() {
    const name = album;
    const big = document.querySelector('.big')?.getBoundingClientRect();
    trail = trail.slice(0, -1);
    innerSort = null;
    returned = true;
    if (trail.length || view !== 'albums') return;
    void (async () => {
      const to = scrolled;
      await tick();
      const grid = document.querySelector('.grid-wrap');
      await tick();
      if (grid) grid.scrollTop = to;
      // 滚到原处后，那几排要先画出来，封面才有地方飞
      grid?.dispatchEvent(new Event('scroll'));
      await tick();
      const i = albums.findIndex(([n]) => n === name);
      const art = grid?.querySelector(`[data-n="${i}"] .art`);
      if (art && big) flyFrom(art, big);
    })();
  }

  // 点进去的页里双指往右滑，或按鼠标侧键，返回
  let back = $state(0);
  const goBack: Parameters<typeof pan>[0] = {
    limit: { x: 110 },
    pointer: false,
    move: (_, d) => (back = d > 0 ? d * 0.45 : 0),
    done: (_, way) => {
      back = 0;
      if (way > 0) leave();
    },
  };
  let size = $state(Number(localStorage.getItem('size')) || 148);
  $effect(() => localStorage.setItem('size', String(Math.round(size))));

  // 侧栏可以收成一条窄边；窗口窄了自动收
  const tight = matchMedia('(max-width: 900px)');
  let narrow = $state(tight.matches);
  tight.addEventListener('change', (e) => (narrow = e.matches));
  let folded = $state(localStorage.getItem('folded') === '1');
  $effect(() => localStorage.setItem('folded', folded ? '1' : '0'));
  const slim = $derived(folded || narrow);

  function go(to: View) {
    view = to;
    trail = [];
    returned = false;
  }
  // 找到正在放的那首：收起大图，必要时清掉搜索，滚过去
  async function reveal() {
    if (player.s.radio) return go('radio');
    const s = player.song;
    if (!s) return;
    nowOpen = false;
    if (s.talk) {
      player.openPod(player.kept.find((e) => e.track === s.id)?.show ?? 0);
      return go('podcasts');
    }
    if (!inside.includes(s)) {
      const has = (view === 'songs' || view === 'loved') && filtered.includes(s);
      if (!has) {
        if (query.trim()) query = '';
        go('songs');
      } else trail = [];
    }
    await tick();
    songs?.reveal();
  }
  const playFound = () => {
    const to = view === 'songs' || view === 'loved' ? sorted : [...filtered].sort((a, b) => (hits?.get(a.id) ?? 1e9) - (hits?.get(b.id) ?? 1e9));
    if (to.length) player.play(to);
  };
  const intoList = () => document.querySelector<HTMLElement>('.row:not(.cols)')?.focus();

  function mini(on: boolean) {
    small = on;
    void invoke('mini', { on });
  }

  // 曲库还能按这些排
  let sorting = $state<{ x: number; y: number } | null>(null);
  const SORTS: [By, boolean, Key][] = [['title', false, '歌名'], ['artist', false, '艺人#1'], ['album', false, '专辑#1'], ['added', true, '新加的在前'], ['last', true, '最近听的在前'], ['plays', true, '听得最多的在前'], ['rating', true, '分高的在前'], ['year', true, '年份从新到旧'], ['secs', false, '时长']];
  const sortItems = (now: Sort, set: (s: Sort) => void): Item[] => [
    { label: t('原来的顺序'), icon: now ? 'sort' : 'check', run: () => set(null) },
    'line',
    ...SORTS.map(([by, down, name]): Item => ({ label: t(name), icon: now?.by === by && now.down === down ? 'check' : 'sort', run: () => set({ by, down }) })),
  ];
  function openSort(e: MouseEvent) {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    sorting = sorting ? null : { x: r.left, y: r.bottom + 6 };
  }

  function key(button: string, cmd = button) {
    tap(button);
    send({ do: cmd });
  }
  // 方向键按住不放，越退越快、越进越快
  let held = 0;
  function skim(dir: number, repeat: boolean) {
    held = repeat ? held + 1 : 0;
    send({ do: 'seekBy', by: dir * (held > 16 ? 15 : held > 6 ? 10 : 5) });
  }
  const speed = (by: number) => {
    const to = Math.min(2, Math.max(0.5, Math.round((player.speed + by) * 20) / 20));
    player.setSpeed(to);
    player.say(t('速度 {0}×', to));
  };
  function loop() {
    const { a, b } = player.s;
    if (a === null) send({ do: 'loop', a: player.live, b: null });
    else if (b === null) send({ do: 'loop', a, b: player.live });
    else send({ do: 'loop', a: null, b: null });
    player.say(a === null ? t('起点定好了，再按一下定终点') : b === null ? t('这一段会反复放，再按一下取消') : t('不反复了'));
  }
  const find = () => {
    nowOpen = false;
    if (place) trail = [];
    void tick().then(() => {
      search?.focus();
      search?.select();
    });
  };
  function turn(to: 'about' | 'lyrics') {
    if (!player.current) return;
    if (nowOpen && side === to) nowOpen = false;
    else {
      side = to;
      nowOpen = true;
    }
  }
  const ACT: Record<Action, (e: KeyboardEvent) => void> = {
    play: () => key('play', 'toggle'),
    back: (e) => skim(-1, e.repeat),
    forward: (e) => skim(1, e.repeat),
    previous: () => (tap('previous'), player.step(-1)),
    next: () => (tap('next'), player.step(1)),
    louder: () => player.volumeBy(0.05),
    softer: () => player.volumeBy(-0.05),
    mute: () => key('mute'),
    shuffle: () => key('shuffle'),
    repeat: () => key('repeat'),
    love: () => (tap('love'), player.love()),
    radio: () => player.song && !player.song.talk && send({ do: 'radio', id: player.song.id }),
    loop: () => player.song && loop(),
    slower: () => speed(-0.05),
    faster: () => speed(0.05),
    find,
    findSlash: find,
    reveal: () => void reveal(),
    undo: () => player.undo(),
    add: () => pick(true),
    side: () => (folded = !folded),
    now: () => turn('about'),
    lyrics: () => turn('lyrics'),
    queue: () => (tap('queue'), (panel = panel === 'queue' ? null : 'queue')),
    sound: () => (tap('sound'), (panel = panel === 'sound' ? null : 'sound')),
    mini: () => mini(!small),
    settings: () => (sheet = sheet?.is === 'settings' ? null : { is: 'settings' }),
    help: () => (sheet = sheet?.is === 'help' ? null : { is: 'help' }),
  };
  /** 按住不放时连着生效的 */
  const HOLD: Action[] = ['back', 'forward', 'louder', 'softer'];
  /** 正在打字时也管用的 */
  const TYPING: Action[] = ['find', 'add', 'side', 'reveal', 'settings'];

  // 焦点是用键盘走过来的，还是鼠标点过来的
  let tabbed = false;
  function keys(e: KeyboardEvent) {
    // 拼音还没选字时，按键归输入法管
    if (e.isComposing || e.keyCode === 229) return;
    // 别的系统组合键（Win+方向键、Mac 上的 Control）不归这里管
    if (mac ? e.ctrlKey : e.metaKey) return;
    if (e.key === 'Tab') tabbed = true;
    // 用 Tab 走到按钮上再按空格，是要按这个按钮，不是暂停
    if (e.key === ' ' && tabbed && e.target instanceof HTMLElement && e.target.closest('button, [role="button"], [role="switch"], [role="checkbox"], summary')) return;
    const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLSelectElement;
    if (e.key === 'Escape') {
      if (typing) {
        query = '';
        search?.blur();
      } else if (sheet) sheet = null;
      else if (panel) panel = null;
      else if (nowOpen) nowOpen = false;
      else if (small) mini(false);
      else if (place) leave();
      else if (view === 'podcasts' && player.pod) player.openPod(0);
      return;
    }
    const act = actionOf(chord(e));
    if (!act || (typing && !(TYPING.includes(act) && (e.metaKey || e.ctrlKey)))) return;
    e.preventDefault();
    // 长按只有快进快退和音量连续生效，其余只算一次
    if (e.repeat && !HOLD.includes(act)) return;
    ACT[act](e);
  }
</script>

<svelte:window onkeydown={keys} onpointerdowncapture={() => (tabbed = false)} onmouseup={(e) => { if (e.button === 3) nowOpen ? (nowOpen = false) : place ? leave() : view === 'podcasts' && player.openPod(0); }} oncontextmenu={(e) => e.preventDefault()} />

{#snippet searchBox()}
  <Search bind:query bind:box={search} onplay={playFound} ongo={goto} onlist={intoList} />
{/snippet}

{#snippet songsHead()}
  <div class="head" {...drag}>
    <div class="grow" {...drag}>
      <h1>{view === 'loved' ? t('喜欢') : t('歌曲')}</h1>
      <p>{t('{0} 首', filtered.length)} · {span(seconds(filtered))}</p>
    </div>
    {@render searchBox()}
    <button class="btn icon" class:on={sort} aria-label={t('排序方式')} title={t('排序方式')} onpointerdown={(e) => sorting && e.stopPropagation()} onclick={openSort}><Icon name="sort" /></button>
    {#if view === 'loved' && filtered.length}<button class="btn line" title={t('每隔两首，插一首像它们又没怎么听过的')} onclick={() => send({ do: 'blend', ids: sorted.map((s) => s.id) })}><Icon name="radio" size={16} />{t('穿插新的')}</button>{/if}
    <button class="btn clay" disabled={!filtered.length} onclick={() => player.play(sorted)}>{t('全部播放')}</button>
  </div>
  {#if !filtered.length && !query.trim()}
    <div class="none"><div class="lost"><Cover track={{ cover: null, album: '还没有喜欢的歌', title: '' }} /></div><p>{t('还没有喜欢的歌。点一首歌右边的心，或者在它播放时按 L。')}</p></div>
  {:else if !filtered.length}
    <div class="none"><div class="lost"><Cover track={{ cover: null, album: '空窑' + query, title: '' }} /></div><p>{t('没有找到和“{0}”有关的歌。', query)}</p>{#if player.found?.q === query && player.found.close}<button class="btn line" onclick={() => (query = player.found!.close!)}>{t('是不是想找“{0}”？', player.found.close)}</button>{/if}<button class="btn line" onclick={() => (query = '')}>{t('清空搜索')}</button></div>
  {/if}
{/snippet}

{#snippet albumHead()}
  <div class="head tall" {...drag}>
    <button class="btn icon" aria-label={trail.length > 1 || view !== 'albums' ? t('返回') : t('回到专辑')} onclick={leave}><Icon name="back" /></button>
    <div class="big" {@attach land}><Cover track={inside.find((s) => s.cover) ?? inside[0]} large /></div>
    <div class="grow">
      <h1 class="cut">{unnamed(album ?? '')}</h1>
      <p>{artists(inside)}{inside[0]?.year ? ` · ${inside[0].year}` : ''} · {t('{0} 首', inside.length)} · {span(seconds(inside))}</p>
      <div class="acts"><button class="btn clay" onclick={() => player.play(shownInside)}>{t('播放专辑')}</button><button class="btn line" onclick={() => player.ask('edit', inside.map((s) => s.id))}>{t('改信息')}</button></div>
    </div>
  </div>
{/snippet}

{#snippet placeHead()}
  <div class="head" {...drag}>
    <button class="btn icon" aria-label={t('返回')} onclick={leave}><Icon name="back" /></button>
    <div class="grow" {...drag}>
      <h1 class="cut">{heading}</h1>
      <p>{place?.is === 'mix' ? `${mixNote(place.mix)} · ` : ''}{t('{0} 首', inside.length)}{inside.length ? ` · ${span(seconds(inside))}` : ''}{list?.rule ? ` · ${t('自动更新')}` : ''}</p>
    </div>
    <button class="btn icon" class:on={innerSort} aria-label={t('排序方式')} title={t('排序方式')} onpointerdown={(e) => sorting && e.stopPropagation()} onclick={openSort}><Icon name="sort" /></button>
    {#if list}<button class="btn line" onclick={() => (sheet = { is: 'rule', list })}><Icon name="pen" size={16} />{list.rule ? t('改条件') : t('改名字')}</button>{/if}
    {#if place?.is === 'mix'}<button class="btn line" onclick={() => place?.is === 'mix' && send({ do: 'listMake', name: heading, ids: place.mix.ids, rule: null })}><Icon name="list" size={16} />{t('存成歌单')}</button>{/if}
    <button class="btn clay" disabled={!inside.length} onclick={() => player.play(shownInside)}>{t('全部播放')}</button>
  </div>
  {#if shelf.length}
    <div class="shelf">{#each shelf as s (s.album)}<button class="disc" onclick={(e) => openAlbum(s.album, e)}><span class="art"><Cover track={s} large /></span><span class="cut">{s.album}</span></button>{/each}</div>
  {/if}
  {#if !inside.length}
    <div class="none"><div class="lost"><Cover track={{ cover: null, album: heading, title: '' }} /></div><p>{place?.is === 'dupes' ? t('没有重复的歌。') : list?.rule ? t('现在没有歌满足这些条件。') : t('这里还没有歌。把歌拖到侧栏的歌单上，或右键一首歌选“加到歌单”。')}</p></div>
  {:else if place?.is === 'dupes'}<p class="tip">{t('歌名、艺人一样，长短差不到 4 秒。留哪首你来定，移出曲库不会删文件。')}</p>{/if}
{/snippet}

{#if small}
  <Mini onback={() => mini(false)} />
{:else}
<div class="app" class:slim>
  <SideBar view={place?.is === 'list' ? null : view} here={{ album: album ?? undefined, list: list?.id }} gone={nowOpen && !player.peek} {narrow} bind:folded ongo={go} onedit={(x) => (sheet = { is: 'rule', ...x })} onhelp={() => (sheet = { is: 'help' })} onsettings={() => (sheet = { is: 'settings' })} />

  <main class:gone={nowOpen && !player.peek}>
    {#if !player.loaded}
      <!-- 曲库还没到，先留白 -->
    {:else if view === 'podcasts' && !place}
      {#key player.pod}<div class="fill"><Podcasts /></div>{/key}
    {:else if view === 'radio' && !place}
      <div class="fill"><Radio /></div>
    {:else if !player.tracks.length}
      <div class="empty rise" {...drag}>
        <div class="vase"><Cover track={{ cover: null, album: '陶音的第一只罐', title: '' }} /></div>
        <h1>{t(hello)}</h1>
        <p>{t('把音乐文件或文件夹拖进来，就能开始听。')}</p>
        <div class="two">
          <button class="btn clay" onclick={() => pick(true)}>{t('选择文件夹')}</button>
          <button class="btn line" onclick={() => pick(false)}>{t('选择文件')}</button>
        </div>
      </div>
    {:else if place?.is === 'stats'}
      <div class="fill"><Stats onback={leave} /></div>
    {:else if place && (place.is !== 'album' || inside.length)}
      {#key JSON.stringify(place)}
        <div class="fill back" class:loose={!back} style:transform={back ? `translateX(${back}px)` : null} {@attach pan(goBack)}>
          {#if place.is === 'album'}<TrackList bind:this={songs} tracks={inside} header={albumHead} album />
          {:else}<TrackList bind:this={songs} tracks={shownInside} header={placeHead} {list} sort={innerSort} onsort={(s) => (innerSort = s)} />{/if}
        </div>
      {/key}
    {:else if view === 'discover'}
      <div class="fill"><Discover bind:query bind:search onplay={playFound} ongo={goto} onlist={() => {}} onmix={(mix) => enter({ is: 'mix', mix })} onstats={() => enter({ is: 'stats' })} /></div>
    {:else if view === 'artists'}
      <div class="fill"><Groups tracks={filtered} bind:query bind:search onplay={playFound} ongo={goto} onlist={() => document.querySelector<HTMLElement>('.group')?.focus()} onopen={(by: Split, name) => enter({ is: by, name })} /></div>
    {:else if view === 'albums'}
      <div class="fill grid-wrap" {@attach pinch((k) => (size = Math.max(104, Math.min(280, size * k))))} onscroll={(e) => (scrolled = e.currentTarget.scrollTop)}>
        <div class="head" {...drag}>
          <div class="grow" {...drag}>
            <h1>{t('专辑')}</h1>
            <p>{t('{0} 张', albums.length)}</p>
          </div>
          {@render searchBox()}
        </div>
        <Grid items={albums} key={(a) => a[0]} min={size} gap={[18, 22]} calm={returned}>
          {#snippet tile([name, l]: [string, Track[]], n: number)}
            <button class="album" data-n={n} style:--n={Math.min(n, 18)} onclick={(e) => openAlbum(name, e)}>
              <span class="art"><Cover track={l.find((s) => s.cover) ?? l[0]} large /></span>
              <span class="cut">{unnamed(name)}</span>
              <span class="cut sub">{artists(l)}</span>
            </button>
          {/snippet}
        </Grid>
      </div>
    {:else}
      {#key view}<div class="fill"><TrackList bind:this={songs} tracks={sorted} header={songsHead} {sort} onsort={(s) => (sort = s)} /></div>{/key}
    {/if}
  </main>

  {#if nowOpen && player.current}
    <NowPlaying track={player.current} bind:side onclose={() => (nowOpen = false)} onmini={() => mini(true)} />
  {/if}
  <Queue open={panel === 'queue'} onclose={() => (panel = null)} />
  <Sound open={panel === 'sound'} onclose={() => (panel = null)} />

  <div class="dock" class:wide={nowOpen}>
    {#if player.toast}
      {#key player.toast.id}
        <div class="toast" role="status" in:fly={{ y: 10, duration: 260 }} out:fly={{ y: 6, duration: 160 }}><span class="cut">{player.toast.text}</span>{#if player.toast.undo}<button aria-label={t('撤销')} onclick={() => player.undo()}>{t('撤销')}</button>{/if}</div>
      {/key}
    {/if}
    <PlayerCard open={nowOpen} queueOpen={panel === 'queue'} soundOpen={panel === 'sound'} onopen={() => (nowOpen = !nowOpen)} onqueue={() => (panel = panel === 'queue' ? null : 'queue')} onsound={() => (panel = panel === 'sound' ? null : 'sound')} />
  </div>

  {#if sorting}<Menu title={t('排序方式')} items={place ? sortItems(innerSort, (s) => (innerSort = s)) : sortItems(sort, (s) => (sort = s))} x={sorting.x} y={sorting.y} onclose={() => (sorting = null)} />{/if}
  {#if sheet?.is === 'help'}<Help onclose={() => (sheet = null)} />
  {:else if sheet?.is === 'settings'}<Settings onclose={() => (sheet = null)} onkeys={() => (sheet = { is: 'help' })} ondupes={() => { sheet = null; nowOpen = false; enter({ is: 'dupes' }); }} />
  {:else if sheet?.is === 'tired'}<Tired id={sheet.id} onclose={() => (sheet = null)} />
  {:else if sheet?.is === 'edit'}<Edit ids={sheet?.ids ?? []} onclose={() => (sheet = null)} />
  {:else if sheet?.is === 'rule'}<RuleEdit list={sheet?.list} smart={sheet?.smart} ids={sheet?.ids} onclose={() => (sheet = null)} />{/if}
  {#if dropping}<div class="drop"><p>{t('松手，放进曲库')}</p></div>{/if}
</div>
{/if}

<style>
  .app {
    position: relative;
    display: grid;
    grid-template-columns: var(--nav) minmax(0, 1fr);
    height: 100%;
    --nav: 208px;
    transition: grid-template-columns 0.42s var(--ease);
  }
  .app.slim {
    --nav: var(--rail);
  }
  main {
    position: relative;
    min-width: 0;
    min-height: 0;
  }
  /* 被“正在播放”整个盖住时就不画了，省处理器；往下拉的时候再露出来 */
  .gone {
    visibility: hidden;
    transition: visibility 0s 0.25s;
  }
  .fill {
    height: 100%;
  }
  .back.loose {
    transition: transform 0.45s var(--spring);
  }
  .big {
    flex: none;
    width: 132px;
    height: 132px;
    border-radius: var(--r-tile);
    box-shadow: var(--shadow);
  }
  .none {
    display: grid;
    justify-items: center;
    gap: 14px;
    padding: 60px 8px;
    color: var(--soft);
  }
  .lost {
    width: 88px;
    height: 88px;
    border-radius: var(--r-tile);
    opacity: 0.8;
  }
  .grid-wrap {
    overflow: hidden scroll;
    padding: 0 var(--page) 168px;
  }
  .grid-wrap {
    --side: 8px;
  }
  .album {
    display: block;
    min-width: 0;
    padding: 0;
    border: 0;
    border-radius: 12px;
    background: none;
    text-align: left;
    transition: transform 0.5s var(--spring);
  }
  .album {
    animation: grow 0.5s var(--ease) backwards;
    animation-delay: calc(var(--n) * 22ms);
  }
  @keyframes grow {
    from {
      opacity: 0;
      transform: translateY(10px) scale(0.94);
    }
  }
  .album:global([data-down]) {
    transform: scale(0.965);
    transition-duration: 0.07s;
  }
  .album > span {
    display: block;
  }
  .album .art {
    aspect-ratio: 1;
    margin-bottom: 8px;
    border-radius: var(--r-tile);
    box-shadow: inset 0 0 0 1px var(--line);
    transition: filter 0.25s;
  }
  .album:hover .art {
    filter: brightness(1.04) saturate(1.06);
  }
  .album .sub {
    color: var(--soft);
    font-size: 12.5px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 100%;
    padding: 20px 20px 150px;
    text-align: center;
  }
  .vase {
    width: 104px;
    height: 104px;
    margin-bottom: 24px;
    border-radius: var(--r-tile);
  }
  .empty h1 {
    font-size: 32px;
  }
  .empty p {
    margin: 6px 0 22px;
    color: var(--soft);
  }
  .two {
    display: flex;
    gap: 10px;
  }
  .dock {
    position: absolute;
    inset: auto 0 0 var(--nav);
    z-index: 40;
    padding: 34px 18px 16px;
    background: linear-gradient(transparent, var(--paper) 46%);
    pointer-events: none;
    transition: left 0.42s var(--ease);
  }
  .dock.wide {
    left: 0;
    background: none;
  }
  .toast button {
    flex: none;
    margin: -3px -7px -3px 0;
    padding: 3px 8px;
    border: 0;
    border-radius: 7px;
    background: none;
    color: #eba88c;
    font-weight: 500;
    transition: background-color 0.18s;
  }
  .toast button:hover {
    background: rgb(255 255 255 / 0.09);
  }
  .toast {
    display: flex;
    align-items: center;
    gap: 12px;
    pointer-events: auto;
    position: absolute;
    bottom: calc(100% - 26px);
    left: 50%;
    max-width: calc(100% - 40px);
    padding: 7px 14px;
    border-radius: 11px;
    background: #2b2925;
    color: #f3f0e8;
    font-size: 13px;
    white-space: nowrap;
    translate: -50% 0;
    box-shadow: var(--shadow);
  }
  .drop {
    position: absolute;
    inset: 12px;
    z-index: 70;
    display: grid;
    place-items: center;
    border: 2px dashed var(--clay);
    border-radius: var(--r-card);
    background: var(--paper);
    opacity: 0.92;
    font: 500 26px var(--serif);
    pointer-events: none;
  }
  @media (max-width: 900px) {
    .dock {
      padding-inline: 10px;
    }
  }
  .acts {
    display: flex;
    gap: 8px;
    margin-top: 12px;
  }
  .tip {
    padding: 0 8px 12px;
    color: var(--soft);
    font-size: 13px;
  }
  .shelf {
    display: flex;
    gap: 14px;
    margin: 0 -8px;
    padding: 0 16px 14px;
    overflow: auto hidden;
  }
  .shelf::-webkit-scrollbar {
    height: 0;
  }
  .disc {
    flex: none;
    width: 104px;
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
    transition: transform 0.5s var(--spring);
  }
  .disc:global([data-down]) {
    transform: scale(0.965);
    transition-duration: 0.07s;
  }
  .disc > span {
    display: block;
    font-size: 12.5px;
  }
  .disc .art {
    aspect-ratio: 1;
    margin-bottom: 6px;
    border-radius: var(--r-tile);
  }
</style>
