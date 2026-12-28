# lens.png (1024), lens-96/32.png, lens.ico: 48 and up from the traced picture, 40 and down drawn on whole pixels
import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from look import load
from scipy.ndimage import distance_transform_edt as edt
A=load('A.f32'); x0,y0,x1,y1=A.getbbox(); w=x1-x0+8; cy=(y0+y1)//2; cx=(x0+x1)//2
A=A.crop((cx-w//2,cy-w//2,cx-w//2+w,cy-w//2+w)); P=A.convert('RGBa')
D=None
def big(s):
    # at 48-96 the glass edge is thinner than a pixel: darken it just enough to stay a line
    global D; ring={48:.95,64:.8,96:.45}.get(s,0); p=P
    if ring:
        q=np.array(A); D=edt(np.pad(q[...,3]>127,1))[1:-1,1:-1] if D is None else D
        t=np.clip((D*s/q.shape[0]-ring)/.12,0,1)[...,None]; q[...,:3]=(q[...,:3]*(.34+.66*t)).astype('u1'); p=Image.fromarray(q).convert('RGBa')
    return p.resize((s,s),Image.LANCZOS).convert('RGBA')
# clean colour fields taken from the picture itself: back card and front glass
rgb=np.array(A)[...,:3].astype('f4'); W=rgb.shape[0]
def field(xa,xb,ya,yb,s,box):
    im=Image.fromarray(rgb[int(ya*W):int(yb*W),int(xa*W):int(xb*W)].astype('u1')).filter(ImageFilter.GaussianBlur(14))
    f=Image.new('RGB',(s,s)); f.paste(im.resize((box[2]-box[0],box[3]-box[1]),Image.LANCZOS),box[:2]); return f
K=16
def small(s):
    m={16:0,20:1,24:1,32:1,40:2}[s]; l,r=m,s-m; h=round((r-l)*.81); t=(s-h)//2; b=t+h
    tab=max(2,round(h*.14)); ft=t+round(h*.36); R=max(1.6,s*.095); S=s*K
    def mask(draw):
        i=Image.new('L',(S,S),0); draw(ImageDraw.Draw(i)); return i.resize((s,s),Image.BOX)
    def inner(draw,by):   # the same shape, by so many pixels smaller
        i=Image.new('L',(S+2,S+2),0); j=Image.new('L',(S,S),0); draw(ImageDraw.Draw(j)); i.paste(j,(1,1))
        a=((edt(np.array(i)>127)>by*K)*255).astype('u1')[1:-1,1:-1]; return Image.fromarray(a).resize((s,s),Image.BOX)
    k=lambda *v:[q*K for q in v]
    def back(d):
        tx=l+(r-l)*.36
        d.rounded_rectangle(k(l,t+tab,r,b-1),R*K,fill=255); d.rounded_rectangle(k(l,t,tx,b-3),R*K*.8,fill=255)
        d.polygon(k(tx-R*.5,t+.25,tx,t+.35,tx+tab*.9,t+tab+.2,tx-R*.5,t+tab+.2),fill=255)
    fr=lambda d:d.rounded_rectangle(k(l,ft,r,b),R*K*1.25,fill=255)
    fi=lambda d:d.rounded_rectangle(k(l+1,ft+1,r-1,b-1),(R*1.25-1)*K,fill=255)
    o=Image.new('RGBA',(s,s),(0,0,0,0))
    def put(im,ma): 
        x=im.convert('RGBA'); x.putalpha(ma); o.alpha_composite(x)
    B=field(.06,.94,.235,.35,s,(l,t,r,ft+round(R*1.5)+1)); B=Image.fromarray((np.array(B)*.95).astype("u1")); put(Image.fromarray((np.array(B)*.36).astype('u1')),mask(back)); put(B,inner(back,.8 if s<24 else 1))
    F=field(.07,.93,.42,.84,s,(l,ft,r,b)); f=np.array(F).astype('f4')
    g=f.mean(2,keepdims=True); f=np.clip(g+(f-g)*1.25,0,255)          # a little fuller, as the eye sees it large
    F=Image.fromarray(f.astype('u1')); rim=Image.fromarray((f*.42).astype('u1'))
    put(rim,mask(fr)); put(F,mask(fi))
    hl=Image.new('L',(S,S),0); ImageDraw.Draw(hl).rounded_rectangle(k(l+R+.4,ft+1,r-R-.4,ft+2),K*.4,fill=120)
    put(Image.new('RGB',(s,s),(255,255,255)),hl.resize((s,s),Image.BOX)); return o
sizes=[16,20,24,32,40,48,64,96,128,256]; ims={s:small(s) if s<=40 else big(s) for s in sizes}
ims[256].save('lens.ico',sizes=[(s,s) for s in sizes],append_images=[ims[s] for s in sizes[:-1]])
big(1024).save('lens.png'); big(96).save('lens-96.png'); ims[32].save('lens-32.png')
# check sheet read back from the finished .ico
ic=Image.open('lens.ico'); O=Image.new('RGB',(1500,860),(10,10,13)); d=ImageDraw.Draw(O); d.rectangle((0,430,1500,860),fill=(255,255,255))
for j in (0,430):
    x=20
    for s in sizes[::-1][:6]:
        ic.size=(s,s); m=ic.copy().convert('RGBA'); O.paste(m,(x,j+20+(256-s)//2),m); x+=s+14
    x=20
    for s in sizes[:5]:
        ic.size=(s,s); m=ic.copy().convert('RGBA'); assert m.size==(s,s)
        O.paste(m,(x,j+300),m); z=m.resize((s*4,s*4),Image.NEAREST); O.paste(z,(x+s+8,j+270),z)
        x+=s*5+24
    x=800
    for s in (16,20,24,32):   # plain shrinking, to compare
        m=big(s).resize((s*4,s*4),Image.NEAREST); O.paste(m,(x,j+270 if s<33 else j),m); x+=s*4+12
O.save('check.png'); print(sorted(Image.open('lens.ico').info['sizes']))

# outline against white: strongest contrast within the first pixels from the top, per column
lin=lambda c:np.where(c<=.04045,c/12.92,((c+.055)/1.055)**2.4)
for s in sizes:
    ic.size=(s,s); a=np.array(ic.convert('RGBA')).astype('f4')/255; L=(lin(a[...,:3]*a[...,3:]+1-a[...,3:])*[.2126,.7152,.0722]).sum(2); C=1.05/(L+.05); v=[]
    for c in range(int(s*.12),int(s*.88)):
        e=int(np.argmax(a[:,c,3]>.3)); v.append(C[e:e+max(2,round(s*.03)),c].max())
    print(s,'weakest %.1f'%min(v))
