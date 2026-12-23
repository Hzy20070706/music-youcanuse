// 画圆环的两支笔。优先用显卡（WebGL）：线条是一条细长的三角带，边缘自己羽化，不用处理器描边；
// 没有 WebGL，或显卡中途罢工，就换成普通画布，样子一样，只是费电些。
export type Ring = { r: Float32Array; width: number; alpha: number };
export type Pen = { most: number; draw: (rings: Ring[], size: number, clay: string) => void; lost?: (f: () => void) => void; end: () => void };

const VERTEX = `attribute vec4 a;attribute float o;varying vec2 e;varying float v;
void main(){gl_Position=vec4(a.xy,0.,1.);e=a.zw;v=o;}`;
// e.x 是离线中心多远，e.y 是线的半宽加半个像素
const PIXEL = `precision mediump float;varying vec2 e;varying float v;uniform vec3 c;
void main(){float t=clamp(e.y-abs(e.x),0.,1.)*v;gl_FragColor=vec4(c*t,t);}`;

export function glPen(canvas: HTMLCanvasElement, count: number, steps: number): Pen | null {
  const g = canvas.getContext('webgl', { antialias: false, depth: false, stencil: false, powerPreference: 'low-power' });
  if (!g) return null;
  const p = g.createProgram();
  for (const [type, code] of [[g.VERTEX_SHADER, VERTEX], [g.FRAGMENT_SHADER, PIXEL]] as const) {
    const s = g.createShader(type)!;
    g.shaderSource(s, code);
    g.compileShader(s);
    g.attachShader(p, s);
  }
  g.linkProgram(p);
  if (!g.getProgramParameter(p, g.LINK_STATUS)) return null;
  g.useProgram(p);
  const data = new Float32Array(count * ((steps + 1) * 2 + 2) * 5);
  g.bindBuffer(g.ARRAY_BUFFER, g.createBuffer());
  g.bufferData(g.ARRAY_BUFFER, data.byteLength, g.DYNAMIC_DRAW);
  for (const [name, n, at] of [['a', 4, 0], ['o', 1, 16]] as const) {
    const where = g.getAttribLocation(p, name);
    g.enableVertexAttribArray(where);
    g.vertexAttribPointer(where, n, g.FLOAT, false, 20, at);
  }
  g.enable(g.BLEND);
  g.blendFunc(g.ONE, g.ONE_MINUS_SRC_ALPHA);
  const color = g.getUniformLocation(p, 'c');
  const turn = (Math.PI * 2) / steps;
  const cos = Float32Array.from({ length: steps }, (_, i) => Math.cos(i * turn));
  const sin = Float32Array.from({ length: steps }, (_, i) => Math.sin(i * turn));

  return {
    most: 2,
    draw(rings, size, clay) {
      const mid = size / 2;
      let q = 0;
      rings.forEach(({ r, width, alpha }, i) => {
        const half = width / 2 + 0.5;
        const put = (n: number, side: number) => {
          const at = n % steps;
          const here = r[at];
          const slope = (r[(at + 1) % steps] - r[(at + steps - 1) % steps]) / (2 * turn);
          const k = (side * (half + 0.5)) / Math.hypot(here, slope);
          data[q++] = (here * cos[at] + (cos[at] * here + sin[at] * slope) * k) / mid;
          data[q++] = -(here * sin[at] + (sin[at] * here - cos[at] * slope) * k) / mid;
          data[q++] = side * (half + 0.5);
          data[q++] = half;
          data[q++] = alpha;
        };
        // 首尾多放一个点，把所有圈连成一条带子，一次画完
        if (i) put(0, -1);
        for (let n = 0; n <= steps; n++) {
          put(n, -1);
          put(n, 1);
        }
        put(steps, 1);
      });
      const [red, green, blue] = clay.match(/[\d.]+/g)!.map(Number);
      g.uniform3f(color, red / 255, green / 255, blue / 255);
      g.viewport(0, 0, size, size);
      g.clear(g.COLOR_BUFFER_BIT);
      g.bufferSubData(g.ARRAY_BUFFER, 0, data.subarray(0, q));
      g.drawArrays(g.TRIANGLE_STRIP, 0, q / 5);
    },
    lost: (f) => canvas.addEventListener('webglcontextlost', f, { once: true }),
    end: () => g.getExtension('WEBGL_lose_context')?.loseContext(),
  };
}

export function softPen(canvas: HTMLCanvasElement, _: number, steps: number): Pen {
  const g = canvas.getContext('2d')!;
  return {
    most: 1.5,
    draw(rings, size, clay) {
      const mid = size / 2;
      g.clearRect(0, 0, size, size);
      g.strokeStyle = clay;
      for (const { r, width, alpha } of rings) {
        g.globalAlpha = alpha;
        g.lineWidth = width;
        g.beginPath();
        for (let n = 0; n < steps; n++) {
          const a = (n / steps) * Math.PI * 2;
          g.lineTo(mid + r[n] * Math.cos(a), mid + r[n] * Math.sin(a));
        }
        g.closePath();
        g.stroke();
      }
    },
    end: () => {},
  };
}
