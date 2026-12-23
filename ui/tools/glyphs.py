# 自己画的小字体：频谱方块和转圈字形，三个系统上宽度一致
import math
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
W=602; UP,DN=800,-200
def rect(p,x0,y0,x1,y1): p.moveTo((x0,y0));p.lineTo((x0,y1));p.lineTo((x1,y1));p.lineTo((x1,y0));p.closePath()
def circ(p,r,cw=True,cx=W//2,cy=300):
    k=8; pts=[]
    R=r/math.cos(math.pi/k)
    on=[(cx+r*math.cos(2*math.pi*i/k),cy+r*math.sin(2*math.pi*i/k)) for i in range(k)]
    off=[(cx+R*math.cos(2*math.pi*(i+.5)/k),cy+R*math.sin(2*math.pi*(i+.5)/k)) for i in range(k)]
    seq=[(on[i],off[i]) for i in range(k)]
    f=lambda q:(round(q[0]),round(q[1]))
    if cw:
        p.moveTo(f(on[0]))
        for i in range(k-1,-1,-1): p.qCurveTo(f(off[i]),f(on[i]))
    else:
        p.moveTo(f(on[0]))
        for i in range(k): p.qCurveTo(f(off[i]),f(on[(i+1)%k]))
    p.closePath()
g={};cmap={0x20:'space',0xA0:'space'}
def add(n,u,fn):
    p=TTGlyphPen(None); fn(p); g[n]=p.glyph(); 
    if u: cmap[u]=n
add('.notdef',None,lambda p:None); add('space',None,lambda p:None)
for i in range(1,9): add(f'b{i}',0x2580+i,lambda p,i=i:rect(p,0,DN,W,DN+round(1000*i/8)+(10 if i==8 else 0)))
def ring(R,t): return lambda p:(circ(p,R),circ(p,R-t,False))
add('dot',0xB7,lambda p:circ(p,58)); add('small',0x2218,ring(120,48)); add('ring',0x25CB,ring(215,50))
add('bull',0x25CE,lambda p:(circ(p,235),circ(p,185,False),circ(p,112),circ(p,66,False))); add('fish',0x25C9,lambda p:(circ(p,235),circ(p,185,False),circ(p,125))); add('disc',0x25CF,lambda p:circ(p,235))
fb=FontBuilder(1000,isTTF=True); order=list(g); fb.setupGlyphOrder(order); fb.setupCharacterMap(cmap); fb.setupGlyf(g)
fb.setupHorizontalMetrics({n:(W,0 if not hasattr(g[n],'xMin') else g[n].xMin) for n in order}); fb.setupHorizontalHeader(ascent=UP,descent=DN)
fb.setupNameTable({'familyName':'Taoyin Glyphs','styleName':'Regular'}); fb.setupOS2(sTypoAscender=UP,sTypoDescender=DN,sTypoLineGap=0,usWinAscent=UP+10,usWinDescent=-DN); fb.setupPost(isFixedPitch=1)
import sys; fb.save(sys.argv[1])
