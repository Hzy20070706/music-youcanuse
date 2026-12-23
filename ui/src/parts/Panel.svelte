<script lang="ts">
  // 右边滑出来的面板：播放队列和声音都用它
  let { open, label, drop, children }: { open: boolean; label: string; drop?: string; children: import('svelte').Snippet } = $props();
</script>

<aside class="slab" class:open aria-label={label} inert={!open} data-drop={drop}>{@render children()}</aside>

<style>
  aside {
    position: absolute;
    inset: 10px 10px 148px auto;
    z-index: 30;
    display: flex;
    flex-direction: column;
    width: 310px;
    --slab: var(--slab-panel);
    border-radius: var(--r-panel);
    background: var(--card);
    box-shadow: var(--shadow);
    opacity: 0;
    transform: translateX(36px) scale(0.98);
    transform-origin: 100% 100%;
    visibility: hidden;
    transition:
      transform 0.24s var(--ease),
      opacity 0.18s,
      visibility 0s 0.24s;
  }
  aside.open {
    opacity: 1;
    transform: none;
    visibility: visible;
    transition:
      transform 0.55s var(--spring),
      opacity 0.18s;
  }
</style>
