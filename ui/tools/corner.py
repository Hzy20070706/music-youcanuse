"""算连续曲率圆角的曲线，生成 src/corner.css。运行：python3 tools/corner.py
r 是圆角大小，xi 是直边提前开始弯的程度（0 是普通圆角，1 最顺）。"""
import math
from pathlib import Path


def corner(r, xi):
    turn = math.radians(90 * (1 - xi))
    lean = math.radians(45 * xi)
    p = (1 + xi) * r
    arc = math.sin(turn / 2) * r * math.sqrt(2)
    c = r * math.tan((math.pi / 2 - turn) / 4) * math.cos(lean)
    d = c * math.tan(lean)
    b = (p - arc - c - d) / 3
    s, e = (p - 3 * b - c, d), (d, p - 3 * b - c)
    k = 4 / 3 * math.tan(turn / 4) * r
    h = (s[0] - k * math.cos(lean), s[1] + k * math.sin(lean))
    # 每个点是（离角的横向距离，离角的纵向距离）；每段是（控制点，控制点，终点）
    return p, [((p - 2 * b, 0), (p - 3 * b, 0), s), (h, h[::-1], e), ((0, p - 3 * b), (0, p - 2 * b), (0, p))]


def shape(r, xi, near, far):
    p, parts = corner(r, xi)
    turns = [
        lambda u, v: f"{far(u)} {near(v)}",
        lambda u, v: f"{far(v)} {far(u)}",
        lambda u, v: f"{near(u)} {far(v)}",
        lambda u, v: f"{near(v)} {near(u)}",
    ]
    out = [f"from {near(p)} 0"]
    for at in turns:
        out.append(f"line to {at(p, 0)}")
        out += [f"curve to {at(*e)} with {at(*a)} / {at(*b)}" for a, b, e in parts]
    return f"shape({', '.join(out)}, close)"


zero = lambda v: abs(v) < 1e-9
tile = shape(0.21, 0.7, lambda v: "0" if zero(v) else f"{v * 100:.2f}%", lambda v: "100%" if zero(v) else f"{100 - v * 100:.2f}%")


def slab(r, card, line):
    """九宫格用的一张小图：四角是弯好的角，中间拉伸。描边画在里面 1px。"""
    size, xi = 100, 0.6

    def path(r, inset):
        far = size - inset
        box = shape(r, xi, lambda v: f"{inset + v:.2f}", lambda v: f"{far - v:.2f}")
        out = []
        for part in box[6:-8].split(", "):
            w = part.replace("from ", "M").split()
            if part.startswith("from"):
                out.append(f"M{inset + (1 + xi) * r:.2f} {inset}")
            elif w[0] == "line":
                out.append(f"L{w[2]} {w[3]}")
            else:
                out.append(f"C{w[5]} {w[6]} {w[8]} {w[9]} {w[2]} {w[3]}")
        return "".join(out) + "Z"

    svg = (
        f"<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}'>"
        f"<path d='{path(r, 0)}' fill='{card}'/><path d='{path(r, 0)}{path(r - 1, 1)}' fill='{line}' fill-opacity='.1' fill-rule='evenodd'/></svg>"
    )
    return "url(\"data:image/svg+xml," + svg.replace("#", "%23").replace("<", "%3C").replace(">", "%3E") + "\")"


light, dark = ("#fffefb", "#141413"), ("#2b2925", "#faf9f5")
sizes = {"card": 24, "panel": 20, "menu": 14}
each = lambda look: "\n".join(f"  --slab-{n}: {slab(r, *look)};" for n, r in sizes.items())
css = f"""/* 连续曲率的圆角：直边先慢慢弯，再进入圆弧，没有“直线接圆”的那道硬折。
   这个文件由 tools/corner.py 生成，不要手改 */
:root {{
  --tile: {tile};
{each(light)}
}}
:root[data-theme='dark'] {{
{each(dark)}
}}
/* 方封面：圆角按边长的比例走，大小都是同一条曲线 */
@supports (clip-path: shape(from 0 0, line to 1px 1px)) {{
  .tile {{
    clip-path: var(--tile);
  }}
}}
/* 卡片：纸面和描边是一张九宫格图，四角不拉伸；阴影照旧由 box-shadow 画 */
.slab {{
  background: none !important;
  border: 0 solid transparent;
  border-image: var(--slab) 40 fill / 40px stretch;
}}
.slab.small {{
  border-image: var(--slab) 25 fill / 25px stretch;
}}
"""
(Path(__file__).parent.parent / "src/corner.css").write_text(css, encoding="utf-8")
