<script lang="ts">
  // 拉坯留下的指纹：从方封面一圈圈长成圆，每一圈听一段频率
  import { untrack } from 'svelte';
  import { player, still } from '../lib/player.svelte';
  import { glPen, softPen, type Ring } from '../lib/rings';

  // 显卡不肯画时换成普通画布重来
  let soft = $state(false);
  const RINGS = 13;
  const STEPS = 84;
  const angles = Array.from({ length: STEPS }, (_, i) => {
    const a = (i / STEPS) * Math.PI * 2;
    return { a, c: Math.cos(a), s: Math.sin(a) };
  });
  // 封面右下角那段弯的形状（和 corner.css 里的 --tile 是同一条曲线），换成“往这个角度走多远碰到边”
  const bend = [
    [0.143, 0.5, 0.2805, 0.5, 0.3492, 0.5, 0.3997, 0.4691],
    [0.3997, 0.4691, 0.428, 0.4517, 0.4517, 0.428, 0.4691, 0.3997],
    [0.4691, 0.3997, 0.5, 0.3492, 0.5, 0.2805, 0.5, 0.143],
  ].flatMap(([a, b, c, d, e, f, g, h]) =>
    Array.from({ length: 24 }, (_, i) => {
      const t = i / 24;
      const [p, q, r, s] = [(1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t ** 3];
      const [x, y] = [p * a + q * c + r * e + s * g, p * b + q * d + r * f + s * h];
      return { a: Math.atan2(y, x), r: Math.hypot(x, y) };
    }),
  );
  const edge = (c: number, s: number) => {
    const [x, y] = [Math.abs(c), Math.abs(s)];
    const a = Math.atan2(y, x);
    if (a > bend[0].a || a < bend[bend.length - 1].a) return 0.5 / Math.max(x, y);
    return bend.reduce((m, p) => (Math.abs(p.a - a) < Math.abs(m.a - a) ? p : m)).r;
  };
  // 每一圈的底形不变，先算好，每帧只算起伏。最里面一圈贴着封面的弯，越往外越圆
  const shapes = Array.from({ length: RINGS }, (_, i) => {
    const k = i / (RINGS - 1);
    const round = Math.sqrt(k);
    return angles.map(({ c, s }) => edge(c, s) * (1.09 + 0.12 * k) * (1 - round) + (0.7 + 0.24 * k) * round);
  });

  const start = (canvas: HTMLCanvasElement) => {
    const gl = soft ? null : glPen(canvas, RINGS, STEPS);
    if (!gl && !soft) return void (soft = true);
    const pen = gl ?? softPen(canvas, RINGS, STEPS);
    pen.lost?.(() => (soft = true));
    const rings: Ring[] = shapes.map(() => ({ r: new Float32Array(STEPS), width: 1, alpha: 0 }));
    let bands: number[] = Array(32).fill(0);
    let time = 0;
    let size = 0;
    let clay = '';
    // 打开时一圈圈从封面里长出来；按下播放时一道波从里往外走，暂停时从外往里收
    let open = still() ? 1 : 0;
    let wave0 = -9;
    let ripple = 0;
    let raf = 0;
    const run = (ms: number, step: (t: number) => void) => {
      cancelAnimationFrame(raf);
      open = Math.max(open, 0);
      const began = performance.now();
      const tick = (now: number) => {
        const t = Math.min(1, (now - began) / ms);
        step(t);
        draw();
        if (t < 1) raf = requestAnimationFrame(tick);
      };
      raf = requestAnimationFrame(tick);
    };

    const draw = () => {
      if (!size) return;
      const mid = size / 2;
      for (let i = 0; i < RINGS; i++) {
        const k = i / (RINGS - 1);
        const level = (bands[Math.floor(k * 24)] ?? 0) / 255;
        const wave = mid * (0.004 + level * 0.032);
        // 每一圈晚一点点出发，冲过一点再落回来
        const t = Math.min(1, Math.max(0, open * 1.7 - k * 0.7));
        const grown = 1 - Math.cos(t * Math.PI * 1.5) * Math.exp(-4.5 * t) * (1 - t);
        const scale = (0.86 - 0.24 * k) * (1 - grown) + grown + ripple * 0.045 * Math.exp(-(((i - wave0) / 1.7) ** 2));
        const ring = rings[i];
        ring.alpha = Math.min(1, t * 2.5) * (0.62 - 0.46 * k) * (0.6 + 0.4 * level);
        ring.width = (size / 420) * (1 + level * 1.5);
        for (let n = 0; n < STEPS; n++) {
          const { a } = angles[n];
          ring.r[n] = mid * scale * shapes[i][n] + wave * (Math.sin(3 * a + time + i * 0.5) + 0.6 * Math.sin(5 * a - time * 0.7 + i * 0.9));
        }
      }
      pen.draw(rings, size, clay);
    };
    const paint = () => {
      clay = getComputedStyle(canvas).color;
      draw();
    };
    const resize = new ResizeObserver(() => {
      size = canvas.width = canvas.height = Math.round(canvas.clientWidth * Math.min(pen.most, devicePixelRatio));
      paint();
    });
    resize.observe(canvas);
    if (!open) run(900, (t) => (open = t));
    // 播放、暂停的那一下
    let was = player.s.playing;
    const beat = $effect.root(() => {
      $effect(() => {
        const on = player.s.playing;
        if (on === was || still()) return;
        was = on;
        run(620, (t) => {
          open = 1;
          const at = on ? t : 1 - t;
          wave0 = at * (RINGS + 4) - 2;
          ripple = (on ? 1 : -0.8) * Math.sin(Math.PI * t);
        });
      });
    });
    const theme = new MutationObserver(paint);
    theme.observe(document.documentElement, { attributeFilter: ['data-theme'] });
    let rested = still();
    const off = player.onFrame((b) => {
      if (still()) {
        if (rested) return;
        rested = true;
        bands = Array(32).fill(0);
        return draw();
      }
      rested = false;
      bands = b;
      time += document.hasFocus() ? 0.028 : 0.084;
      draw();
    });
    return () => {
      off();
      beat();
      cancelAnimationFrame(raf);
      resize.disconnect();
      theme.disconnect();
      pen.end();
    };
  };
</script>

{#key soft}<canvas {@attach (el) => untrack(() => start(el))} data-pen={soft ? 'soft' : 'gl'} aria-hidden="true"></canvas>{/key}

<style>
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    color: var(--clay);
  }
</style>
