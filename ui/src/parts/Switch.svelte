<script lang="ts">
  let { on, label, disabled = false, onchange }: { on: boolean; label: string; disabled?: boolean; onchange: (on: boolean) => void } = $props();
</script>

<button class="switch" class:on role="switch" aria-checked={on} aria-label={label} {disabled} onclick={() => onchange(!on)}><i></i></button>

<style>
  .switch {
    position: relative;
    flex: none;
    width: 38px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: 11px;
    background: var(--press);
    box-shadow: inset 0 0 0 1px var(--line);
    transition: background-color 0.25s var(--ease);
  }
  /* 能按到的地方比看到的大一圈 */
  .switch::before {
    position: absolute;
    inset: -5px -4px;
    content: '';
  }
  .switch:disabled {
    opacity: 0.4;
  }
  .on {
    background: var(--clay);
  }
  i {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fffefb;
    box-shadow: 0 1px 3px rgb(60 40 25 / 0.3);
    transition:
      transform 0.45s var(--spring),
      scale 0.3s var(--spring);
  }
  .on i {
    transform: translateX(16px);
  }
  .switch:global([data-down]) i {
    scale: 1.18 0.92;
  }
</style>
