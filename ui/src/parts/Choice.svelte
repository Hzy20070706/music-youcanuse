<script lang="ts" generics="T extends string | number">
  // 几选一，选中的那格底色会滑过去
  let { value, label, options, onchange }: { value: T; label: string; options: [T, string][]; onchange: (v: T) => void } = $props();
  const at = $derived(options.findIndex(([v]) => v === value));
  let box: HTMLElement;
  let spot = $state<{ x: number; w: number } | null>(null);
  $effect(() => {
    void options;
    const el = at < 0 ? null : (box.children[at + 1] as HTMLElement | undefined);
    spot = el ? { x: el.offsetLeft, w: el.offsetWidth } : null;
  });
  function key(e: KeyboardEvent) {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (!by) return;
    e.preventDefault();
    e.stopPropagation();
    const n = (at + by + options.length) % options.length;
    onchange(options[n][0]);
    (box.children[n + 1] as HTMLElement).focus();
  }
</script>

<div class="choice" role="radiogroup" aria-label={label} tabindex="-1" bind:this={box} onkeydown={key}>
  <i style:width="{spot?.w ?? 0}px" style:transform="translateX({spot?.x ?? 0}px)"></i>
  {#each options as [v, name] (v)}
    <button role="radio" aria-checked={v === value} tabindex={v === value || (at < 0 && v === options[0][0]) ? 0 : -1} onclick={() => onchange(v)}>{name}</button>
  {/each}
</div>

<style>
  .choice {
    position: relative;
    display: inline-flex;
    padding: 2px;
    border-radius: 10px;
    background: var(--sunk);
  }
  i {
    position: absolute;
    top: 2px;
    left: 0;
    bottom: 2px;
    border-radius: 8px;
    background: var(--lift);
    box-shadow: 0 1px 4px rgb(60 40 25 / 0.14);
    transition:
      transform 0.45s var(--spring),
      width 0.3s var(--ease);
  }
  button {
    position: relative;
    height: 26px;
    padding: 0 11px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--soft);
    font-size: 13px;
    white-space: nowrap;
    transition: color 0.2s;
  }
  button[aria-checked='true'] {
    color: var(--ink);
    font-weight: 500;
  }
</style>
