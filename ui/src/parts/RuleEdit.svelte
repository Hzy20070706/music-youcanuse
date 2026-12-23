<script lang="ts">
  // 新建歌单、改名字，和智能歌单的条件
  import Icon from './Icon.svelte';
  import Sheet from './Sheet.svelte';
  import Choice from './Choice.svelte';
  import { t, type Key } from '../lib/lang.svelte';
  import { player, send, whole, type List, type Rule, type Test } from '../lib/player.svelte';

  let { list, smart = false, ids = [], onclose }: { /** 改这份；没有就是新建 */ list?: List; smart?: boolean; /** 新建后先放进去的歌 */ ids?: number[]; onclose: () => void } = $props();
  // svelte-ignore state_referenced_locally
  const auto = smart || !!list?.rule;
  // svelte-ignore state_referenced_locally
  let name = $state(list?.name ?? '');
  // svelte-ignore state_referenced_locally
  let folder = $state(list?.folder ?? '');
  // svelte-ignore state_referenced_locally
  let rule = $state<Rule>(list?.rule ? structuredClone($state.snapshot(list.rule)) : { all: true, tests: [{ field: 'plays', op: 'more', value: '3' }], limit: 50, sort: '-last' });

  type Kind = 'text' | 'number' | 'when' | 'yes';
  const FIELDS: [string, Key, Kind, string?][] = [
    ['artist', '艺人#1', 'text'], ['title', '歌名', 'text'], ['album', '专辑#1', 'text'], ['genre', '流派', 'text'], ['year', '年份', 'number'],
    ['plays', '听过几次', 'number'], ['skips', '切掉几次', 'number'], ['rating', '几颗星', 'number'], ['loved', '喜欢', 'yes'], ['last', '上次听', 'when'], ['added', '加进来', 'when'],
    ['bpm', '每分钟几拍', 'number'], ['secs', '几分钟长', 'number'], ['format', '格式', 'text'], ['path', '文件位置', 'text'],
  ];
  const OPS: Record<Kind, [string, Key][]> = {
    text: [['has', '里面有'], ['not', '里面没有'], ['is', '正好是']],
    number: [['more', '多于'], ['less', '少于'], ['is', '正好是']],
    when: [['within', '最近几天内'], ['before', '几天以前']],
    yes: [['is', '是']],
  };
  const SORTS: [string, Key][] = [['', '曲库顺序'], ['-last', '最近听的在前'], ['last', '最久没听的在前'], ['-plays', '听得最多的在前'], ['-added', '新加的在前'], ['-rating', '分高的在前'], ['artist', '按艺人'], ['title', '按歌名'], ['bpm', '从慢到快'], ['-year', '新歌在前'], ['random', '每天换一次顺序']];
  const kind = (x: Test) => FIELDS.find(([f]) => f === x.field)?.[2] ?? 'text';
  function field(x: Test, to: string) {
    x.field = to;
    const k = kind(x);
    if (!OPS[k].some(([o]) => o === x.op)) x.op = OPS[k][0][0];
    x.value = k === 'yes' ? 'yes' : k === 'when' ? '30' : k === 'number' ? '3' : '';
  }
  const folders = $derived([...new Set(player.lists.map((l) => l.folder).filter(Boolean))]);
  function save() {
    const own = { ...$state.snapshot(rule), limit: whole(rule.limit) };
    const title = name.trim() || (auto ? t('智能歌单') : t('新歌单'));
    if (list) {
      send({ do: 'listName', id: list.id, name: title, folder });
      if (auto) send({ do: 'listRule', id: list.id, rule: own });
    } else send({ do: 'listMake', name: title, ids, rule: auto ? own : null });
    onclose();
  }
  const focus = (el: HTMLInputElement) => { el.focus(); el.select(); };
  const id = $props.id();
</script>

<Sheet title={list ? (auto ? t('改智能歌单') : t('改歌单')) : auto ? t('新建智能歌单') : t('新建歌单')} wide={auto} {onclose}>
  <div class="names">
    <label><span>{t('名字')}</span><input class="text" bind:value={name} placeholder={auto ? t('智能歌单') : t('新歌单')} onkeydown={(e) => e.key === 'Enter' && !e.isComposing && e.keyCode !== 229 && save()} {@attach focus} /></label>
    {#if list}<label><span>{t('放在哪个文件夹里')}</span><input class="text" bind:value={folder} list="{id}-f" placeholder={t('不放文件夹')} /><datalist id="{id}-f">{#each folders as f}<option value={f}></option>{/each}</datalist></label>{/if}
  </div>
  {#if ids.length}<p class="dim">{t('建好后放进 {0} 首', ids.length)}</p>{/if}
  {#if auto}
    <div class="which"><Choice label={t('条件怎么算')} value={rule.all ? 'all' : 'any'} options={[['all', t('全部满足')], ['any', t('满足一条就行')]]} onchange={(v) => (rule.all = v === 'all')} /></div>
    {#each rule.tests as x, i}
      <div class="test">
        <select aria-label={t('看什么')} value={x.field} onchange={(e) => field(x, e.currentTarget.value)}>{#each FIELDS as [f, n]}<option value={f}>{t(n)}</option>{/each}</select>
        {#if kind(x) === 'yes'}
          <select aria-label={t('是不是')} bind:value={x.value}><option value="yes">{t('是')}</option><option value="no">{t('不是')}</option></select>
        {:else}
          <select aria-label={t('怎么比')} bind:value={x.op}>{#each OPS[kind(x)] as [o, n]}<option value={o}>{t(n)}</option>{/each}</select>
          <input class="text" aria-label={t('比什么')} bind:value={x.value} inputmode={kind(x) === 'text' ? undefined : 'numeric'} />
        {/if}
        <button class="btn icon" aria-label={t('去掉这条')} onclick={() => rule.tests.splice(i, 1)}><Icon name="close" size={15} /></button>
      </div>
    {/each}
    <button class="btn" onclick={() => rule.tests.push({ field: 'artist', op: 'has', value: '' })}><Icon name="file" size={15} />{t('加一条')}</button>
    <div class="names">
      <label><span>{t('怎么排')}</span><select bind:value={rule.sort}>{#each SORTS as [s, n]}<option value={s}>{t(n)}</option>{/each}</select></label>
      <label><span>{t('最多几首，0 是不限')}</span><input class="text" type="number" min="0" bind:value={rule.limit} /></label>
    </div>
    <p class="dim">{t('曲库和收听记录一变，这份歌单自己跟着变。')}</p>
  {/if}
  {#snippet foot()}
    <button class="btn" onclick={onclose}>{t('取消')}</button>
    <button class="btn clay" onclick={save}>{t('存好')}</button>
  {/snippet}
</Sheet>

<style>
  .names {
    display: grid;
    grid-auto-columns: 1fr;
    grid-auto-flow: column;
    gap: 14px;
    padding: 6px 0;
  }
  label span {
    display: block;
    padding-bottom: 3px;
    color: var(--soft);
    font-size: 12px;
  }
  .which {
    padding: 10px 0 8px;
  }
  .test {
    display: flex;
    gap: 8px;
    padding-bottom: 8px;
  }
  .test > * {
    flex: 1;
    min-width: 0;
  }
  .test > .btn {
    flex: none;
  }
  .dim {
    padding-top: 8px;
    color: var(--soft);
    font-size: 12.5px;
  }
</style>
