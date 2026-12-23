<script lang="ts">
  // 盖在中间的一张纸：设置、快捷键、歌曲信息都用它
  import { fade } from 'svelte/transition';
  import { t } from '../lib/lang.svelte';
  import { still } from '../lib/player.svelte';
  import Icon from './Icon.svelte';

  let { title, wide = false, onclose, children, foot, tabs }: { title: string; wide?: boolean; onclose: () => void; children: import('svelte').Snippet; foot?: import('svelte').Snippet; /** 标题右边的分页 */ tabs?: import('svelte').Snippet } = $props();
  const mount = (el: HTMLElement) => {
    const before = document.activeElement as HTMLElement | null;
    if (!el.contains(document.activeElement)) el.focus();
    return () => before?.focus?.();
  };
  function keys(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      // 正在录快捷键、正在选字时，Esc 归它们管
      if (e.isComposing || e.keyCode === 229 || e.defaultPrevented) return;
      e.stopPropagation();
      onclose();
    } else if (e.key === 'Tab') {
      const all = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('button, input, select, textarea, [tabindex="0"]')].filter((x) => !(x as HTMLButtonElement).disabled && x.offsetParent);
      const i = all.indexOf(document.activeElement as HTMLElement);
      if (e.shiftKey ? i <= 0 : i === all.length - 1) {
        e.preventDefault();
        all[e.shiftKey ? all.length - 1 : 0]?.focus();
      }
      e.stopPropagation();
    } else if (!e.metaKey && !e.ctrlKey) e.stopPropagation();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="back" transition:fade={{ duration: still() ? 0 : 160 }}>
  <button class="veil" aria-label={t('关闭{0}', title)} tabindex="-1" onclick={onclose}></button>
  <div class="sheet slab" class:wide role="dialog" aria-modal="true" aria-label={title} tabindex="-1" onkeydown={keys} {@attach mount}>
    <header><h2>{title}</h2>{#if tabs}<div class="tabs">{@render tabs()}</div>{/if}<button class="btn icon" aria-label={t('关闭')} onclick={onclose}><Icon name="close" /></button></header>
    <div class="in">{@render children()}</div>
    {#if foot}<footer>{@render foot()}</footer>{/if}
  </div>
</div>

<style>
  .back {
    position: absolute;
    inset: 0;
    z-index: 65;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    place-items: center;
    padding: 20px;
  }
  .veil {
    position: absolute;
    inset: 0;
    border: 0;
    background: rgb(30 24 18 / 0.28);
  }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    width: min(100%, 480px);
    max-height: 100%;
    padding: 18px 0 0;
    --slab: var(--slab-card);
    border-radius: var(--r-card);
    background: var(--card);
    box-shadow: var(--shadow);
    outline: 0;
    animation: up 0.45s var(--spring);
  }
  .wide {
    width: min(100%, 620px);
  }
  @keyframes up {
    from {
      transform: translateY(16px) scale(0.97);
    }
  }
  header {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    padding: 0 14px 6px 22px;
  }
  h2 {
    font-size: 20px;
  }
  .in {
    flex: 1;
    min-height: 0;
    position: relative;
    overflow: auto;
    padding: 0 22px 22px;
  }
  .tabs {
    margin: 0 10px 0 auto;
    transform: scale(0.94);
    transform-origin: right;
  }
  footer {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 22px 18px;
    border-top: 1px solid var(--line);
  }
</style>
