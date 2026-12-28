// Small spectral path tracer for glass slabs. usage: glass scene size spp out.f32
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>
#include <atomic>
#include <vector>
#include <algorithm>
#include <windows.h>
using namespace std; typedef float F;
struct V{F x,y,z;V operator+(V b)const{return{x+b.x,y+b.y,z+b.z};}V operator-(V b)const{return{x-b.x,y-b.y,z-b.z};}V operator*(F s)const{return{x*s,y*s,z*s};}V operator*(V b)const{return{x*b.x,y*b.y,z*b.z};}};
F dot(V a,V b){return a.x*b.x+a.y*b.y+a.z*b.z;} V norm(V a){return a*(1/sqrtf(dot(a,a)));}
F ss(F a,F b,F x){x=min(1.f,max(0.f,(x-a)/(b-a)));return x*x*(3-2*x);} F mix(F a,F b,F t){return a+(b-a)*t;} V mix(V a,V b,F t){return a+(b-a)*t;}
const int N=1024;const F E=1.25f;
struct Grid{vector<F>d;F at(F x,F y)const{F u=(x+E)/(2*E)*N-.5f,v=(y+E)/(2*E)*N-.5f;F ou=0;F cu=min(max(u,0.f),N-1.01f),cv=min(max(v,0.f),N-1.01f);ou=hypotf(u-cu,v-cv)*2*E/N;int i=cu,j=cv;F a=cu-i,b=cv-j;const F*p=&d[j*N+i];return mix(mix(p[0],p[1],a),mix(p[N],p[N+1],a),b)+ou;}};
struct Obj{int kind;Grid g,dm;F z,h,k,dome;int mat;V c;F r,rough;}; // kind 0 slab 1 ball; mat 0 glass 1 lit
vector<Obj>O; int scene; int var=0; // var 1: glass over the back card too, 2: lilac instead of white, 3: both
Obj slab(const char*f,F z,F h,F k,F dome,int mat,F rough=0){Obj o{0};o.g.d.resize(N*N);FILE*p=fopen(f,"rb");if(!p||fread(o.g.d.data(),4,N*N,p)!=N*N){puts(f);exit(1);}fclose(p);string s=f;s.replace(s.find(".sdf"),4,".dome");o.dm.d.resize(N*N);p=fopen(s.c_str(),"rb");if(!p||fread(o.dm.d.data(),4,N*N,p)!=N*N)exit(1);fclose(p);o.z=z;o.h=h;o.k=k;o.dome=dome;o.mat=mat;o.rough=rough;return o;}
F sdf(const Obj&o,V p){
 if(o.kind==1){V q=p-o.c;return sqrtf(dot(q,q))-o.r;}
 F az=fabsf(p.z-o.z)-o.h-o.dome; if(az>.25f)return az*.95f;
 F b=o.g.at(p.x,p.y);
 F hh=o.h+(o.dome&&b<0?o.dome*o.dm.at(p.x,p.y):0);
 F a=fabsf(p.z-o.z)-hh,k=o.k; F u=max(a+k,0.f),v=max(b+k,0.f);
 return sqrtf(u*u+v*v)-k+min(max(a+k,b+k),0.f);}
F scn(V p,int&id){F m=1e9;for(int i=0;i<(int)O.size();i++){F d=sdf(O[i],p);if(d<m){m=d;id=i;}}return m;}
V nrm(const Obj&o,V p){const F e=.0025f;return norm({sdf(o,{p.x+e,p.y,p.z})-sdf(o,{p.x-e,p.y,p.z}),sdf(o,{p.x,p.y+e,p.z})-sdf(o,{p.x,p.y-e,p.z}),sdf(o,{p.x,p.y,p.z+e})-sdf(o,{p.x,p.y,p.z-e})});}
struct R{unsigned long long s;F operator()(){s^=s<<13;s^=s>>7;s^=s<<17;return (s>>40)*(1.f/16777216);}};
F gs(F x,F m,F a,F b){F t=(x-m)/(x<m?a:b);return expf(-.5f*t*t);}
V cie(F l){F X=1.056f*gs(l,599.8f,37.9f,31)+.362f*gs(l,442,16,26.7f)-.065f*gs(l,501.1f,20.4f,26.2f),Y=.821f*gs(l,568.8f,46.9f,40.5f)+.286f*gs(l,530.9f,16.3f,31.1f),Z=1.217f*gs(l,437,11.8f,36)+.681f*gs(l,459,26,13.8f);
 return{3.2406f*X-1.5372f*Y-.4986f*Z,-.9689f*X+1.8758f*Y+.0415f*Z,.0557f*X-.204f*Y+1.057f*Z};}
// a colour as light of wavelength l: smooth red/green/blue shares
F spec(V c,F l){F b=1-ss(480,505,l),r=ss(570,595,l);return c.x*r+c.z*b+c.y*(1-r)*(1-b);}
F box(V d,V c,V u,V v,F w,F h,F s){F t=dot(d,c);if(t<=0)return 0;F x=fabsf(dot(d,u)/t),y=fabsf(dot(d,v)/t);return (1-ss(w-s,w+s,x))*(1-ss(h-s,h+s,y));}
struct Li{V c,u,v;F w,h,s;V col;};vector<Li>L;
void light(F az,F el,F roll,F w,F h,F s,V col){ // az around y from +z (viewer side), el up
 F a=az*.0174533f,e=el*.0174533f,r=roll*.0174533f;V c{sinf(a)*cosf(e),sinf(e),cosf(a)*cosf(e)};V u=norm({c.z,0,-c.x});V v{c.y*u.z-c.z*u.y,c.z*u.x-c.x*u.z,c.x*u.y-c.y*u.x};
 V U=u*cosf(r)+v*sinf(r),W=v*cosf(r)-u*sinf(r);L.push_back({c,U,W,w,h,s,col});}
F env(V d,F l){V c{.012f,.011f,.018f};c=c+V{.10f,.09f,.16f}*(ss(-.2f,1,d.y)*.5f);for(auto&q:L)c=c+q.col*box(d,q.c,q.u,q.v,q.w,q.h,q.s);return spec(c,l);}
V hue(F t){t-=floorf(t);static V k[]={{.34f,.16f,1.f},{.08f,.42f,1.f},{.10f,.85f,1.f},{.88f,.98f,1.f},{1.f,.62f,.25f},{1.f,.24f,.40f},{.85f,.16f,.95f}};static V q[]={{.34f,.16f,1.f},{.06f,.38f,1.f},{.05f,.74f,1.f},{.46f,.36f,1.f},{1.f,.30f,.62f},{1.f,.48f,.16f},{.85f,.16f,.95f}};const V*u=(var&2)?q:k;F x=t*7;int i=(int)x%7;F f=x-floorf(x);return mix(u[i],u[(i+1)%7],f*f*(3-2*f));}
V lit(const Obj&o,V p,V n){
 if(o.kind==1){V q=(p-o.c)*(1/o.r);F a=q.x*.75f-q.y*.65f; F sw=.12f*sinf(3.1f*q.y+2*q.x);V c=hue(.44f+.40f*(a+sw));F f=1-max(0.f,n.z);return c*(.55f+1.1f*f*f)+V{1,1,1}*(.55f*expf(-6*((q.x+.35f)*(q.x+.35f)+(q.y-.4f)*(q.y-.4f))));}
 if(o.r>0){F a=p.x*.8f+p.y*.35f+.10f*sinf(3*p.y+1.5f*p.x)+.07f*sinf(5*p.x-2*p.y);V c;
  if(o.r==1)c=hue(.0f+.40f*(a+1.05f)); else if(o.r==2)c=mix(mix(V{.30f,.16f,1.f},V{.55f,.36f,1.f},ss(-1,0,a)),V{.10f,.80f,1.f},ss(.1f,1.0f,a)); else c=hue(.10f+.47f*(a+.8f));
  F e=1-max(0.f,n.z);F wh=(var&2)?.25f:1;return c*(.62f+.25f*ss(-.8f,.8f,p.y))+V{1,1,1}*(wh*(.5f*e*max(0.f,n.y)+.10f*ss(.2f,1,p.y)));}
 F t=ss(-.6f,1.f,p.y);return mix(V{.62f,.50f,1.f},V{1.f,1.f,1.f},t)*(.75f+.35f*t);}
F disp=1;
F trace(V p,V d,F l,R&r,bool&hit){
 F w=1;F n0=1.47f+disp*.075f*((550.f*550)/(l*l)-1)*1.35f;bool in=false;hit=false;int id=0;
 for(int b=0;b<14;b++){
  F t=0;int i=0;bool h=false;
  for(int s=0;s<220;s++){V q=p+d*t;F e=scn(q,i);if(in)e=-e;if(e<.0006f&&t>0.004f){h=true;break;}t+=max(e*.85f,.0009f);if(!in&&(q.z*d.z>1.6f||fabsf(q.x)>2.2f||fabsf(q.y)>2.2f))break;}
  if(!h)return in?0:w*env(d,l);
  hit=true;p=p+d*t;const Obj&o=O[i];V n=nrm(o,p);
  if(o.rough>0){n=norm(n+V{r()-.5f,r()-.5f,r()-.5f}*(2*o.rough));}
  F c=-dot(d,n);if(in){n=n*-1.f;c=-c;} if(c<=0){c=1e-3f;}
  F eta=in?n0:1/n0,k=1-eta*eta*(1-c*c),Fr=1;F ct=0;if(k>0){ct=sqrtf(k);F a=(eta*c-ct)/(eta*c+ct),q=(c-eta*ct)/(c+eta*ct);Fr=.5f*(a*a+q*q);}
  if(in){static const V ab{.10f,.13f,.03f};w*=expf(-t*(spec(ab,l)*1.6f+.55f));}
  if(o.mat==1){ if(r()<Fr){d=norm(d+n*(2*c));p=p+n*.004f;continue;} return w*spec(lit(o,p,n),l);}
  if(r()<Fr){d=norm(d+n*(2*c));p=p+n*.004f;}
  else{d=norm(d*eta+n*(eta*c-ct));p=p-n*.004f;in=!in;}
 }
 return 0;}
int main(int c,char**v){SetPriorityClass(GetCurrentProcess(),BELOW_NORMAL_PRIORITY_CLASS);
 scene=v[1][0];if(c>5)var=atoi(v[5]);int S=atoi(v[2]),spp=atoi(v[3]);
 // lights: viewer side for the shine, behind for the coloured edges
 light(-36,50,-12,.62f,.20f,.10f,{3.6f,3.6f,4}); light(48,-46,-14,.5f,.08f,.05f,{1.2f,1.0f,2.0f});
 light(180-44,26,0,.12f,.9f,.07f,{2.6f,2.6f,2.8f}); light(180+48,-14,8,.10f,.9f,.06f,{2.6f,2.4f,3.0f});
 light(180,60,0,1.1f,.12f,.07f,{3.2f,3.2f,3.4f}); light(180,-58,0,1.1f,.10f,.06f,{2.2f,1.8f,3.2f});
 auto ad=[&](Obj o,F pal=0){o.r=pal;O.push_back(o);};
 if(scene=='A'){if(var&1)ad(slab("A_over.sdf",-.25f,.045f,.085f,.03f,0));ad(slab("A_back.sdf",-.42f,.04f,.07f,.03f,1),1);ad(slab("A_front.sdf",.14f,.10f,.17f,.08f,0,.035f));}
 if(scene=='B'){ad(slab("B_back.sdf",-.62f,.04f,.07f,.03f,0));ad(slab("B_sails.sdf",-.26f,.045f,.05f,.03f,1),3);ad(slab("B_front.sdf",.24f,.10f,.17f,.08f,0,.035f));}
 if(scene=='C'){ad(slab("A_back.sdf",-.86f,.05f,.08f,.03f,0));Obj o{1};o.mat=1;o.c={.0f,.13f,-.1f};o.r=.58f;O.push_back(o);ad(slab("C_front.sdf",.72f,.10f,.17f,.08f,0,.03f));}
 if(scene=='D'){ad(slab("A_back.sdf",-.42f,.04f,.07f,.03f,1),2);ad(slab("A_front.sdf",.14f,.10f,.17f,.08f,0,.035f));ad(slab("D_mark.sdf",.42f,.03f,.03f,.02f,1));}
 vector<F>img(S*S*4);atomic<int>row{0};vector<thread>T;V W{0,0,0};for(int i=0;i<3000;i++)W=W+cie(400+.1f*i);W=W*(1/3000.f);
 int nt=max(1u,thread::hardware_concurrency()-3);
 for(int k=0;k<nt;k++)T.emplace_back([&]{int y;while((y=row++)<S)for(int x=0;x<S;x++){R r{(unsigned long long)(y*S+x+1)*0x9E3779B97F4A7C15ull|1};for(int i=0;i<4;i++)r();V a{0,0,0};F al=0;F o=r();
  for(int s=0;s<spp;s++){F l=400+300*fmodf((s+r())/spp+o,1.f);V p{(x+r()-S*.5f)/S*2.3f,(S*.5f-y-r())/S*2.3f,1.5f};bool h;F e=trace(p,{0,0,-1},l,r,h);if(h){al+=1;a=a+cie(l)*min(e,4.f);}}
  F*q=&img[(y*S+x)*4];q[0]=a.x/spp/W.x;q[1]=a.y/spp/W.y;q[2]=a.z/spp/W.z;q[3]=al/spp;}});
 for(auto&t:T)t.join();FILE*f=fopen(v[4],"wb");fwrite(img.data(),4,img.size(),f);fclose(f);}
