// 对歌能做的事：各处的右键菜单都从这里来
import type { Item } from '../parts/Menu.svelte';
import { invoke } from '@tauri-apps/api/core';
import { month, t } from './lang.svelte';
import { away as put, choose, player, send, type List, type Mix, type Track } from './player.svelte';

export const unnamed = (album: string) => album || t('未归入专辑');
export const someone = (artist: string) => artist || t('未知艺人');

export function mixName(m: Mix) {
  if (m.kind === 'around') return t('围着《{0}》', player.byId.get(m.seed)?.title ?? '');
  if (m.kind === 'capsule') return t('{0}的你在听这些', month(m.seed));
  if (m.kind === 'teens') return t('十几岁时的歌');
  if (m.kind === 'day') return t('{0} 年前的这几天', m.seed);
  return t(({ calm: '安静一会儿', lively: '来点劲', forgot: '好久没听', fresh: '还没听过' } as const)[m.kind]);
}
export function mixNote(m: Mix) {
  if (m.kind === 'capsule') return m.note ? t('“{0}”', m.note) : t('那个月常听的 {0} 首', m.ids.length);
  const names = [...new Set(m.ids.map((i) => player.byId.get(i)?.artist).filter(Boolean))].slice(0, 3);
  return names.length ? names.join(t('、')) : t('{0} 首', m.ids.length);
}

export function queueUp(ids: number[], next: boolean) {
  send(ids.length === 1 ? { do: next ? 'playNext' : 'enqueue', id: ids[0] } : { do: 'queueAll', ids, next });
  player.say(next ? t('排在下一首了') : t('加到队列末尾了'));
}
export function remove(ids: number[]) {
  send(ids.length === 1 ? { do: 'removeTrack', id: ids[0] } : { do: 'removeTracks', ids });
  player.say(ids.length === 1 ? t('已移出曲库，文件还在原处') : t('已把 {0} 首移出曲库，文件还在原处', ids.length), true);
}
export function putIn(list: List, ids: number[]) {
  send({ do: 'listPut', id: list.id, ids });
}
export function snooze(ids: number[], days: number) {
  send({ do: 'snooze', ids, days });
  player.guessAgain();
  player.say(days === 0 ? t('又可以推荐和随机到了') : days < 0 ? t('以后不推荐，随机也会跳过') : t('30 天内不推荐，随机也会跳过'));
}
/** 转成 FLAC 或 WAV，放进选好的文件夹；原文件不动 */
async function convert(ids: number[], flac: boolean) {
  const dir = await choose('into');
  if (!dir) return;
  send({ do: 'convert', ids, flac, dir });
  player.say(t('正在转 {0} 首，好了会说一声', ids.length));
}
/** 每个星级 */
export const stars = (n: number) => '★'.repeat(n) + '☆'.repeat(5 - n);

/** 一首或好几首歌的右键菜单。`list` 是正开着的歌单 */
export function songMenu(tracks: Track[], list?: List): Item[] {
  const ids = tracks.map((x) => x.id);
  const one = tracks.length === 1 ? tracks[0] : null;
  if (one?.talk) {
    const e = player.kept.find((k) => k.track === one.id);
    return [
      { label: t('下一首播放'), icon: 'playNext', run: () => queueUp(ids, true) },
      { label: t('加到队列末尾'), icon: 'queue', run: () => queueUp(ids, false) },
      ...(e ? [{ label: e.done ? t('标成没听过') : t('标成听过了'), icon: 'check' as const, run: () => send({ do: 'podDone', ids: [e.id], on: !e.done }) }] : []),
      { label: t('文件在哪'), icon: 'folder', run: () => void invoke('show', { path: one.path }) },
    ];
  }
  const loved = tracks.every((x) => x.loved);
  const away = tracks.some(put);
  const mine = player.lists.filter((l) => !l.rule);
  const out: Item[] = [
    { label: t('下一首播放'), icon: 'playNext', run: () => queueUp(ids, true) },
    { label: t('加到队列末尾'), icon: 'queue', run: () => queueUp(ids, false) },
    {
      label: t('加到歌单'),
      icon: 'list',
      sub: [{ label: t('新建歌单…'), run: () => player.ask('list', ids) }, ...mine.map((l) => ({ label: l.name, note: l.folder || undefined, run: () => putIn(l, ids) }))],
    },
  ];
  if (one) {
    out.push({ label: t('放相似的歌'), icon: 'radio', run: () => send({ do: 'radio', id: one.id }) });
    const now = player.song;
    if (now && now.id !== one.id) out.push({ label: t('一路接到这首'), icon: 'path', run: () => send({ do: 'path', from: now.id, to: one.id }) });
    out.push({
      label: t('去看看'),
      icon: 'look',
      sub: [
        { label: t('这张专辑'), note: unnamed(one.album), run: () => player.visit({ album: one.album }) },
        ...(one.artist ? [{ label: t('这位艺人'), note: one.artist, run: () => player.visit({ artist: one.artist }) }] : []),
        ...(one.genre ? [{ label: t('这个流派'), note: one.genre, run: () => player.visit({ genre: one.genre }) }] : []),
        { label: t('文件在哪'), note: one.path.split(/[\\/]/).pop(), run: () => void invoke('show', { path: one.path }) },
      ],
    });
  }
  out.push('line');
  out.push({ label: loved ? t('不再喜欢') : t('喜欢'), icon: loved ? 'hearted' : 'heart', run: () => tracks.forEach((x) => x.loved === loved && player.love(x)) });
  out.push({
    label: t('打分'),
    icon: 'star',
    note: one?.rating ? '★'.repeat(one.rating) : undefined,
    sub: [5, 4, 3, 2, 1, 0].map((n) => ({ label: n ? stars(n) : t('不打分'), run: () => send({ do: 'rate', ids, to: n }) })),
  });
  if (one && !away) out.push({ label: t('听腻了…'), icon: 'later', run: () => player.ask('tired', ids) });
  out.push({
    label: t('先别放'),
    icon: 'away',
    sub: away ? [{ label: t('恢复'), run: () => snooze(ids, 0) }] : [{ label: t('30 天'), run: () => snooze(ids, 30) }, { label: t('一直'), run: () => snooze(ids, -1) }],
  });
  out.push({
    label: t('转成别的格式'),
    icon: 'into',
    sub: [
      { label: 'FLAC', note: t('不损音质，小一些'), run: () => void convert(ids, true) },
      { label: 'WAV', note: t('不损音质，最通用'), run: () => void convert(ids, false) },
    ],
  });
  out.push({ label: t('歌曲信息'), icon: 'info', run: () => player.ask('edit', ids) });
  out.push('line');
  if (list && !list.rule)
    out.push({
      label: t('移出歌单'),
      icon: 'close',
      run: () => {
        send({ do: 'listTake', id: list.id, ids });
        player.say(t('从“{0}”里移出了 {1} 首', list.name, ids.length), true);
      },
    });
  out.push({ label: t('移出曲库'), icon: 'remove', run: () => remove(ids) });
  return out;
}

/** 对一份歌单能做的事 */
export function listItems(l: List, onedit: (what: { list: List }) => void): Item[] {
  return [
    { label: t('播放'), icon: 'songs', run: () => player.play(l.ids.flatMap((i) => player.byId.get(i) ?? [])) },
    { label: l.rule ? t('改条件和名字') : t('改名字和文件夹'), icon: 'pen', run: () => onedit({ list: l }) },
    { label: t('导出 M3U'), icon: 'out', run: () => void invoke('export', { ids: l.ids, name: l.name }) },
    'line',
    {
      label: t('删掉歌单'),
      icon: 'remove',
      run: () => {
        send({ do: 'listDrop', id: l.id });
        player.say(t('删掉了歌单“{0}”，歌都还在', l.name), true);
      },
    },
  ];
}
