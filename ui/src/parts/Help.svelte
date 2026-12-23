<script lang="ts">
  // 快捷键和手势。点一个按键就能改成自己顺手的
  import Sheet from './Sheet.svelte';
  import { ACTIONS, actionOf, chord, keyOf, shown, type Action } from '../lib/keys';
  import { t, type Key } from '../lib/lang.svelte';
  import { player } from '../lib/player.svelte';

  let { onclose }: { onclose: () => void } = $props();
  const GROUPS: [Key, Action[]][] = [
    ['播放', ['play', 'back', 'forward', 'previous', 'next', 'louder', 'softer', 'mute', 'shuffle', 'repeat', 'love', 'radio', 'loop', 'slower', 'faster']],
    ['查找和窗口', ['find', 'findSlash', 'reveal', 'undo', 'add', 'side', 'now', 'lyrics', 'queue', 'sound', 'mini', 'settings', 'help']],
  ];
  const HANDS: [Key, Key][] = [
    ['在播放条上左右滑', '切歌'],
    ['在播放条上往上滑', '展开正在播放，往下滑收起'],
    ['拖动队列里的歌', '换顺序，向左滑移出'],
    ['把歌拖到播放条', '排到下一首'],
    ['把歌拖到侧栏的歌单', '加进歌单'],
    ['拖滑块时按住 Shift', '慢慢微调'],
    ['按住 Shift 或 Ctrl 点', '一次选好几首'],
  ];
  const name = Object.fromEntries(ACTIONS.map(([a, n]) => [a, n])) as Record<Action, Key>;
  let asking = $state<Action | null>(null);
  let taken = $state<Action | null>(null);

  function press(e: KeyboardEvent) {
    if (!asking || ['Shift', 'Control', 'Alt', 'Meta'].includes(e.key)) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') return void (asking = null);
    if (e.key === 'Tab' || e.key === 'Enter') return;
    const c = chord(e);
    const owner = actionOf(c);
    if (owner && owner !== asking) return void (taken = owner);
    const keys = { ...player.prefs.keys, [asking]: c };
    if (c === ACTIONS.find(([a]) => a === asking)![2]) delete keys[asking];
    player.set({ keys });
    asking = taken = null;
  }
  const changed = $derived(Object.keys(player.prefs.keys).length > 0);
</script>

<svelte:window onkeydowncapture={press} />

<Sheet title={t('快捷键和手势')} {onclose}>
  <p class="dim">{taken ? t('这个键已经是“{0}”了，换一个', t(name[taken])) : asking ? t('按下新的键，Esc 是算了') : t('点一个键就能改。')}{#if changed && !asking}<button class="btn" onclick={() => player.set({ keys: {} })}>{t('全部还原')}</button>{/if}</p>
  {#each GROUPS as [group, list]}
    <h3>{t(group)}</h3>
    <dl>{#each list as a}<dt><button class="key mono" class:ask={asking === a} aria-label={t('更改“{0}”的按键', t(name[a]))} onclick={() => { asking = asking === a ? null : a; taken = null; }}>{asking === a ? '…' : shown(keyOf(a), t('空格'))}</button></dt><dd>{t(name[a])}</dd>{/each}<dt class="mono fixed">Esc</dt><dd>{t('收起、返回')}</dd></dl>
  {/each}
  <h3>{t('手势')}</h3>
  <dl class="hands">{#each HANDS as [k, what]}<dt>{t(k)}</dt><dd>{t(what)}</dd>{/each}</dl>
</Sheet>

<style>
  h3 {
    margin: 12px 0 5px;
    color: var(--clay-text);
    font-size: 12.5px;
    font-weight: 500;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    align-items: center;
    gap: 3px 18px;
  }
  .hands {
    align-items: start;
    gap: 5px 18px;
  }
  dt {
    min-width: 116px;
    color: var(--soft);
    font-size: 12.5px;
  }
  .hands dt {
    max-width: 210px;
  }
  dd {
    margin: 0;
  }
  .key {
    min-width: 30px;
    padding: 2px 9px;
    border: 0;
    border-radius: 7px;
    background: var(--sunk);
    color: var(--ink);
    font-size: 12px;
    transition: scale 0.4s var(--spring);
  }
  .fixed {
    padding-left: 9px;
    font-size: 12px;
  }
  .key:hover {
    background: var(--press);
  }
  .key:global([data-down]) {
    scale: 0.92;
  }
  .key.ask {
    background: var(--clay);
    color: #fffdf8;
  }
  .dim {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 34px;
    color: var(--soft);
    font-size: 13px;
  }
</style>
