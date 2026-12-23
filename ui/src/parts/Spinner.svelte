<script lang="ts">
  // 六个字形硬切，两头各多停一拍：一颗泥点慢慢转成一张唱片
  let { live = true }: { live?: boolean } = $props();
</script>

<span class="box" aria-hidden="true"><span class:live>·<br />∘<br />○<br />◎<br />◉<br />●</span></span>

<style>
  .box {
    display: inline-block;
    width: 1.3em;
    height: 1.4em;
    overflow: hidden;
    vertical-align: -0.32em;
    text-align: center;
    color: var(--clay);
    font-family: var(--glyph);
    line-height: 1.4;
  }
  .box > span {
    display: block;
    transform: translateY(-5.6em);
  }
  .live {
    animation: turn 1.44s step-end infinite;
  }
  @keyframes turn {
    0% { transform: translateY(0); }
    16.6% { transform: translateY(-1.4em); }
    25% { transform: translateY(-2.8em); }
    33.3% { transform: translateY(-4.2em); }
    41.6% { transform: translateY(-5.6em); }
    50% { transform: translateY(-7em); }
    66.6% { transform: translateY(-5.6em); }
    75% { transform: translateY(-4.2em); }
    83.3% { transform: translateY(-2.8em); }
    91.6% { transform: translateY(-1.4em); }
  }
</style>
