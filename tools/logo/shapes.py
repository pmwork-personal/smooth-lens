# 2D outlines -> smooth signed distance grids for the renderer
import numpy as np, sys
from PIL import Image, ImageDraw
from scipy.ndimage import distance_transform_edt as edt, gaussian_filter
N=1024; S=2; E=1.25
def raster(polys):
    im=Image.new('L',(N*S,N*S),0); d=ImageDraw.Draw(im)
    for p in polys: d.polygon([((x+E)/(2*E)*N*S,(E-y)/(2*E)*N*S) for x,y in p],fill=255)
    return np.array(im)>127
px=2*E/(N*S)
def sd(m): return (edt(~m)-edt(m))*px
def rnd(m,r):            # round the corners, outer and inner
    m=sd(m)<-r; m=sd(m)<r
    m=sd(m)<r*.6; return sd(m)<-r*.6
def bez(a,b,c,n=60):
    t=np.linspace(0,1,n)[:,None]; a,b,c=map(np.array,(a,b,c))
    return [tuple(q) for q in (1-t)**2*a+2*t*(1-t)*b+t*t*c]
def save(name,m,r):
    d=gaussian_filter(sd(rnd(m,r)),3)
    d=d.reshape(N,S,N,S).mean((1,3))[::-1]
    d.astype('f4').tofile(name+'.sdf')
    g=gaussian_filter((d<0).astype('f4'),.13/(2*E)*N); g=np.clip((g-.45)/.55,0,1); g=g*g*(3-2*g)
    g.astype('f4').tofile(name+'.dome')
def folder(l,r,b,t,tab,tx):
    return [(l,b),(l,tab),(tx,tab),(tx+.17,t),(r,t),(r,b)]
def sails(cx,base,top,w,gap=.035):
    # main behind the mast, staysail and jib ahead of it: a cutter
    H=top-base
    main=bez((cx-gap,top),(cx-w*.62,base+H*.52),(cx-w*.92,base))+[(cx-gap,base)]
    stay=[(cx+gap,base+H*.70)]+bez((cx+gap,base+H*.70),(cx+w*.20,base+H*.30),(cx+w*.42,base))+[(cx+gap,base)]
    jib=[(cx+gap,top-.02)]+[(cx+w*.98,base)]+bez((cx+w*.42+2.2*gap,base),(cx+w*.27,base+H*.38),(cx+gap,base+H*.86))
    return main,stay,jib
save('A_back',raster([folder(-.96,.96,-.70,.56,.78,-.26)]),.11)
save('A_front',raster([[(-1,-.82),(-1,.26),(1,.26),(1,-.82)]]),.19)
save('B_back',raster([folder(-.95,.95,-.70,.24,.48,-.42)]),.10)
hull=bez((-1,.02),(0,-.12),(1,.02))+[(1,-.5)]+bez((1,-.5),(.97,-.94),(.56,-.94))+bez((-.56,-.94),(-.97,-.94),(-1,-.5))
save('B_front',raster([hull]),.13)
save('B_sails',raster(sails(-.0,-.56,1.06,.80,.030)),.04)
save('C_front',raster([[(-1,-.82),(-1,.10),(1,.10),(1,-.82)]]),.19)
save('D_mark',raster(sails(-.03,-.60,.10,.42,.022)),.018)
save('A_over',raster([folder(-1,1,-.74,.60,.82,-.245)]),.13)
