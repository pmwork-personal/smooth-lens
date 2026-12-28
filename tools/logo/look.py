import numpy as np, sys
from PIL import Image
def load(f):
    a=np.fromfile(f,'f4');s=int((len(a)//4)**.5);a=a.reshape(s,s,4)
    al=np.clip(a[...,3:],0,1);c=np.maximum(a[...,:3],0)/np.maximum(al,1e-3)
    c=c*1.15;c=np.where(c<.6,c,.6+.4*(1-np.exp(-(c-.6)/.4)))   # soft shoulder
    c=np.where(c<=.0031308,c*12.92,1.055*c**(1/2.4)-.055)
    return Image.fromarray((np.concatenate([c,al],2)*255+.5).astype('u1'),'RGBA')
if __name__=='__main__':
    ims=[load(f) for f in sys.argv[2:]];s=ims[0].width
    o=Image.new('RGB',(s*len(ims),s),(16,16,20))
    for i,m in enumerate(ims): o.paste(m,(s*i,0),m)
    o.save(sys.argv[1])
