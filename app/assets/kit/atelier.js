// Prototype: light-traced scenes that settle, then stop.
const VS=`#version 300 es
in vec2 a;void main(){gl_Position=vec4(a,0,1);}`;
const LIB=`#version 300 es
precision highp float;precision highp int;layout(location=0)out vec4 o;layout(location=1)out vec4 oa;layout(location=2)out vec4 on;uniform sampler2D H,H1,H2,W;uniform vec2 R,M,O;uniform float P,Z,N;uniform vec3 G,A,B,C,K;
#define S(a,b,x) smoothstep(a,b,x)
uint sd;float rnd(){sd=sd*747796405u+2891336453u;uint w=((sd>>((sd>>28u)+4u))^sd)*277803737u;return float((w>>22u)^w)/4294967296.;}
mat2 r2(float a){float s=sin(a),c=cos(a);return mat2(c,-s,s,c);}
float sm(float a,float b,float k){float h=max(k-abs(a-b),0.)/k;return min(a,b)-h*h*k*.25;}
float hs(vec2 p){vec3 q=fract(vec3(p.xyx)*.1031);q+=dot(q,q.yzx+33.33);return fract((q.x+q.y)*q.z);}
float h3(vec3 p){p=fract(p*.1031);p+=dot(p,p.zyx+31.32);return fract((p.x+p.y)*p.z);}
float n3(vec3 p){vec3 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(mix(h3(i),h3(i+vec3(1,0,0)),f.x),mix(h3(i+vec3(0,1,0)),h3(i+vec3(1,1,0)),f.x),f.y),mix(mix(h3(i+vec3(0,0,1)),h3(i+vec3(1,0,1)),f.x),mix(h3(i+vec3(0,1,1)),h3(i+vec3(1,1,1)),f.x),f.y),f.z);}
float fb(vec3 p){return n3(p)*.5+n3(p*2.1+7.)*.27+n3(p*4.3+3.)*.15+n3(p*8.7)*.08;}
float cyl(vec3 p,float r,float h,float e){vec2 d=vec2(length(p.xz)-r,abs(p.y)-h)+e;return min(max(d.x,d.y),0.)+length(max(d,0.))-e;}
float box(vec3 p,vec3 b,float r){vec3 q=abs(p)-b+r;return length(max(q,0.))+min(max(q.x,max(q.y,q.z)),0.)-r;}
float cap(vec3 p,vec3 a,vec3 b,float r){vec3 u=p-a,v=b-a;return length(u-v*clamp(dot(u,v)/dot(v,v),0.,1.))-r;}
float ell(vec3 p,vec3 s){float k=length(p/s);return k*(k-1.)/length(p/(s*s));}
uniform vec2 WA;float tx(vec2 p){vec2 u=vec2(p.x/WA.x+.5,.5-p.y/WA.y);vec2 q=clamp(u,.002,.998);return texture(W,q).r+length((u-q)*WA);}
vec3 tw(vec2 p){return texture(W,clamp(vec2(p.x/WA.x+.5,.5-p.y/WA.y),.002,.998)).rgb;}
float ti(vec2 p){ivec2 z=textureSize(W,0);return texelFetch(W,clamp(ivec2(vec2(p.x/WA.x+.5,.5-p.y/WA.y)*vec2(z)),ivec2(0),z-1),0).b;}
vec2 U(vec2 a,vec2 b){return a.x<b.x?a:b;}
struct Mt{vec3 c;float gl,ro,bump,fr;};
`;
const END=`
vec3 nor(vec3 p,float e){vec2 k=vec2(1,-1);return normalize(k.xyy*map(p+k.xyy*e).x+k.yyx*map(p+k.yyx*e).x+k.yxy*map(p+k.yxy*e).x+k.xxx*map(p+k.xxx*e).x);}
bool go(vec3 ro,vec3 d,float far,int st,out float t,out float id){t=.004;for(int i=0;i<st;i++){vec2 h=map(ro+d*t);if(h.x<.0006*(1.+t)){id=h.y;return true;}t+=h.x*PACE;if(t>far)return false;}return false;}
vec3 dirc(vec3 n){float a=6.2832*rnd(),u=2.*rnd()-1.;return normalize(n+vec3(sqrt(1.-u*u)*vec2(cos(a),sin(a)),u)*.999);}
vec3 lin(vec3 c){return pow(c,vec3(2.2));}
vec3 sky(vec3 d,bool sp){float u=.5+.5*d.y;vec3 c=mix(lin(G)*.7,vec3(.92,.96,1.),u)*SKY;if(sp){float b=S(.80,.9,dot(d,normalize(vec3(-.6,.7,.5))));float w=S(.0,.05,.28-abs(d.x-.75))*S(-.2,.1,d.y)*S(0.,.2,d.z);c+=b*2.6+w*.9;}return c;}
void main(){
 ivec2 px=ivec2(gl_FragCoord.xy);sd=uint(px.x)*1973u+uint(px.y)*9277u+uint(N)*26699u|1u;
 vec3 sum=vec3(0),alb=vec3(0),nrm=vec3(0);float cov=0.,dep=0.;
 for(int s=0;s<SPP;s++){
 vec2 j=vec2(rnd(),rnd())-.5;vec2 u=(2.*(gl_FragCoord.xy+j)-R)/min(R.x,R.y)-O;
 vec3 ro=EYE,ta=AIM;ro-=ta;ro.xz=r2(M.x*.12)*ro.xz;ro+=ta;ro.y+=M.y*.15;
 vec3 f=normalize(ta-ro),r=normalize(cross(f,UP)),v=cross(r,f),d=normalize(f*LENS/Z+r*u.x+v*u.y);
 float fd=FOCUS/dot(d,f);vec3 fp=ro+d*fd;float la=6.2832*rnd(),lr=sqrt(rnd())*APER;ro+=(r*cos(la)+v*sin(la))*lr;d=normalize(fp-ro);
 vec3 th=vec3(1),c=vec3(0);bool sp=true;
 for(int b=0;b<BOUNCE;b++){
  float t,id;if(!go(ro,d,FAR,b==0?STEPS:STEPS/2,t,id)){if(b==0){alb+=vec3(1);dep+=FAR;}c+=th*(b==0?lin(G):sky(d,sp));break;}
  if(b==0&&id>CUT)cov+=1.;vec3 p=ro+d*t;vec3 n=nor(p,.0008+.0004*t);Mt m=mat(id,p,n);
  if(m.bump>0.){float e=.004;vec3 q=p*m.fr;float h=fb(q);vec3 g=vec3(fb(q+vec3(e,0,0)*m.fr),fb(q+vec3(0,e,0)*m.fr),fb(q+vec3(0,0,e)*m.fr))-h;n=normalize(n-(g-n*dot(g,n))/e*m.bump);}
  if(dot(n,d)>0.)n=normalize(n-d*dot(n,d)*1.02);if(b==0){alb+=max(lin(m.c),vec3(.02));nrm+=n;dep+=t;}
  float f0=.04+.96*pow(1.-max(dot(n,-d),0.),5.);
  p+=n*.003;
  if(rnd()<f0*m.gl){d=reflect(d,n);d=normalize(d+dirc(n)*m.ro);if(dot(d,n)<0.)d=reflect(d,n);sp=true;ro=p;continue;}
  th*=lin(m.c);
  vec3 L=normalize(normalize(SUN)+dirc(vec3(0,1,0))*SOFT);float nl=dot(n,L);
  float wrap=max(nl,0.);if(wrap>0.){float t2,i2;if(!go(p,L,9.,STEPS/2,t2,i2))c+=th*wrap*SUNC*SHADE(p);}
  d=dirc(n);sp=false;ro=p;
  if(b==BOUNCE-1)c+=th*.06;
 }
 sum+=min(c,vec3(3.2));}
 float k=1./float(SPP);bool f0=N<.5;o=vec4(sum,cov)*k+(f0?vec4(0):texelFetch(H,px,0));oa=vec4(alb,0)*k+(f0?vec4(0):texelFetch(H1,px,0));on=vec4(nrm,dep)*k+(f0?vec4(0):texelFetch(H2,px,0));
}`;
// Smooths light only where the surface underneath is the same, so edges, thread and paper stay sharp.
const CLEAN=`#version 300 es
precision highp float;out vec4 o;uniform sampler2D H,H1,H2;uniform float N,E;
void main(){ivec2 p=ivec2(gl_FragCoord.xy),z=textureSize(H,0)-1;vec4 c=texelFetch(H,p,0),g=texelFetch(H2,p,0)/N;vec3 a=texelFetch(H1,p,0).rgb/N;vec3 n=normalize(g.xyz+1e-5);float w=0.;vec3 s=vec3(0);float lc=dot(c.rgb,vec3(.3,.6,.1));
 for(int y=-2;y<=2;y++)for(int x=-2;x<=2;x++){ivec2 q=clamp(p+ivec2(x,y)*int(E),ivec2(0),z);vec3 v=texelFetch(H,q,0).rgb;vec4 h=texelFetch(H2,q,0)/N;vec3 b=texelFetch(H1,q,0).rgb/N;
  float k=(x==0?.375:abs(x)==1?.25:.0625)*(y==0?.375:abs(y)==1?.25:.0625);k*=pow(max(dot(n,normalize(h.xyz+1e-5)),0.),48.)*exp(-abs(h.w-g.w)*14./(1.+E*.15))*exp(-length(a-b)*9.)*exp(-abs(dot(v,vec3(.3,.6,.1))-lc)*(1.1+E*.5));if(length(g.xyz)<.1)k=x==0&&y==0?1.:0.;s+=v*k;w+=k;}
 o=vec4(s/max(w,1e-5),c.a);}`;
const SPLIT=`#version 300 es
precision highp float;out vec4 o;uniform sampler2D H,H1;uniform float N;void main(){ivec2 p=ivec2(gl_FragCoord.xy);vec4 c=texelFetch(H,p,0)/N;o=vec4(c.rgb/max(texelFetch(H1,p,0).rgb/N,.02),c.a);}`;
const SHOW=`#version 300 es
precision highp float;out vec4 o;uniform sampler2D H,H1;uniform float N,E;
void main(){ivec2 p=ivec2(gl_FragCoord.xy);vec4 v=texelFetch(H,p,0);if(E>.5){o=vec4(clamp(v.a,0.,1.));return;}vec3 c=max(v.rgb*max(texelFetch(H1,p,0).rgb/N,.02),0.);float l=max(c.r,max(c.g,c.b));c*=l>.7?(.7+.3*(1.-exp(-(l-.7)/.3)))/l:1.;o=vec4(pow(c,vec3(.4545)),1);}`;
const D=(o={})=>{const d={EYE:'vec3(0,1.6,5.2)',AIM:'vec3(0,.6,0)',UP:'vec3(0,1,0)',LENS:'2.5',FAR:'18.',STEPS:'150',PACE:'.85',SUN:'vec3(-.6,.85,.45)',SOFT:'.16',SUNC:'vec3(2.3,2.15,1.95)',SKY:'.62',FOCUS:'5.',APER:'.0',SPP:'1',BOUNCE:'4',CUT:'.5',SHADE:'1.',...o};return Object.entries(d).map(([k,v])=>`#define ${k==='SHADE'?'SHADE(p)':k} ${v}\n`).join('')};
function wordField(text,font,lead=.9,gap=0,S=120,cells=0){
 const lines=text.split('\n'),c=document.createElement('canvas'),x=c.getContext('2d',{willReadFrequently:true});x.font=font.replace('SIZE',S+'px');x.letterSpacing=gap+'px';
 const w=cells?S*Math.max(...lines.map(l=>[...l].length)):Math.max(...lines.map(l=>x.measureText(l).width)),pad=36,size=S*(cells||1);c.width=Math.ceil(w+pad*2);c.height=Math.ceil(S*lead*lines.length+pad*2);x.font=font.replace('SIZE',size+'px');x.letterSpacing=gap+'px';x.textAlign='center';x.textBaseline='alphabetic';
 if(cells){x.textBaseline='middle';lines.forEach((l,i)=>{const k=[...l];k.forEach((ch,j)=>x.fillText(ch,c.width/2+S*(j-(k.length-1)/2),pad+S*lead*(i+.53)))})}else lines.forEach((l,i)=>x.fillText(l,c.width/2,pad+S*lead*(i+.8)));
 const W=c.width,H=c.height,px=x.getImageData(0,0,W,H).data,INF=1e12;
 const edt=(g)=>{const n=Math.max(W,H),f=new Float64Array(n),d=new Float64Array(n),v=new Int32Array(n),z=new Float64Array(n+1);const one=(m)=>{let k=0;v[0]=0;z[0]=-INF;z[1]=INF;for(let q=1;q<m;q++){let s;do{const r=v[k];s=(f[q]+q*q-f[r]-r*r)/(2*q-2*r)}while(s<=z[k]&&--k>-1);k++;v[k]=q;z[k]=s;z[k+1]=INF}k=0;for(let q=0;q<m;q++){while(z[k+1]<q)k++;d[q]=(q-v[k])**2+f[v[k]]}};
  for(let i=0;i<W;i++){for(let j=0;j<H;j++)f[j]=g[j*W+i];one(H);for(let j=0;j<H;j++)g[j*W+i]=d[j]}for(let j=0;j<H;j++){for(let i=0;i<W;i++)f[i]=g[j*W+i];one(W);for(let i=0;i<W;i++)g[j*W+i]=d[i]}return g};
 const a=new Float64Array(W*H),b=new Float64Array(W*H);for(let i=0;i<W*H;i++){const v=px[i*4+3]/255;a[i]=v>=1?0:v<=0?INF:Math.max(0,.5-v)**2;b[i]=v<=0?0:v>=1?INF:Math.max(0,v-.5)**2}edt(a);edt(b);
 const sd=new Float32Array(W*H);for(let i=0;i<W*H;i++)sd[i]=(Math.sqrt(a[i])-Math.sqrt(b[i]))/S;
 // air inside the outline: relax until the skin is even, coarse to fine
 const g=2,w2=W>>1,h2=H>>1;let u=new Float32Array(w2*h2);const inn=new Uint8Array(w2*h2);for(let j=0;j<h2;j++)for(let i=0;i<w2;i++)inn[j*w2+i]=sd[j*2*W+i*2]<0?1:0;
 for(let k=0;k<260;k++)for(let j=1;j<h2-1;j++)for(let i=1+((j+k)&1);i<w2-1;i+=2){const o=j*w2+i;if(inn[o]){const v=(u[o-1]+u[o+1]+u[o-w2]+u[o+w2]+1)/4;u[o]+=(v-u[o])*1.8}}
 const at=(x,y)=>{x=Math.min(w2-1.01,Math.max(0,x));y=Math.min(h2-1.01,Math.max(0,y));const i=x|0,j=y|0,f=x-i,e=y-j,o=j*w2+i;return(u[o]*(1-f)+u[o+1]*f)*(1-e)+(u[o+w2]*(1-f)+u[o+w2+1]*f)*e};
 const out=new Float32Array(W*H*4);// which letter each point belongs to, spreading outwards from the letters
 const id=new Int16Array(W*H).fill(-1);let first=0;lines.forEach((l,li)=>{const s=c.width/2-x.measureText(l).width/2;x.textAlign='left';[...l].forEach((ch,k)=>{const before=x.measureText(l.slice(0,k)).width;x.clearRect(0,0,W,H);x.fillText(ch,s+before,pad+S*lead*(li+.8));const g=x.getImageData(0,0,W,H).data;for(let o=0;o<W*H;o++)if(g[o*4+3]>100&&id[o]<0)id[o]=first+k});first+=l.length;x.textAlign='center'});
 const far=new Float32Array(W*H);for(let o=0;o<W*H;o++)far[o]=id[o]<0?1e9:0;const near=(o,p,k)=>{if(p>=0&&p<W*H&&far[p]+k<far[o]){far[o]=far[p]+k;id[o]=id[p]}};
 for(let o=0;o<W*H;o++){near(o,o-1,1);near(o,o-W,1);near(o,o-W-1,1.414);near(o,o-W+1,1.414)}for(let o=W*H-1;o>=0;o--){near(o,o+1,1);near(o,o+W,1);near(o,o+W+1,1.414);near(o,o+W-1,1.414)}
 for(let o=0;o<W*H;o++){const i=o%W,j=o/W|0;out[o*4]=sd[o];out[o*4+1]=Math.max(0,at(i/2,j/2))*4/S/S;out[o*4+2]=id[o]}
 return{W,H,S,out};
}
// Draws one picture. Works in bands and always waits for the chip, so the computer stays usable.
async function draw(job){
 const c=document.createElement('canvas'),W=c.width=job.w,H=c.height=job.h,gl=c.getContext('webgl2',{antialias:false,preserveDrawingBuffer:true,alpha:true,premultipliedAlpha:false});
 if(!gl||!gl.getExtension('EXT_color_buffer_float'))throw new Error('This computer cannot draw pictures here');
 const fine=gl.getExtension('OES_texture_float_linear');let word=null,scene=X[job.art];if(!scene)throw new Error('No picture called '+job.art);scene=[...scene];
 if(job.words){word=wordField(job.words,job.font,job.cells?1:job.lead||.9,0,120,job.cells);const wide=Math.max(word.W/word.S,job.least||0),tall=word.H/word.S,far=+(/FOCUS:?'?([\d.]+)|FOCUS ([\d.]+)/.exec(scene[0])||[]).slice(1).find(Boolean)||6;const as=W/H;scene[0]=scene[0].replace('WL',(Math.min(2*Math.max(as,1)*.93/wide,2*Math.max(1/as,1)*.84/tall)*far*(job.zoom||1)).toFixed(3))}
 scene[0]=scene[0].replace('WL','2.');for(const[k,v]of Object.entries(job.set||{}))scene[0]=scene[0].replace(new RegExp('#define '+k+' .*'),'#define '+k+' '+v);
 const mk=fs=>{const p=gl.createProgram();for(const[t,s]of[[gl.VERTEX_SHADER,VS],[gl.FRAGMENT_SHADER,fs]]){const h=gl.createShader(t);gl.shaderSource(h,s);gl.compileShader(h);gl.attachShader(p,h);p['s'+t]=h}gl.bindAttribLocation(p,0,'a');gl.linkProgram(p);if(!gl.getProgramParameter(p,gl.LINK_STATUS))throw new Error(job.art+': '+(gl.getShaderInfoLog(p['s'+gl.FRAGMENT_SHADER])||gl.getProgramInfoLog(p)));const l={};return{p,at:k=>l[k]??=gl.getUniformLocation(p,k)}};
 const A=mk(LIB.replace('uint sd;',scene[0]+'uint sd;')+scene[1]+scene[2]+END),split=mk(SPLIT),clean=mk(CLEAN),out=mk(SHOW);
 gl.bindBuffer(gl.ARRAY_BUFFER,gl.createBuffer());gl.bufferData(gl.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),gl.STATIC_DRAW);gl.enableVertexAttribArray(0);gl.vertexAttribPointer(0,2,gl.FLOAT,false,0,0);gl.viewport(0,0,W,H);
 const layer=n=>{const t=[],f=gl.createFramebuffer();gl.bindFramebuffer(gl.FRAMEBUFFER,f);for(let i=0;i<n;i++){t[i]=gl.createTexture();gl.bindTexture(gl.TEXTURE_2D,t[i]);gl.texStorage2D(gl.TEXTURE_2D,1,gl.RGBA32F,W,H);for(const k of[gl.TEXTURE_MIN_FILTER,gl.TEXTURE_MAG_FILTER])gl.texParameteri(gl.TEXTURE_2D,k,gl.NEAREST);gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0+i,gl.TEXTURE_2D,t[i],0)}gl.drawBuffers(t.map((_,i)=>gl.COLOR_ATTACHMENT0+i));return{t,f}};
 const pair=[layer(3),layer(3)],bind=(p,t)=>t.forEach((x,i)=>{gl.activeTexture(gl.TEXTURE0+i);gl.bindTexture(gl.TEXTURE_2D,x);gl.uniform1i(p.at(['H','H1','H2'][i]),i)});
 if(word){gl.activeTexture(gl.TEXTURE4);gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());gl.pixelStorei(gl.UNPACK_ALIGNMENT,1);gl.texImage2D(gl.TEXTURE_2D,0,fine?gl.RGBA32F:gl.RGBA16F,word.W,word.H,0,gl.RGBA,gl.FLOAT,word.out);for(const k of[gl.TEXTURE_MIN_FILTER,gl.TEXTURE_MAG_FILTER])gl.texParameteri(gl.TEXTURE_2D,k,gl.LINEAR);for(const k of[gl.TEXTURE_WRAP_S,gl.TEXTURE_WRAP_T])gl.texParameteri(gl.TEXTURE_2D,k,gl.CLAMP_TO_EDGE)}
 const hue={G:job.hue[0],A:job.hue[1],B:job.hue[2],C:job.hue[3],K:job.hue[4]},px=new Uint8Array(4),soon=()=>new Promise(r=>{const m=new MessageChannel();m.port1.onmessage=r;m.port2.postMessage(0)});
 let band=Math.max(8,H>>5),n=0,t0=performance.now();const most=job.passes||40,limit=job.limit||45000;
 for(;n<most&&(n<6||performance.now()-t0<limit);n++){const from=pair[n&1],to=pair[(n+1)&1];
  for(let y=0;y<H;){const s=performance.now();gl.useProgram(A.p);gl.bindFramebuffer(gl.FRAMEBUFFER,to.f);gl.enable(gl.SCISSOR_TEST);gl.scissor(0,y,W,band);bind(A,from.t);gl.uniform1i(A.at('W'),4);if(word)gl.uniform2f(A.at('WA'),word.W/word.S,word.H/word.S);gl.uniform2f(A.at('R'),W,H);gl.uniform1f(A.at('N'),n);gl.uniform1f(A.at('Z'),job.words?1:1/(job.zoom||1));gl.uniform2f(A.at('M'),0,0);const at=job.at||[0,0];gl.uniform2f(A.at('O'),at[0],at[1]);gl.uniform1f(A.at('P'),job.turn||0);for(const k in hue)gl.uniform3fv(A.at(k),hue[k]);gl.drawArrays(gl.TRIANGLES,0,3);
   gl.readBuffer(gl.COLOR_ATTACHMENT0);gl.readPixels(0,y,1,1,gl.RGBA,gl.FLOAT,new Float32Array(4));y+=band;const took=performance.now()-s;if(took>24&&band>4)band=Math.max(4,band*.7|0);else if(took<10)band=Math.min(H,Math.ceil(band*1.4));await soon();if(gl.isContextLost())throw new Error('The graphics chip stopped')}}
 gl.disable(gl.SCISSOR_TEST);const g=pair[n&1].t,p=[layer(1),layer(1)];const full=(q,to,t,e)=>{gl.useProgram(q.p);gl.bindFramebuffer(gl.FRAMEBUFFER,to);bind(q,t);gl.uniform1f(q.at('N'),n);gl.uniform1f(q.at('E'),e);gl.drawArrays(gl.TRIANGLES,0,3)};
 full(split,p[0].f,[g[0],g[1]],0);let last=0;for(const e of job.raw?[]:[1,2,4,8,16]){full(clean,p[1-last].f,[p[last].t[0],g[1],g[2]],e);last=1-last}
 full(out,null,[p[last].t[0],g[1]],0);const ms=Math.round(performance.now()-t0),kind=job.type||'image/jpeg',blob=(cv,k,q)=>new Promise(r=>cv.toBlob(r,k,q));const picture=await blob(c,kind,.9);let cut=null;
 if(job.cut){full(out,null,[p[last].t[0],g[1]],1);cut=await blob(c,'image/png')}
 gl.getExtension('WEBGL_lose_context')?.loseContext();return{picture,cut,ms,passes:n};
}

// The pictures. Each is a small set: how to look at it, its shapes, and what they are made of.
const X={
 fruit:[D({EYE:'vec3(0,4.6,2.7)',AIM:'vec3(0,.3,.05)',LENS:'2.1',FOCUS:'4.7',APER:'.05'}),`
 float leaf(vec3 p,float a,float l){p.xz=r2(a)*p.xz;p.x-=l;p.y-=.12*sin(p.x*2.)+.35*p.z*p.z;float w=.34*l*(1.-pow(abs(p.x/l),2.2));vec2 e=vec2(abs(p.z)-w,abs(p.y+.012*S(.03,.0,abs(p.z)))-.012);return (length(max(e,0.))+min(max(e.x,e.y),0.)-.012)*.6;}
 float orng(vec3 p,float r){float d=length(p*vec3(1,1.05,1))-r;return d+.035*exp(-22.*dot(p.xz,p.xz))*step(0.,p.y);}
 float pear(vec3 p){p.y+=.0;float a=length(p-vec3(0,0,0))-.62,b=length(p-vec3(.06,.78,0))-.3;return sm(a,b,.62);}
 vec2 map(vec3 p){vec2 h=vec2(p.y+.02,0.);
  h=U(h,vec2(orng(p-vec3(-1.25,.62,.35),.66),1.));h=U(h,vec2(orng(p-vec3(1.55,.58,-.55),.6),1.));h=U(h,vec2(orng(p-vec3(-2.6,.6,-.9),.62),1.));h=U(h,vec2(orng(p-vec3(2.75,.6,.95),.64),1.));
  vec3 q=p-vec3(.25,.58,.45);q.xz=r2(.5)*q.xz;q.xy=r2(-1.25)*q.xy;h=U(h,vec2(pear(q),2.));h=U(h,vec2(cap(q,vec3(.06,1.05,0),vec3(.2,1.32,.05),.032),4.));
  q=p-vec3(-.25,.58,-1.2);q.xz=r2(2.4)*q.xz;q.xy=r2(-1.3)*q.xy;h=U(h,vec2(pear(q),2.));h=U(h,vec2(cap(q,vec3(.06,1.05,0),vec3(.16,1.34,.05),.032),4.));
  for(int i=0;i<9;i++){float f=float(i);vec2 c=vec2(cos(f*2.4),sin(f*2.4))*(.35+.12*f)*vec2(1.6,1.);h=U(h,vec2(length(p-vec3(c.x+.7,.2,c.y+.95))-.21,3.));}
  h=U(h,vec2(leaf(p-vec3(-.7,.2,-.35),2.4,.75),5.));h=U(h,vec2(leaf(p-vec3(1.,.3,-.9),-.6,.8),5.));h=U(h,vec2(leaf(p-vec3(-1.9,.1,1.2),.4,.7),5.));h=U(h,vec2(leaf(p-vec3(1.7,.12,1.35),2.7,.65),5.));
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5){return Mt(G,.0,.5,.004,vec3(9).x);}if(i<1.5)return Mt(mix(A,A*vec3(1.05,.8,.7),fb(p*2.)),.8,.16,.02,34.);if(i<2.5){float s=S(.68,.76,n3(p*38.))*S(.4,.6,n3(p*3.));return Mt(mix(mix(B,A,.6*S(.45,.75,fb(p*1.3+4.))),K,.35*s),.75,.12,.004,20.);}if(i<3.5)return Mt(C,1.,.05,.0,1.);if(i<4.5)return Mt(vec3(.33,.2,.12),.2,.4,.02,20.);return Mt(mix(vec3(.16,.36,.16),vec3(.36,.52,.2),fb(p*3.)),.7,.2,.006,14.);}`],
 knit:[D({EYE:'vec3(0,0,5.)',AIM:'vec3(0,0,0)',LENS:'3.6',SUN:'vec3(-.75,.75,.6)',PACE:'.6',STEPS:'190',FOCUS:'5.'}),`
 float leg(vec3 q,float sg){q.x-=sg*.105;float u=q.y;q.xy=r2(sg*.46)*q.xy;q.z+=.42*q.y*q.y-.03;float an=atan(q.z,q.x*1.12);float w=.098-.3*q.y*q.y;float r=length(vec2(q.x*.94,q.z))-w;r=max(r,abs(q.y)-.235);return r-.012*abs(sin(an*1.5+q.y*22.*sg));}
 vec2 map(vec3 p){float wv=.30*sin(p.x*.7+.6)+.2*sin(p.y*.9+p.x*.45+1.);p.z-=wv;vec2 c=vec2(.42,.25);float d=9.;float x=floor(p.x/c.x+.5),y0=floor(p.y/c.y+.5);for(int y=-1;y<=1;y++){vec3 q=p-vec3(x*c.x,(y0+float(y))*c.y,-.02*0.);float e=min(leg(q,1.),leg(q,-1.));d=sm(d,e,.012);}
  return vec2(min(d*.72,p.z+.12),1.);}`,`Mt mat(float i,vec3 p,vec3 n){vec2 g=floor(p.xy/vec2(.42,.25)+.5);float y=mod(g.y+40.,18.);float x=mod(g.x+60.,10.);vec3 c=A;if(y<2.)c=B;else if(y<3.)c=C;else if(y>4.&&y<14.){float d=abs(x-5.)+abs(y-9.)*.9;c=d<1.2?B:d<2.4?K:d<3.6?C:A;}else if(y>15.)c=B;return Mt(c*(.8+.4*n3(p*vec3(70.,26.,70.))),.1,.8,.012,60.);}`],
 paper:[D({EYE:'vec3(0,0,7.)',AIM:'vec3(0,0,0)',LENS:'3.3',SUN:'vec3(-.55,.62,.9)',SOFT:'.09',PACE:'.7',FOCUS:'7.'}),`
 float edge(float x,float k){return .34*sin(x*(.8+.17*k)+k*2.3)+.13*sin(x*2.3+k*5.)+.018*sin(x*9.+k);}
 vec2 map(vec3 p){vec2 h=vec2(p.z+1.2,0.);
  float su=length(p.xy-vec2(1.35,.95+P))-.82;vec2 e=vec2(su,abs(p.z+1.)-.012);h=U(h,vec2(length(max(e,0.))+min(max(e.x,e.y),0.)-.004,.7));
  for(int i=0;i<6;i++){float k=float(i);float z=-.8+k*.27+.05*sin(p.x*1.3+k*2.)+.03*p.y;float t=.62-k*.46+edge(p.x+P*k*.3,k);vec2 w=vec2((p.y-t)*.72,abs(p.z-z)-.011);h=U(h,vec2((length(max(w,0.))+min(max(w.x,w.y),0.)-.004)*.85,1.+k));}
  for(int i=0;i<5;i++){float k=float(i);vec3 q=p-vec3(-2.3+k*1.12,-.55-.18*mod(k,2.)+.1*sin(k*3.),.42+.03*k);q.xy=r2(.12*sin(k*4.))*q.xy;float l=.62+.12*sin(k*7.);float a=abs(q.x)-.26*pow(max(0.,1.-pow(abs(q.y/l),2.)),.8);vec2 w=vec2(min(max(a*.8,abs(q.y)-l),max(abs(q.x)-.018,abs(q.y+l+.45)-.6)),abs(q.z-.35*q.x*q.x-.2*abs(q.x))-.01);h=U(h,vec2((length(max(w,0.))+min(max(w.x,w.y),0.)-.003)*.8,8.+mod(k,3.)));}
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){vec3 c=G;if(i>.5){float k=i-1.;c=i<6.5&&i>5.5?A:mix(B,K,k/6.);if(i<.9)c=A;if(i>=1.&&i<1.5)c=mix(B,G,.55);if(i>1.5&&i<2.5)c=C;if(i>2.5&&i<3.5)c=mix(B,C,.35);if(i>3.5&&i<4.5)c=B;if(i>4.5&&i<5.5)c=mix(B,K,.4);if(i>7.5)c=i<8.5?A:i<9.5?C:mix(A,C,.5);}return Mt(c*(.95+.1*n3(p*vec3(38.,38.,8.))),.05,.7,.012,26.);}`],
 jelly:[D({EYE:'vec3(0,2.2,6.2)',AIM:'vec3(0,.95,0)',LENS:'2.4',FOCUS:'6.2',APER:'.04'}),`
 float jel(vec3 p,float r,float h,float n){float a=atan(p.z,p.x);float t=clamp(p.y/h,0.,1.);float w=r*(1.-.34*t*t);float rr=w*(1.+.07*cos(a*n)*(1.-.4*t));vec2 d=vec2(length(p.xz)-rr,abs(p.y-h*.5)-h*.5)+.14;return (min(max(d.x,d.y),0.)+length(max(d,0.))-.14)*.75;}
 vec2 map(vec3 p){vec2 h=vec2(p.y,0.);float r=length(p.xz);h=U(h,vec2(cyl(p-vec3(0,.12,0),2.25+.05*cos(atan(p.z,p.x)*24.),.05,.045)*.8-.0,7.));h=U(h,vec2(cyl(p-vec3(0,.04,0),1.,.06,.03),7.));
  h=U(h,vec2(jel(p-vec3(0,.18,0),1.45,.9,14.),1.));h=U(h,vec2(jel(p-vec3(0,1.06,0),1.02,.72,12.),2.));h=U(h,vec2(jel(p-vec3(0,1.76,0),.62,.52,10.),3.));
  float cr=length((p-vec3(0,2.46,0))*vec3(1,1.05,1))-.25;h=U(h,vec2(cr,4.));h=U(h,vec2(cap(p,vec3(0,2.68,0),vec3(.2,3.15,.05),.018),5.));
  for(int i=0;i<10;i++){float a=float(i)*.6283+.2;h=U(h,vec2(length(p-vec3(cos(a)*1.8,.33,sin(a)*1.8))-.17,mod(float(i),2.)<.5?4.:6.));}return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5){vec2 q=floor(p.xz*1.7);return Mt(mod(q.x+q.y,2.)<.5?G:mix(G,A,.55),.35,.1,.0,1.);}float e=pow(1.-abs(n.y),.6);if(i<1.5)return Mt(mix(A,A*1.25,e),1.,.03,.0,1.);if(i<2.5)return Mt(mix(C,vec3(1),.12*e),1.,.03,0.,1.);if(i<3.5)return Mt(B,1.,.03,0.,1.);if(i<4.5)return Mt(vec3(.72,.03,.07),1.,.02,0.,1.);if(i<5.5)return Mt(vec3(.3,.35,.1),.5,.2,0.,1.);if(i<6.5)return Mt(vec3(.97,.93,.86),.4,.3,.01,8.);return Mt(vec3(.96,.95,.93),1.,.02,0.,1.);}`],

 pasta:[D({EYE:'vec3(0,6.3,1.6)',AIM:'vec3(0,.1,.05)',LENS:'2.5',FOCUS:'6.3',APER:'.03'}),`
 float wob(vec3 p,float i){float a=i*2.4;float r=.28+.075*i;vec3 q=p-vec3(cos(a)*r*.42,.34+.035*i-.16*r*r,sin(a)*r*.42);q.xz=r2(a*1.3)*q.xz;q.xy=r2(.22*sin(i*3.))*q.xy;float R0=.62+.05*sin(i*5.);float d=length(vec2(length(q.xz*vec2(1.,.82+.1*sin(i)))-R0,q.y-.07*sin(atan(q.z,q.x)*3.+i)))-.048;return d*.85;}
 vec2 map(vec3 p){vec2 h=vec2(p.y,0.);float r=length(p.xz);float pl=abs(p.y-.07-.3*S(.95,2.2,r)*S(.9,2.3,r))-.035;pl=max(pl,r-2.05)-.02;h=U(h,vec2(pl*.8,1.));
  float d=9.;for(int i=0;i<16;i++)d=min(d,wob(p-vec3(0,-.02,0),float(i)));h=U(h,vec2(d,2.));
  for(int i=0;i<7;i++){float f=float(i);vec3 q=p-vec3(cos(f*2.2)*(.28+.09*f),.68-.045*f,sin(f*2.2)*(.28+.09*f));h=U(h,vec2(length(q*vec3(1,1.08,1))-.17,3.));}
  for(int i=0;i<5;i++){float f=float(i);vec3 q=p-vec3(cos(f*1.3+1.)*(.3+.12*f),.76-.05*f,sin(f*1.3+1.)*(.3+.12*f));q.xz=r2(f*2.)*q.xz;q.y-=.6*q.z*q.z-.3*q.x*q.x;float w=.15*(1.-pow(abs(q.x/.29),2.));vec2 e=vec2(max(abs(q.z)-w,abs(q.x)-.29),abs(q.y)-.006);h=U(h,vec2((length(max(e,0.))+min(max(e.x,e.y),0.)-.006)*.55,4.));}
  vec3 q=p-vec3(2.75,.06,.1);q.xz=r2(-.08)*q.xz;float fk=box(q-vec3(0,0,.75),vec3(.075,.03,1.),.03);fk=min(fk,box(q-vec3(0,.03,-.42),vec3(.17,.03,.22),.03));for(int i=0;i<4;i++)fk=min(fk,box(q-vec3(-.135+.09*float(i),.03,-.85),vec3(.024,.025,.34),.02));h=U(h,vec2(fk,5.));
  return h;}`,`float bx(float x){return S(.0,.04,abs(fract(x)-.5)-.25);}Mt mat(float i,vec3 p,vec3 n){if(i<.5){float a=bx(p.x*.9),b=bx(p.z*.9);float w=.94+.06*sin(p.x*190.)*sin(p.z*190.);return Mt(mix(G,A,(a+b)*.5)*w,.02,.8,.01,60.);}if(i<1.5){float r=length(p.xz);float e=S(.02,.0,abs(r-1.82)-.05);return Mt(mix(vec3(.97,.95,.9),K,e),1.,.04,.0,1.);}if(i<2.5)return Mt(vec3(.96,.78,.42)*(.9+.2*n3(p*6.)),.7,.2,.0,1.);if(i<3.5)return Mt(vec3(.8,.12,.05),1.,.04,0.,1.);if(i<4.5)return Mt(vec3(.13,.38,.12),.7,.2,.01,20.);return Mt(vec3(.86,.72,.42),6.,.12,0.,1.);}`],
 room:[D({EYE:'vec3(3.9,3.4,5.4)',AIM:'vec3(-.1,1.15,-.1)',LENS:'2.35',FOCUS:'6.9',FAR:'22.',SUN:'vec3(.75,.8,.62)',SOFT:'.05',SUNC:'vec3(3.4,3.,2.4)',SKY:'.75',BOUNCE:'5'}),`
 vec2 map(vec3 p){vec2 h=vec2(p.y,0.);h=U(h,vec2(p.z+2.,1.));h=U(h,vec2(p.x+2.5,1.));
  vec3 q=p-vec3(-.9,.0,-.7);float s=box(q-vec3(0,.42,.05),vec3(1.25,.3,.72),.22);s=sm(s,box(q-vec3(0,.95,-.5),vec3(1.3,.62,.26),.25),.08);s=min(s,box(q-vec3(-1.18,.68,.05),vec3(.25,.42,.76),.24));s=min(s,box(q-vec3(1.18,.68,.05),vec3(.25,.42,.76),.24));h=U(h,vec2(s,2.));h=U(h,vec2(min(box(q-vec3(-.47,.8,.12),vec3(.46,.14,.62),.13),box(q-vec3(.47,.8,.12),vec3(.46,.14,.62),.13)),2.));
  vec3 c=q-vec3(.72,1.12,-.02);c.xy=r2(.3)*c.xy;c.yz=r2(-.4)*c.yz;h=U(h,vec2(ell(c,vec3(.33,.33,.15)),4.));
  h=U(h,vec2(cyl(p-vec3(.55,.36,.95),.62,.035,.03),3.));for(int i=0;i<3;i++){float a=float(i)*2.094;h=U(h,vec2(cap(p,vec3(.55+.25*cos(a),.34,.95+.25*sin(a)),vec3(.55+.48*cos(a),.0,.95+.48*sin(a)),.035),3.));}
  h=U(h,vec2(length((p-vec3(.38,.5,.9))*vec3(1,1.15,1))-.13,5.));h=U(h,vec2(length((p-vec3(.7,.46,1.1)))-.085,4.));
  h=U(h,vec2(cyl(p-vec3(-.1,.012,.75),1.95,.014,.01),6.));
  vec3 l=p-vec3(1.55,0,-1.2);h=U(h,vec2(cyl(l-vec3(0,.04,0),.33,.04,.03),3.));h=U(h,vec2(cyl(l-vec3(0,1.2,0),.028,1.2,.01),3.));vec3 m=l-vec3(0,2.4,0);float r=length(m);h=U(h,vec2(max(abs(r-.52)-.015,-m.y-.02)*.8,5.));h=U(h,vec2(length(m-vec3(0,.08,0))-.15,7.));
  vec3 pt=p-vec3(-1.85,.0,1.25);h=U(h,vec2(cyl(pt-vec3(0,.26,0),.27+.06*pt.y,.26,.05),4.));for(int i=0;i<9;i++){float a=float(i)*2.4,b=.35+.1*float(i);vec3 e=pt-vec3(0,.5,0);e.xz=r2(a)*e.xz;vec3 tip=vec3(.62-.04*float(i),b,0);vec3 k=e-tip;k.xy=r2(-.55+.1*float(i))*k.xy;k.y+=.5*k.x*k.x;h=U(h,vec2(ell(k,vec3(.36,.025,.17))*.7,8.));h=U(h,vec2(cap(e,vec3(0),tip-vec3(.28,.08,0),.014),8.));}
  vec3 w=p-vec3(-.9,2.25,-1.97);float f=box(w,vec3(.62,.5,.03),.02);h=U(h,vec2(f,9.));return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5){float b=floor(p.x*2.2);float g=S(.0,.02,abs(fract(p.x*2.2)-.5)-.485);return Mt(vec3(.74,.5,.3)*(.8+.2*hs(vec2(b,floor(p.z*.6+b*.37))))*(.88+.2*n3(vec3(p.x*30.,1.,p.z*2.5)))*(1.-.5*g),.5,.2,.0,1.);}if(i<1.5)return Mt(G,.0,.6,.003,20.);if(i<2.5)return Mt(A*(.93+.14*n3(p*50.)),.06,.7,.012,40.);if(i<3.5)return Mt(vec3(.5,.29,.15)*(.8+.35*n3(p*vec3(4.,26.,26.))),.7,.16,0.,1.);if(i<4.5)return Mt(C,.4,.3,.008,24.);if(i<5.5)return Mt(B,1.,.05,0.,1.);if(i<6.5){float r=length(p.xz-vec2(-.1,.75));float s=S(.0,.02,abs(fract(r*2.4)-.5)-.3);return Mt(mix(vec3(.95,.9,.8),K,s)*(.85+.3*n3(p*60.)),.0,.8,.02,60.);}if(i<7.5)return Mt(vec3(1.),0.,.3,0.,1.);if(i<8.5)return Mt(vec3(.12,.34,.17),.6,.2,0.,1.);vec2 q=p.xy-vec2(-.9,2.25);if(max(abs(q.x)-.57,abs(q.y)-.45)>0.)return Mt(vec3(.95,.93,.88),.3,.3,0.,1.);vec3 c=C;c=length(q-vec2(.16,.1))<.2?B:c;c=q.y<-.08+.12*sin(q.x*6.)?A:c;c=q.y<-.24+.08*sin(q.x*5.+2.)?K:c;return Mt(c,.1,.4,0.,1.);}`],

 balloon:[D({EYE:'vec3(0,5.6,3.4)',AIM:'vec3(0,.12,.12)',LENS:'WL',FOCUS:'6.5',PACE:'.7',STEPS:'200',SUN:'vec3(-.7,.8,-.1)',SOFT:'.14',BOUNCE:'5'}),`
 vec2 map(vec3 p){vec2 h=vec2(p.y,0.);vec2 q=p.xz*vec2(1,-1);float d=tx(q);if(p.y>1.)return U(h,vec2(max(d,p.y-.75),1.));vec3 w=tw(q);float id=ti(q);float lift=.19;float y=abs(p.y-lift);
  float o=max(d,0.);float e=(y*y+o*o+.3*o-w.y*1.35)/(2.*sqrt(y*y+o*o)+.3);return U(h,vec2(e-.035,1.+id));}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.12,.3,.0,1.);float k=mod(floor(i-.5),4.);vec3 c=k<.5?A:k<1.5?B:k<2.5?C:K;return Mt(c,2.2,.02,.0,1.);}`],
 cutword:[D({EYE:'vec3(0,0,7.)',AIM:'vec3(0,0,0)',LENS:'WL',SUN:'vec3(-.62,.7,.8)',SOFT:'.06',PACE:'.7',FOCUS:'7.',STEPS:'170'}),`
 float sheet(vec3 p,float d,float z){vec2 w=vec2(d,abs(p.z-z)-.014);return length(max(w,0.))+min(max(w.x,w.y),0.)-.003;}
 vec2 map(vec3 p){vec2 h=vec2(p.z+.02,0.);float d=tx(p.xy);
  for(int i=0;i<5;i++){float k=float(i);float o=.42-.105*k+.012*sin(p.x*6.+k*2.)*step(k,3.5);h=U(h,vec2(sheet(p,d-o,.1+.13*k+.02*sin(p.x*1.4+k)+.02*p.y)*.8,1.+k));}return h;}`,`Mt mat(float i,vec3 p,vec3 n){vec3 c=i<.5?G:i<1.5?K:i<2.5?B:i<3.5?A:i<4.5?C:vec3(.985,.96,.9);return Mt(c*(.95+.1*n3(p*vec3(38.,38.,8.))),.05,.7,.01,24.);}`],
 knitword:[D({EYE:'vec3(0,0,5.)',AIM:'vec3(0,0,0)',LENS:'WL',SUN:'vec3(-.75,.75,.6)',PACE:'.62',STEPS:'190',FOCUS:'5.',CX:'(.058)',CY:'(.043)'}),`
 float leg(vec3 q,float sg){q.x-=sg*.25;q.xy=r2(sg*.5)*q.xy;q.z+=.32*q.y*q.y;float an=atan(q.z,q.x);float w=.235*sqrt(max(.02,1.-pow(abs(q.y)/.78,3.)));float d=max(length(vec2(q.x,q.z*.9))-w,abs(q.y)-.74);return d-.02*sin(an*2.+q.y*13.*sg);}
 float wv(vec2 p){return .10*sin(p.x*1.3+.6)+.07*sin(p.y*1.7+p.x*.8+1.);}
 vec2 map(vec3 p){p.z-=wv(p.xy);vec2 g=p.xy/vec2(CX,CY);float x=floor(g.x+.5),y=floor(g.y+.5);float d=9.;for(int j=-1;j<=1;j++){vec3 q=vec3(p.x/CX-x,(p.y-(y+float(j))*CY)/CX,p.z/CX-.1*float(j));d=min(d,min(leg(q,1.),leg(q,-1.)));}return vec2(min(d*CX*.7,p.z+.02),1.);}`,`Mt mat(float i,vec3 p,vec3 n){vec2 g=floor(p.xy/vec2(CX,CY)+.5);vec2 q=g*vec2(CX,CY);float d=tx(q);float x=mod(g.x+800.,12.),y=g.y;vec3 c=A;if(d<.0)c=G;else if(d<.12)c=K;else{float b=mod(y+800.,22.);if(b<10.){float z=abs(x-6.)+abs(b-5.);c=z<1.5?C:z<3.5?B:z<4.5?G:A;}else if(b==11.||b==21.)c=C;else if(b>14.&&b<18.&&mod(x+b,4.)<1.)c=B;}return Mt(c*(.78+.4*n3(p*vec3(300.,120.,300.))),.0,.8,.0,1.);}`],

 // A tiled wall: the words and a border are painted under the glaze.
 tileword:[D({EYE:'vec3(0,0,6.)',AIM:'vec3(0,0,0)',LENS:'WL',FOCUS:'6.',SUN:'vec3(-.7,.75,.55)',SOFT:'.1',PACE:'.85',TS:'.155',BOUNCE:'4'}),`
 vec2 map(vec3 p){vec2 i=floor(p.xy/TS+.5);vec2 q=p.xy-i*TS;float r=hs(i+3.1),r3=hs(i+9.7);float z=(p.z-.02*r)-q.x*(r-.5)*.16-q.y*(r3-.5)*.16;vec2 e=abs(q)-TS*.455;float d=length(max(e+.012,0.))+min(max(e.x,e.y)+.012,0.)-.012;vec2 w=vec2(d,abs(z)-.03);float t=length(max(w+.01,0.))+min(max(w.x,w.y)+.01,0.)-.01;t-=.0035*sin(q.x*30.+r*9.)*sin(q.y*27.+r3*7.);return U(vec2(p.z+.012,0.),vec2(t*.85,1.));}`,`
 Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(vec3(.86,.83,.77),.0,.7,.006,40.);vec2 g=floor(p.xy/TS+.5),q=p.xy-g*TS;float r=hs(g+5.);float d=tx(p.xy);vec3 c=G;
 float hw=WA.x*.5-.05,hh=WA.y*.5-.02;vec2 a=abs(g*TS);bool inn=a.x<hw&&a.y<hh;
 if(!inn){vec2 m=mod(g,2.);vec2 k=(q+vec2(m.x<.5?-.5:.5,m.y<.5?-.5:.5)*TS)/TS;vec2 l=abs(k);float R0=length(k);float an=atan(k.y,k.x);float pet=R0-.62*abs(cos(an*2.));c=pet<0.&&R0>.14?A:G;if(R0<.2)c=B;if(abs(R0-.86)<.05)c=K;if(length(l-1.)<.34)c=C;if(length(l-1.)<.2)c=A;}
 if(d<.075)c=G;if(inn&&d>.075&&d<.1)c=mix(G,A,.0);c=mix(c,A,S(.006,-.006,d));if(d>.03&&d<.05&&inn)c=K;
 c*=.9+.16*r;c*=.95+.1*n3(vec3(p.xy*24.,1.));return Mt(c,1.4,.05,.0,1.);}`],
 // Letters cut from laminated wood, standing on a table.
 woodword:[D({EYE:'vec3(1.7,.75,6.4)',AIM:'vec3(0,.05,0)',LENS:'WL',FOCUS:'6.5',APER:'.02',SUN:'vec3(-.55,.75,.75)',SOFT:'.12',PACE:'.75',STEPS:'170'}),`
 float base(){return -WA.y*.5+.42;}
 vec2 map(vec3 p){float d=tx(p.xy);vec2 w=vec2(d,abs(p.z)-.24)+.026;float t=length(max(w,0.))+min(max(w.x,w.y),0.)-.026;float r=1.4;vec2 q=vec2(p.y-base(),p.z+2.6);float fl=min(q.x,q.y);if(q.x<r&&q.y<r)fl=r-length(r-q);return U(vec2(fl,0.),vec2(t*.85,1.+ti(p.xy)));}`,`
 Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.12,.5,.0,18.);float k=mod(i-1.,4.);vec3 tint=k<.5?A:k<1.5?B:k<2.5?C:K;float L0=floor((p.z+.24)/.08);float gr=fb(vec3(p.x*1.6+k*5.,p.y*13.,L0*7.)+.5*n3(p*2.));float fine=n3(vec3(p.x*6.,p.y*90.,L0));vec3 w=mix(vec3(.78,.55,.33),vec3(.60,.38,.20),S(.3,.7,gr)*.7+fine*.3);vec3 c=w;if(abs(n.z)>.7)c=tint*(1.-.22*S(.42,.62,gr)-.10*fine);return Mt(c,.7,.18,.0,1.);}`],
 // Words and flowers in satin stitch on cloth.
 stitchword:[D({EYE:'vec3(0,0,6.)',AIM:'vec3(0,0,0)',LENS:'WL',FOCUS:'6.',SUN:'vec3(-.8,.6,.42)',SOFT:'.1',PACE:'.6',BOUNCE:'3',STEPS:'120'}),`
 vec4 flw(vec2 p){vec2 c=vec2(1.02,.86);vec2 g=floor(p/c+.5);vec4 b=vec4(9.,0.,0.,0.);for(int x=-1;x<=1;x++)for(int y=-1;y<=1;y++){vec2 i=g+vec2(x,y);vec2 o=(i+vec2(hs(i)-.5,hs(i+7.)-.5)*.5)*c;float r=.2+.17*hs(i+3.);if(tx(o)<r+.1)continue;vec2 q=p-o;float a=atan(q.y,q.x)+hs(i+1.)*6.;float l=length(q);float n=hs(i+5.)<.5?6.:8.;float d=l-r*(.62+.38*abs(cos(a*n*.5)));if(d<b.x)b=vec4(d,l<r*.3?4.:1.+floor(hs(i+11.)*3.),a,l);}return b;}
 vec2 fld(vec2 p,out float kind,out vec2 dir){float d=tx(p);vec4 f=flw(p);kind=0.;dir=vec2(1,0);if(d<0.){kind=5.;float e=.012;dir=normalize(vec2(tx(p+vec2(e,0))-tx(p-vec2(e,0)),tx(p+vec2(0,e))-tx(p-vec2(0,e)))+1e-4);dir=normalize(mix(vec2(.92,.38),dir*sign(dir.x+.001),.35));return vec2(d,1.);}if(f.x<0.){kind=f.y;dir=vec2(-sin(f.z),cos(f.z));dir=normalize(p-p+vec2(cos(f.z),sin(f.z))*.001+dir);return vec2(f.x,f.w);}return vec2(min(d,f.x),0.);}
 float hgt(vec2 p){float k;vec2 dr;vec2 f=fld(p,k,dr);float w=.006*(sin(p.x*170.)*sin(p.y*170.));if(k<.5)return w;float pad=.055*S(0.,.05,-f.x);vec2 nn=vec2(-dr.y,dr.x);float th=dot(p,nn)*62.;float fl=k>4.5||f.y==0.?th:f.y*0.+atan(p.y,p.x)*0.+th;return pad+.011*abs(sin(fl))+.004;}
 vec2 map(vec3 p){if(p.z>.2)return vec2(p.z-.12,1.);return vec2((p.z-hgt(p.xy))*.5,1.);}`,`
 Mt mat(float i,vec3 p,vec3 n){float k;vec2 dr;vec2 f=fld(p.xy,k,dr);if(k<.5){float w=.88+.12*sin(p.x*170.)*sin(p.y*170.);return Mt(G*w,.0,.8,.0,1.);}vec3 c=k>4.5?A:k<1.5?B:k<2.5?C:k<3.5?K:vec3(.98,.82,.3);vec2 nn=vec2(-dr.y,dr.x);float th=floor(dot(p.xy,nn)*62./3.1416);c*=.88+.22*hs(vec2(th,3.));return Mt(c,1.6,.32,.0,1.);}`],
 // Thousands of glass beads.
 beadword:[D({EYE:'vec3(0,-1.1,6.)',AIM:'vec3(0,0,0)',LENS:'WL',FOCUS:'6.',APER:'.03',SUN:'vec3(-.6,.7,.7)',SOFT:'.12',PACE:'.8',BS:'.062',STEPS:'130'}),`
 float bw(vec2 p){return .16*sin(p.x*1.1+.5)+.10*sin(p.y*1.9+p.x*.6);}
 vec2 map(vec3 p){p.z-=bw(p.xy);if(p.z>.12)return vec2(p.z-.06,1.);float row=floor(p.y/(BS*.88)+.5);float d=9.;for(int k=-1;k<=1;k++){float r=row+float(k);float off=mod(r,2.)*.5;float x=floor(p.x/BS-off+.5)+off;vec3 q=p-vec3(x*BS,r*BS*.88,0.);q.x*=.95;float h=hs(vec2(x,r));vec2 t=vec2(length(q.yz)-BS*.36,q.x);d=min(d,length(vec3(max(abs(q.x)-BS*.16,0.),q.y,q.z))-BS*(.31+.03*h));}return U(vec2(p.z+BS*.25,0.),vec2(d*.8,1.));}`,`
 Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(K*.6,.0,.8,0.,1.);float r=floor(p.y/(BS*.88)+.5);float off=mod(r,2.)*.5;float x=floor(p.x/BS-off+.5)+off;vec2 c0=vec2(x*BS,r*BS*.88);float d=tx(c0);float h=hs(vec2(x,r)+2.);vec3 c;if(d<0.)c=G;else if(d<.07)c=K;else{float v=sin(c0.x*2.3+sin(c0.y*2.1)*1.4)+.6*sin(c0.y*3.4-c0.x);c=v>.75?B:v>-.15?A:v>-.85?C:K;}return Mt(c*(.82+.3*h),2.4,.05,.0,1.);}`],
 // Sun through cut-out letters, lying across a wall, with a vase on the sill.
 lightword:[D({EYE:'vec3(0,.1,6.4)',AIM:'vec3(0,0,0)',LENS:'WL',FOCUS:'6.4',SUN:'vec3(-.5,.62,.8)',SOFT:'.03',SUNC:'vec3(4.4,3.8,2.9)',SKY:'.62',PACE:'.8',STEPS:'130',BOUNCE:'4',SHADE:'light(p)'}),`
 float light(vec3 p){vec2 q=p.xy-p.z*vec2(-.62,.78);float w=S(.012,-.012,tx(q));float fr=max(abs(q.x)-WA.x*.62,abs(q.y+.06)-WA.y*.60);float l=S(.03,-.03,fr);vec2 g=(q+vec2(.2,.1))*1.15;float b=0.;for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){vec2 i=floor(g)+vec2(x,y);vec2 u=g-i-vec2(hs(i+2.),hs(i+8.));u=r2(.6+hs(i)*1.3)*u;b=max(b,S(.09,-.05,length(u*vec2(1.,3.))-.42));}float near=S(.10,.34,tx(q));return max(w,l*near*(1.-b)*.75);}
 vec2 map(vec3 p){float sill=-WA.y*.5-.06;vec2 h=vec2(p.z,0.);h=U(h,vec2(box(p-vec3(0,sill-.55,.3),vec3(30.,.55,.55),.03),2.));
  vec3 q=p-vec3(WA.x*.47,sill,.46);float pr=.17+.10*sin(q.y*4.6+.5)*S(.95,.2,q.y)-.05*S(.5,.8,q.y);h=U(h,vec2(max(length(q.xz)-pr,abs(q.y-.4)-.4)*.6-.012,3.));
  for(int i=0;i<4;i++){float b=float(i),a=b*1.57+.5;vec3 e=vec3(sin(a)*.42,1.45+.18*sin(b*2.),cos(a)*.16);vec3 s0=vec3(0,.7,0);h=U(h,vec2(cap(q,s0,e,.011),4.));for(int k=0;k<4;k++){vec3 u=q-mix(s0,e,.4+.2*float(k));float sg=mod(float(k),2.)*2.-1.;u.xy=r2(sg*.7+a*.1)*u.xy;h=U(h,vec2(ell(u-vec3(sg*.13,.02,0),vec3(.14,.055,.02))*.6,4.));}}return h;}`,`
 Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.0,.7,.004,9.);if(i<2.5)return Mt(mix(G,vec3(1),.45),.3,.3,.0,12.);if(i<3.5)return Mt(A*(.92+.12*n3(p*vec3(6.,30.,6.))),.8,.15,.0,20.);return Mt(B,.5,.3,0.,1.);}`],
 // Tall round keys with a letter on each.
 keyword:[D({EYE:'vec3(.0,-3.6,6.2)',AIM:'vec3(0,-.05,0)',UP:'vec3(0,1,0)',LENS:'WL',FOCUS:'7.17',APER:'.05',SUN:'vec3(-.7,.65,.75)',SOFT:'.14',PACE:'.7',STEPS:'160'}),`
 vec2 grid(){return vec2(mod(floor(WA.x-.6+.5),2.),mod(floor(WA.y-.6+.5),2.))*.5+.5;}
 vec2 cell(vec2 p){vec2 o=grid();return floor(p-o+.5)+o;}
 float up(vec2 c){float d=abs(tx(c));bool in0=abs(c.x)<WA.x*.5-.3&&abs(c.y)<WA.y*.5-.3;return in0?.16:.10*sin(c.x*1.7+c.y*2.3);}
 float key(vec3 q,float h){q.z-=h;float k=.415-.075*S(-.5,.45,q.z);vec2 e=abs(q.xy)-k+.19;float f=length(max(e,0.))+min(max(e.x,e.y),0.)-.19;float top=q.z-.42-.16*dot(q.xy,q.xy);vec2 w=vec2(f,top)+.07;return min(max(w.x,w.y),0.)+length(max(w,0.))-.07;}
 vec2 map(vec3 p){vec2 c=cell(p.xy);float d=key(p-vec3(c,0),up(c));vec2 s=sign(p.xy-c);d=min(d,key(p-vec3(c+vec2(s.x,0),0),up(c+vec2(s.x,0))));d=min(d,key(p-vec3(c+vec2(0,s.y),0),up(c+vec2(0,s.y))));return U(vec2(p.z+.45,0.),vec2(d*.9,1.));}`,`
 Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(K*.7,.2,.5,0.,1.);vec2 c=cell(p.xy);bool in0=abs(c.x)<WA.x*.5-.3&&abs(c.y)<WA.y*.5-.3;float r=hs(c+4.);vec3 k=in0?A:r<.42?G:r<.62?B:r<.82?C:K;if(in0&&n.z>.5)k=mix(k,vec3(.99,.97,.93),S(.008,-.008,tx(p.xy)));return Mt(k,.7,.22,.0,1.);}`],
 // A row of turned wooden totems.
 totem:[D({EYE:'vec3(0,1.75,8.6)',AIM:'vec3(0,1.45,0)',LENS:'2.75',FOCUS:'8.6',APER:'.03',FAR:'26.',PACE:'.8'}),`
 float one(vec3 p,float id,out float m){float y=0.,d=9.;m=1.;for(int j=0;j<5;j++){float a=hs(vec2(id,float(j)+.5)),b=hs(vec2(id+7.,float(j)*3.+1.));if(j>2&&hs(vec2(id,9.))*2.<float(j)-2.)break;float h=.22+.26*a,r=.26+.24*b;vec3 q=p-vec3(0,y+h,0);float t=floor(hs(vec2(id*3.+2.,float(j)))*5.);float e;
   if(t<1.)e=cyl(q,r,h,.05);else if(t<2.){r=min(r,.5);h=r*.92;q=p-vec3(0,y+h,0);e=length(q)-r;}else if(t<3.)e=(cyl(q,mix(r,.12,S(-h,h,q.y)),h,.03))*.85;else if(t<4.){h*=.45;q=p-vec3(0,y+h,0);e=cyl(q,.5,h,h*.95);}else e=(cyl(q,.2+.22*S(.0,1.,abs(q.y)/h),h,.03))*.75;
   if(e<d){d=e;m=1.+float(j)+10.*mod(id+20.,9.);}y+=2.*h-.012;}return d;}
 vec2 map(vec3 p){float r=1.6;vec2 g=vec2(p.y,p.z+3.4);float fl=min(g.x,g.y);if(g.x<r&&g.y<r)fl=r-length(r-g);vec2 h=vec2(fl,0.);float s=1.14;float i=clamp(floor(p.x/s+.5),-6.,6.);for(int k=0;k<2;k++){float j=clamp(i+(k==0?0.:sign(p.x-i*s)),-6.,6.);float m;float d=one(p-vec3(j*s,0,.35*sin(j*2.3)),j,m);h=U(h,vec2(d,m));}return h;}`,`
 Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.1,.5,0.,1.);float r=hs(vec2(i,3.3));float an=atan(n.z,n.x);float gr=fb(vec3(p.x*7.+r*30.,p.y*1.4,p.z*7.));vec3 w=mix(vec3(.84,.62,.38),vec3(.55,.33,.17),S(.3,.7,gr));vec3 c=r<.24?w:r<.44?A:r<.62?B:r<.80?C:K;if(r>=.24)c*=1.-.14*S(.45,.6,gr);float st=hs(vec2(i,8.));if(st<.22&&r>=.24)c=mix(c,vec3(.97,.94,.88),step(.5,fract(p.y*7.)));return Mt(c,.7,.2,0.,1.);}`],
 // Translucent gummy & frosted jelly candy cluster.
 gummy:[D({EYE:'vec3(0,2.45,5.1)',AIM:'vec3(0,.66,0)',LENS:'2.75',FOCUS:'5.4',APER:'.028',SUN:'vec3(-.55,.88,.55)',SOFT:'.17',SUNC:'vec3(2.3,2.16,1.98)',SKY:'.66',BOUNCE:'5',PACE:'.74',STEPS:'170',CUT:'.5'}),`
 float sw(vec3 p,float y0,float z0,float r){vec2 q=vec2(p.y-y0,p.z-z0);float d=min(q.x,q.y);if(q.x<r&&q.y<r)d=r-length(r-q);return d;}
 float gclov(vec3 q){q.y*=1.32;float d=9.;for(int i=0;i<4;i++){float a=float(i)*1.5708+.7854;d=sm(d,length(q-vec3(cos(a)*.29,0.,sin(a)*.29))-.31,.18);}return d*.74;}
 float gtor(vec3 q,float R0,float r0){return length(vec2(length(q.xz)-R0,q.y))-r0;}
 float gstar(vec3 q){float a=atan(q.z,q.x),r=length(q.xz),w=.45+.11*cos(a*5.);vec2 e=vec2(r-w,abs(q.y)-.15)+.14;return (min(max(e.x,e.y),0.)+length(max(e,0.))-.14)*.72;}
 vec2 map(vec3 p){vec2 h=vec2(sw(p,0.,-3.5,1.8),0.);int md=int(mod(floor(P*5.+.01),4.));vec3 q=p;q.xz=r2(P*.9)*q.xz;
  if(md==0){
   vec3 a=q-vec3(-.1,.31,.05);a.xy=r2(.06)*a.xy;h=U(h,vec2(gtor(a,.66,.29),1.));
   vec3 b=q-vec3(-.48,.82,-.18);b.xy=r2(-.42)*b.xy;b.yz=r2(.32)*b.yz;h=U(h,vec2(gclov(b),2.));
   vec3 c=q-vec3(.68,.50,.48);c.yz=r2(.72)*c.yz;c.xz=r2(-.35)*c.xz;h=U(h,vec2(gstar(c),3.));
   vec3 d=q-vec3(.42,1.02,-.24);d.xy=r2(.58)*d.xy;d.xz=r2(.4)*d.xz;h=U(h,vec2(cap(d,vec3(-.36,0,0),vec3(.36,0,0),.25),4.));
   vec3 e=q-vec3(-.84,.32,.66);e.xz=r2(.5)*e.xz;h=U(h,vec2(box(e,vec3(.31),.16),2.));
  }else if(md==1){
   vec3 a=q-vec3(0.,.30,0.);h=U(h,vec2(gtor(a,.70,.29),2.));
   vec3 b=q-vec3(0.,.84,-.05);b.xy=r2(.18)*b.xy;h=U(h,vec2(gtor(b,.52,.25),1.));
   vec3 c=q-vec3(.02,1.38,.08);c.yz=r2(.92)*c.yz;h=U(h,vec2(gstar(c),3.));
   vec3 d=q-vec3(-.85,.34,.45);d.xy=r2(-.35)*d.xy;h=U(h,vec2(cap(d,vec3(-.32,0,0),vec3(.32,0,0),.24),4.));
   vec3 e=q-vec3(.88,.34,.38);e.xy=r2(.4)*e.xy;h=U(h,vec2(gclov(e*1.15)/1.15,1.));
  }else if(md==2){
   vec3 a=q-vec3(-.28,.64,-.12);a.yz=r2(1.08)*a.yz;a.xz=r2(.25)*a.xz;h=U(h,vec2(gclov(a*.88)/.88,1.));
   vec3 b=q-vec3(.62,.42,.28);b.xy=r2(-.52)*b.xy;h=U(h,vec2(gtor(b,.56,.25),3.));
   vec3 c=q-vec3(.12,1.22,.16);c.xy=r2(-.28)*c.xy;h=U(h,vec2(cap(c,vec3(-.38,0,0),vec3(.38,0,0),.25),2.));
   vec3 d=q-vec3(-.78,.31,.58);d.xz=r2(.6)*d.xz;h=U(h,vec2(box(d,vec3(.30),.15),4.));
  }else{
   vec3 a=q-vec3(0.,.66,-.08);a.yz=r2(1.12)*a.yz;h=U(h,vec2(gstar(a*.82)/.82,3.));
   vec3 b=q-vec3(-.66,.32,.46);b.xy=r2(.3)*b.xy;h=U(h,vec2(gtor(b,.52,.24),1.));
   vec3 c=q-vec3(.68,.35,.42);c.xy=r2(-.4)*c.xy;h=U(h,vec2(gclov(c*1.05)/1.05,2.));
   vec3 d=q-vec3(.04,1.36,.12);d.xz=r2(.45)*d.xz;h=U(h,vec2(box(d,vec3(.32),.16),4.));
  }
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.12,.32,0.,1.);vec3 b=i<1.5?A:i<2.5?B:i<3.5?C:K;float rim=pow(1.-clamp(abs(dot(n,vec3(0.,.38,.92))),0.,1.),1.5);vec3 col=mix(b,min(b*vec3(1.22,1.15,1.08)+.08,vec3(1.)),rim*.58);return Mt(col,1.35,.028,0.,1.);}`],
 // Glossy poured-lacquer continuous sculptural loop / arch / knot.
 tubeloop:[D({EYE:'vec3(1.35,1.72,5.3)',AIM:'vec3(0,.95,0)',LENS:'2.72',FOCUS:'5.6',APER:'.024',SUN:'vec3(-.65,.85,.52)',SOFT:'.14',SUNC:'vec3(2.3,2.16,1.98)',SKY:'.66',BOUNCE:'5',PACE:'.74',STEPS:'175',CUT:'.5'}),`
 float sw(vec3 p,float y0,float z0,float r){vec2 q=vec2(p.y-y0,p.z-z0);float d=min(q.x,q.y);if(q.x<r&&q.y<r)d=r-length(r-q);return d;}
 vec2 map(vec3 p){vec2 h=vec2(sw(p,0.,-3.6,1.8),0.);int md=int(mod(floor(P*5.+.01),4.));vec3 q=p;q.xz=r2(P*.75)*q.xz;
  if(md==0){
   float r=.245;
   vec3 s=vec3(abs(q.x),q.y,q.z);
   float d=cap(s,vec3(.78,.245,.46),vec3(.78,.82,.46),r);
   d=sm(d,cap(s,vec3(.78,.82,.46),vec3(.74,.86,-.48),r),.16);
   d=sm(d,cap(s,vec3(.74,.86,-.48),vec3(.74,.245,-.48),r),.16);
   d=sm(d,cap(s,vec3(.78,.245,.46),vec3(.74,.245,-.48),r),.15);
   d=sm(d,cap(s,vec3(.74,.86,-.48),vec3(.62,1.66,-.34),r),.16);
   d=sm(d,cap(q,vec3(-.62,1.66,-.34),vec3(.62,1.66,-.34),r),.20);
   d=sm(d,cap(q,vec3(-.78,.82,.46),vec3(.78,.82,.46),r),.16);
   h=U(h,vec2(d,1.));
   h=U(h,vec2(length(q-vec3(0.,1.24,.14))-.36,2.));
  }else if(md==1){
   vec3 k=q-vec3(0.,1.04,0.);
   vec3 a=k;a.xy=r2(.52)*a.xy;float d1=length(vec2(length(a.xy)-.74,a.z))-.24;
   vec3 b=k;b.yz=r2(1.05)*b.yz;b.xz=r2(.4)*b.xz;float d2=length(vec2(length(b.xy)-.74,b.z))-.24;
   vec3 c=k;c.xz=r2(1.18)*c.xz;c.yz=r2(.35)*c.yz;float d3=length(vec2(length(c.xy)-.74,c.z))-.24;
   h=U(h,vec2(sm(sm(d1,d2,.14),d3,.14),1.));
   h=U(h,vec2(length(k)-.38,2.));
  }else if(md==2){
   vec3 a=q-vec3(0.,.25,0.);h=U(h,vec2(length(vec2(length(a.xz)-.80,a.y))-.24,1.));
   vec3 b=q-vec3(.08,.74,.02);b.xy=r2(.18)*b.xy;h=U(h,vec2(length(vec2(length(b.xz)-.62,b.y))-.23,2.));
   vec3 c=q-vec3(-.06,1.22,-.04);c.xy=r2(-.22)*c.xy;h=U(h,vec2(length(vec2(length(c.xz)-.44,c.y))-.21,4.));
   h=U(h,vec2(length(q-vec3(.04,1.66,.02))-.30,3.));
  }else{
   float d1=9.,d2=9.;
   for(int i=0;i<12;i++){float f0=-1.12+float(i)*.186,f1=f0+.186;
    vec3 p0=vec3(f0,.24+1.35*pow(max(0.,1.-pow(f0/1.12,2.)),.65),.28*sin(f0*2.2));
    vec3 p1=vec3(f1,.24+1.35*pow(max(0.,1.-pow(f1/1.12,2.)),.65),.28*sin(f1*2.2));
    d1=min(d1,cap(q,p0,p1,.22));
    vec3 r0=vec3(f0*.76,.22+.98*pow(max(0.,1.-pow(f0/1.12,2.)),.65),-.32*sin(f0*2.2));
    vec3 r1=vec3(f1*.76,.22+.98*pow(max(0.,1.-pow(f1/1.12,2.)),.65),-.32*sin(f1*2.2));
    d2=min(d2,cap(q,r0,r1,.18));}
   h=U(h,vec2(d1,1.));h=U(h,vec2(d2,2.));
   h=U(h,vec2(length(q-vec3(0.,.42,.08))-.34,3.));
  }
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.10,.38,0.,1.);if(i<1.5)return Mt(A,1.35,.024,0.,1.);if(i<2.5)return Mt(B,1.25,.028,0.,1.);if(i<3.5)return Mt(vec3(.82,.85,.90),2.4,.06,0.,1.);return Mt(C,1.25,.028,0.,1.);}`],
 // Playful glossy vinyl + soft matte clay balancing blob totems.
 cuddle:[D({EYE:'vec3(0,1.72,5.45)',AIM:'vec3(0,1.02,0)',LENS:'2.75',FOCUS:'5.6',APER:'.028',SUN:'vec3(-.6,.82,.55)',SOFT:'.17',SUNC:'vec3(2.3,2.16,1.98)',SKY:'.66',BOUNCE:'5',PACE:'.74',STEPS:'170',CUT:'.5'}),`
 float sw(vec3 p,float y0,float z0,float r){vec2 q=vec2(p.y-y0,p.z-z0);float d=min(q.x,q.y);if(q.x<r&&q.y<r)d=r-length(r-q);return d;}
 vec2 map(vec3 p){vec2 h=vec2(sw(p,0.,-3.6,1.8),0.);int md=int(mod(floor(P*5.+.01),4.));vec3 q=p;q.xz=r2(P*.7)*q.xz;
  h=U(h,vec2(cyl(q-vec3(0.,.20,0.),1.08,.20,.10),5.));
  if(md==0){
   vec3 a=q-vec3(-.36,.95,-.08);a.xy=r2(-.16)*a.xy;float bean=sm(cap(a,vec3(0.,-.38,0.),vec3(0.,.42,0.),.36),ell(a-vec3(.04,.38,0.),vec3(.34,.36,.34)),.18);
   h=U(h,vec2(bean*.85,1.));
   vec3 b=q-vec3(.34,.74,.14);b.xy=r2(.22)*b.xy;float pal=sm(length(b-vec3(0.,-.04,0.))-.40,length(b-vec3(.02,.42,0.))-.24,.26);
   h=U(h,vec2(pal,2.));
   vec3 c=q-vec3(-.06,.60,.52);h=U(h,vec2(ell(c,vec3(.34,.26,.30))*.78,3.));
   h=U(h,vec2(length(q-vec3(-.26,1.86,-.04))-.21,4.));
  }else if(md==1){
   vec3 a=q-vec3(0.,.42,0.);float ar=length(a.xy)-.68;vec2 w=vec2(abs(ar)-.16,abs(a.z)-.24)+.07;float ad=max(min(max(w.x,w.y),0.)+length(max(w,0.))-.07,-a.y);
   h=U(h,vec2(ad,1.));
   vec3 b=q-vec3(0.,1.42,0.);b.xy=r2(-.16)*b.xy;h=U(h,vec2(cap(b,vec3(-.62,0,0),vec3(.62,0,0),.20),2.));
   h=U(h,vec2(length(q-vec3(-.46,1.76,0.))-.24,3.));
   h=U(h,vec2(length(q-vec3(.50,1.58,0.))-.20,4.));
  }else if(md==2){
   vec3 a=q-vec3(0.,.74,0.);float fl=.46+.032*cos(atan(a.z,a.x)*12.);h=U(h,vec2(cyl(a,fl,.36,.07)*.8,1.));
   h=U(h,vec2(length(vec2(length(q.xz)-.52,q.y-1.26))-.19,2.));
   vec3 c=q-vec3(0.,1.56,0.);float sc=.46+.07*cos(atan(c.z,c.x)*7.);h=U(h,vec2(cyl(c,sc,.14,.07)*.75,3.));
   h=U(h,vec2(length(q-vec3(0.,1.96,0.))-.28,4.));
  }else{
   vec3 a=q-vec3(0.,.64,0.);h=U(h,vec2(box(a,vec3(.56,.26,.46),.18),3.));
   vec3 b=q-vec3(0.,1.28,0.);b.xy=r2(.18)*b.xy;float cr=max(cyl(b.xzy,.62,.20,.08),-(length(b-vec3(0.,.36,0.))-.46));
   h=U(h,vec2(cr*.85,1.));
   h=U(h,vec2(length(q-vec3(-.06,1.56,0.))-.36,2.));
   h=U(h,vec2(length(q-vec3(.66,.60,.36))-.20,4.));
  }
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.08,.44,0.,1.);if(i>4.5)return Mt(mix(G,vec3(.99,.98,.96),.48),.14,.52,.003,24.);if(i<1.5)return Mt(A,.42,.28,0.,1.);if(i<2.5)return Mt(B,1.35,.025,0.,1.);if(i<3.5)return Mt(C,1.25,.03,0.,1.);return Mt(K,1.3,.025,0.,1.);}`],
 // Puffy seamed vinyl 6-petal blossom / star / quilted clover floating sculpture.
 cushion:[D({EYE:'vec3(0,.32,5.2)',AIM:'vec3(0,.02,0)',LENS:'2.75',FOCUS:'5.2',APER:'.02',SUN:'vec3(-.6,.78,.62)',SOFT:'.14',SUNC:'vec3(2.3,2.16,1.98)',SKY:'.68',BOUNCE:'5',PACE:'.70',STEPS:'175',CUT:'.5'}),`
 float sw(vec3 p,float y0,float z0,float r){vec2 q=vec2(p.y-y0,p.z-z0);float d=min(q.x,q.y);if(q.x<r&&q.y<r)d=r-length(r-q);return d;}
 vec2 map(vec3 p){vec2 h=vec2(sw(p,-1.65,-3.3,1.8),0.);int md=int(mod(floor(P*5.+.01),3.));vec3 q=p-vec3(0.,.06,0.);q.yz=r2(-.14)*q.yz;q.xz=r2(.18+P*.55)*q.xz;
  if(md==0){
   float d=9.;
   for(int i=0;i<6;i++){float a=float(i)*1.0472+.26;vec3 u=q;u.xy=r2(-a)*u.xy;u.z-=.06*u.x*u.x;d=sm(d,ell(u-vec3(.58,0.,0.),vec3(.57,.40,.37)),.14);}
   float an=atan(q.y,q.x)-.26,r=length(q.xy);
   d+=.026*exp(-15.*abs(sin(an*3.)))*S(.24,.92,r);
   h=U(h,vec2(d*.75,1.));
   h=U(h,vec2(ell(q-vec3(0.,0.,.24),vec3(.38,.38,.27))*.8,2.));
   h=U(h,vec2(length(vec2(length(q.xy)-.39,q.z-.22))-.06,3.));
  }else if(md==1){
   float a=atan(q.y,q.x)+.314,r=length(q.xy),R0=.94+.30*cos(a*5.);
   float dom=.48*sqrt(max(.02,1.-min(1.,pow(r/R0,1.7))));
   vec2 w=vec2(r-R0,abs(q.z)-dom)+.16;float d=min(max(w.x,w.y),0.)+length(max(w,0.))-.16;
   d+=.022*exp(-16.*abs(sin((a-.314)*2.5)))*S(.2,.95,r);
   h=U(h,vec2(d*.68,1.));
   h=U(h,vec2(length(q-vec3(0.,0.,.34))-.30,2.));
  }else{
   float d=9.;
   for(int i=0;i<4;i++){float a=float(i)*1.5708+.7854;vec3 u=q-vec3(cos(a)*.46,sin(a)*.46,0.);d=sm(d,ell(u,vec3(.54,.54,.36)),.18);}
   d=max(d,-(length(q-vec3(0.,0.,.48))-.34));
   h=U(h,vec2(d*.75,1.));
   h=U(h,vec2(length(q-vec3(0.,0.,.22))-.28,2.));
   h=U(h,vec2(length(vec2(length(q.xy)-.31,q.z-.18))-.055,3.));
  }
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.08,.40,0.,1.);vec3 b=i<1.5?A:i<2.5?B:C;float rim=pow(1.-clamp(abs(n.z),0.,1.),1.6);vec3 c=mix(b,min(b*1.12+.05,vec3(1.)),rim*.32);return Mt(c,i<1.5?1.38:1.28,i<1.5?.024:.028,0.,1.);}`],
 // Kiln-fired glossy porcelain wavy arch & double-loop vessel with organic glaze pools.
 glaze:[D({EYE:'vec3(.38,1.78,5.45)',AIM:'vec3(0,.98,0)',LENS:'2.75',FOCUS:'5.6',APER:'.026',SUN:'vec3(-.62,.82,.56)',SOFT:'.14',SUNC:'vec3(2.28,2.16,1.98)',SKY:'.64',BOUNCE:'5',PACE:'.72',STEPS:'175',CUT:'.5'}),`
 float sw(vec3 p,float y0,float z0,float r){vec2 q=vec2(p.y-y0,p.z-z0);float d=min(q.x,q.y);if(q.x<r&&q.y<r)d=r-length(r-q);return d;}
 float arch(vec3 q,float W,float H,float r,float wv){vec2 c=vec2(abs(q.x),q.y);float d=c.y>H?length(vec2(length(vec2(q.x,q.y-H))-W,q.z)):length(vec2(c.x-W,q.z));d=max(d,-q.y);float ph=c.y>H?atan(q.y-H,q.x)*3.5:q.y*4.5;return (d-(r+wv*sin(ph)))*.82;}
 vec2 map(vec3 p){vec2 h=vec2(sw(p,0.,-3.6,1.8),0.);int md=int(mod(floor(P*5.+.01),4.));vec3 q=p;q.xz=r2(P*.7)*q.xz;
  if(md==0){
   h=U(h,vec2(arch(q-vec3(0.,0.,-.10),.80,.96,.25,.028),1.));
   vec3 b=q-vec3(.12,0.,.34);b.xz=r2(-.22)*b.xz;
   h=U(h,vec2(arch(b,.46,.52,.16,.0),2.));
   h=U(h,vec2(length(q-vec3(-.54,.32,.56))-.32,3.));
   h=U(h,vec2(length(q-vec3(.02,.22,.72))-.22,4.));
  }else if(md==1){
   vec3 a=q-vec3(0.,.86,0.);float pr=.48+.16*sin(a.y*3.4+.2)-.08*S(.35,.85,a.y);
   float body=max(cyl(a,pr,.84,.09),-(length(a-vec3(0.,.95,0.))-.34));
   vec3 s=vec3(abs(q.x)-.66,q.y-.92,q.z);
   float ear=length(vec2(length(s.xy)-.38,s.z))-.145;
   h=U(h,vec2(sm(body*.78,ear,.14),1.));
   h=U(h,vec2(length(q-vec3(.0,1.76,0.))-.28,2.));
   h=U(h,vec2(length(q-vec3(.30,1.62,.20))-.20,3.));
   h=U(h,vec2(length(q-vec3(-.28,1.66,.16))-.18,4.));
  }else if(md==2){
   vec3 a=q-vec3(-.24,.78,-.20);a.xz=r2(.18)*a.xz;float fa=atan(a.y,a.x);
   float r1=.82+.07*cos(fa*10.);vec2 w1=vec2(length(a.xy)-r1,abs(a.z)-.14)+.06;float d1=max(min(max(w1.x,w1.y),0.)+length(max(w1,0.))-.06,-(a.y+.76));
   h=U(h,vec2(d1*.74,1.));
   vec3 b=q-vec3(.44,.56,.26);b.xz=r2(-.26)*b.xz;float fb0=atan(b.y,b.x);
   float r20=.58+.05*cos(fb0*8.);vec2 w2=vec2(length(b.xy)-r20,abs(b.z)-.13)+.05;float d2=max(min(max(w2.x,w2.y),0.)+length(max(w2,0.))-.05,-(b.y+.54));
   h=U(h,vec2(d2*.76,2.));
   h=U(h,vec2(length(q-vec3(-.58,.28,.46))-.28,3.));
  }else{
   vec3 a=q-vec3(0.,.74,0.);float bw=max(length(a*vec3(1.,1.3,1.))-.88,a.y-.16);bw=max(bw,-(length((a-vec3(0.,.18,0.))*vec3(1.,1.3,1.))-.74));
   float ft=cyl(q-vec3(0.,.18,0.),.42,.18,.06);
   h=U(h,vec2(sm(bw*.8,ft,.12),1.));
   h=U(h,vec2(ell(q-vec3(-.30,.86,.10),vec3(.28,.22,.24))*.8,2.));
   h=U(h,vec2(ell(q-vec3(.28,.90,-.04),vec3(.30,.24,.26))*.8,3.));
   h=U(h,vec2(ell(q-vec3(.02,1.16,.14),vec3(.25,.20,.22))*.8,4.));
  }
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.10,.38,0.,1.);if(i<1.5){float sp=S(.50,.55,fb(p*2.0+vec3(P*3.,1.7,0.)));float rp=S(.14,.0,abs(p.y-1.64)-.16+.14*fb(p*3.));vec3 c=mix(vec3(.98,.96,.91),A,max(sp,rp*.85));return Mt(c,1.35,.026,0.,1.);}if(i<2.5)return Mt(B,1.3,.028,0.,1.);if(i<3.5)return Mt(C,1.25,.03,0.,1.);return Mt(A,1.38,.024,0.,1.);}`],
 // Soft tufted wool-felt squircle cushions & stacked felt pillows with peach-fuzz rim sheen.
 plush:[D({EYE:'vec3(0,1.88,5.35)',AIM:'vec3(0,.88,0)',LENS:'2.75',FOCUS:'5.5',APER:'.026',SUN:'vec3(-.6,.85,.52)',SOFT:'.20',SUNC:'vec3(2.3,2.16,1.98)',SKY:'.68',BOUNCE:'5',PACE:'.74',STEPS:'170',CUT:'.5'}),`
 float sw(vec3 p,float y0,float z0,float r){vec2 q=vec2(p.y-y0,p.z-z0);float d=min(q.x,q.y);if(q.x<r&&q.y<r)d=r-length(r-q);return d;}
 float pil(vec3 q,vec3 b,float r){float d=box(q,b,r);d-=.07*cos(clamp(q.x/b.x,-1.5,1.5))*cos(clamp(q.z/b.z,-1.5,1.5));return d*.82;}
 vec2 map(vec3 p){vec2 h=vec2(sw(p,0.,-3.6,1.8),0.);int md=int(mod(floor(P*5.+.01),4.));vec3 q=p;q.xz=r2(P*.65)*q.xz;
  if(md==0){
   vec3 a=q-vec3(0.,.38,0.);a.xz=r2(.12)*a.xz;h=U(h,vec2(pil(a,vec3(.96,.36,.90),.32),1.));
   vec3 b=q-vec3(.04,1.02,-.02);b.xz=r2(-.26)*b.xz;b.xy=r2(.06)*b.xy;h=U(h,vec2(pil(b,vec3(.76,.32,.72),.29),2.));
   h=U(h,vec2(length(q-vec3(.02,1.62,.02))-.34,3.));
   h=U(h,vec2(length(q-vec3(-.62,.62,.62))-.19,4.));
  }else if(md==1){
   vec3 a=q-vec3(0.,.40,0.);float an=atan(a.z,a.x);float d=length(vec2(length(a.xz)-.76,a.y))-.39+.015*abs(sin(an*8.));
   h=U(h,vec2(d*.84,1.));
   h=U(h,vec2(length(q-vec3(0.,.74,0.))-.49,3.));
   h=U(h,vec2(length(q-vec3(.88,.24,.88))-.24,4.));
  }else if(md==2){
   vec3 a=q-vec3(0.,.96,-.06);a.yz=r2(-.12)*a.yz;
   float d=box(a,vec3(.94,.94,.34),.32)-.06*cos(clamp(a.x*1.2,-1.5,1.5))*cos(clamp(a.y*1.2,-1.5,1.5));
   float cl=9.;for(int i=0;i<4;i++){float an=float(i)*1.5708+.7854;cl=sm(cl,length(a-vec3(cos(an)*.26,sin(an)*.26,.34))-.22,.12);}
   d=max(d,-cl);
   h=U(h,vec2(d*.78,1.));
   h=U(h,vec2(length(a-vec3(0.,0.,.24))-.20,3.));
   h=U(h,vec2(ell(q-vec3(.84,.30,.46),vec3(.36,.28,.32))*.8,2.));
  }else{
   vec3 a=q-vec3(-.46,.35,0.);a.xz=r2(.2)*a.xz;h=U(h,vec2(cap(a,vec3(0.,0.,-.52),vec3(0.,0.,.52),.34),1.));
   vec3 b=q-vec3(.48,.35,.04);b.xz=r2(-.18)*b.xz;h=U(h,vec2(cap(b,vec3(0.,0.,-.50),vec3(0.,0.,.50),.34),2.));
   vec3 c=q-vec3(0.,.94,0.);c.xz=r2(.35)*c.xz;h=U(h,vec2(cap(c,vec3(-.50,0.,0.),vec3(.50,0.,0.),.33),1.));
   h=U(h,vec2(length(q-vec3(.02,1.52,.04))-.29,3.));
  }
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.06,.46,0.,1.);if(i<2.5){vec3 b=i<1.5?A:B;float fz=pow(1.-clamp(abs(dot(n,normalize(EYE-p))),0.,1.),1.7);vec3 c=mix(b,min(b*1.18+.07,vec3(1.)),fz*.55);return Mt(c,.08,.82,.010,72.);}if(i<3.5)return Mt(C,1.35,.024,0.,1.);return Mt(K,1.3,.026,0.,1.);}`],
 // Scalloped piped-buttercream celebration cake on glossy porcelain pedestal with candy cherries.
 frostcake:[D({EYE:'vec3(0,2.22,5.75)',AIM:'vec3(0,1.14,0)',LENS:'2.65',FOCUS:'5.9',APER:'.028',SUN:'vec3(-.6,.85,.52)',SOFT:'.15',SUNC:'vec3(2.3,2.16,1.98)',SKY:'.66',BOUNCE:'5',PACE:'.74',STEPS:'175',CUT:'.5'}),`
 float sw(vec3 p,float y0,float z0,float r){vec2 q=vec2(p.y-y0,p.z-z0);float d=min(q.x,q.y);if(q.x<r&&q.y<r)d=r-length(r-q);return d;}
 float ring(vec3 q,float R0,float y0,float n,float r0){float s=6.28318/n,a=mod(atan(q.z,q.x)+3.14159,s)-s*.5;vec3 u=vec3(length(q.xz)*cos(a)-R0,q.y-y0,length(q.xz)*sin(a));return ell(u,vec3(r0,r0*1.08,r0*1.18))*.8;}
 vec2 map(vec3 p){vec2 h=vec2(sw(p,0.,-3.6,1.8),0.);int md=int(mod(floor(P*5.+.01),3.));vec3 q=p;q.xz=r2(P*.7)*q.xz;
  float st=sm(cyl(q-vec3(0.,.44,0.),1.38,.055,.045),cyl(q-vec3(0.,.22,0.),.34+.26*pow(abs(q.y/.22-1.),1.5),.22,.05),.09);
  h=U(h,vec2(st*.85,5.));
  if(md==0){
   h=U(h,vec2(cyl(q-vec3(0.,.84,0.),1.04,.36,.09),1.));
   h=U(h,vec2(cyl(q-vec3(0.,1.48,0.),.68,.28,.08),2.));
   float pip=min(ring(q,1.06,.56,18.,.105),min(ring(q,1.00,1.20,18.,.095),ring(q,.64,1.76,14.,.09)));
   h=U(h,vec2(pip,3.));
   for(int i=0;i<6;i++){float a=float(i)*1.0472+.3;h=U(h,vec2(length(q-vec3(cos(a)*.84,1.31,sin(a)*.84))-.125,4.));}
   h=U(h,vec2(length(q-vec3(0.,1.93,0.))-.175,4.));
   h=U(h,vec2(cap(q,vec3(0.,2.06,0.),vec3(.14,2.38,.04),.018),6.));
  }else if(md==1){
   float r0=1.10+.055*cos(atan(q.z,q.x)*16.);h=U(h,vec2(cyl(q-vec3(0.,.84,0.),r0,.35,.09)*.78,1.));
   h=U(h,vec2(min(ring(q,1.02,1.22,16.,.11),ring(q,.56,1.28,10.,.10)),3.));
   for(int i=0;i<7;i++){float a=float(i)*.8976;h=U(h,vec2(length(q-vec3(cos(a)*.78,1.36,sin(a)*.78))-.13,4.));}
   h=U(h,vec2(length(q-vec3(0.,1.44,0.))-.18,4.));
   h=U(h,vec2(cap(q,vec3(0.,1.58,0.),vec3(.14,1.90,.04),.018),6.));
  }else{
   float dm=max(ell(q-vec3(0.,.54,0.),vec3(1.06,1.04,1.06)),-(q.y-.48));
   h=U(h,vec2(dm*.8,1.));
   h=U(h,vec2(ring(q,1.08,.58,18.,.105),3.));
   h=U(h,vec2(length(q-vec3(-.15,1.68,.06))-.15,4.));
   h=U(h,vec2(length(q-vec3(.16,1.66,-.04))-.14,4.));
   h=U(h,vec2(length(q-vec3(0.,1.86,.0))-.16,4.));
   h=U(h,vec2(cap(q,vec3(0.,1.98,0.),vec3(.14,2.30,.04),.018),6.));
  }
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.08,.38,0.,1.);if(i<1.5){int md=int(mod(floor(P*5.+.01),3.));if(md==2)return Mt(A,1.4,.024,0.,1.);return Mt(A,.35,.32,.002,22.);}if(i<2.5)return Mt(B,.32,.35,.002,22.);if(i<3.5)return Mt(mix(C,vec3(1.,.98,.94),.55),.30,.38,.003,28.);if(i<4.5)return Mt(vec3(.82,.05,.13),1.45,.02,0.,1.);if(i<5.5)return Mt(vec3(.97,.96,.93),1.25,.026,0.,1.);return Mt(vec3(.24,.42,.16),.5,.25,0.,1.);}`],
 // Glossy concentric squircle rings, 7-ray vinyl sun charm, ribbed glossy orb & floating medallions.
 orbtype:[D({EYE:'vec3(0,.38,5.35)',AIM:'vec3(0,.04,0)',LENS:'2.65',FOCUS:'5.4',APER:'.02',SUN:'vec3(-.65,.82,.55)',SOFT:'.12',SUNC:'vec3(2.3,2.16,1.98)',SKY:'.66',BOUNCE:'5',PACE:'.74',STEPS:'170',CUT:'.5'}),`
 float sw(vec3 p,float y0,float z0,float r){vec2 q=vec2(p.y-y0,p.z-z0);float d=min(q.x,q.y);if(q.x<r&&q.y<r)d=r-length(r-q);return d;}
 float sqr(vec3 q,float s,float r,float th){vec2 e=abs(q.xy)-s+r;float d2=abs(length(max(e,0.))+min(max(e.x,e.y),0.)-r)-th;vec2 w=vec2(d2,abs(q.z)-.14)+.09;return min(max(w.x,w.y),0.)+length(max(w,0.))-.09;}
 vec2 map(vec3 p){vec2 h=vec2(sw(p,-1.72,-3.4,1.8),0.);int md=int(mod(floor(P*5.+.01),4.));vec3 q=p-vec3(0.,.06,0.);q.xz=r2(.22+P*.6)*q.xz;q.yz=r2(-.14)*q.yz;
  if(md==0){
   h=U(h,vec2(sqr(q-vec3(0.,0.,-.16),1.16,.48,.09),1.));
   h=U(h,vec2(sqr(q,.78,.34,.085),2.));
   h=U(h,vec2(sqr(q-vec3(0.,0.,.16),.44,.20,.08),3.));
   h=U(h,vec2(length(q-vec3(0.,0.,.20))-.24,4.));
  }else if(md==1){
   vec3 s=q-vec3(0.,-.18,0.);float d=ell(s,vec3(.58,.58,.30));
   for(int i=0;i<7;i++){float a=float(i)*.8976;vec3 u=s;u.xy=r2(-a)*u.xy;d=sm(d,cap(u,vec3(.42,0.,0.),vec3(.88,0.,0.),.19),.09);}
   h=U(h,vec2(d*.8,1.));
   vec3 kr=q-vec3(0.,1.06,0.);kr.xz=r2(.45)*kr.xz;h=U(h,vec2(length(vec2(length(kr.xy)-.26,kr.z))-.065,4.));
   vec3 fb0=q-vec3(.46,.98,.08);fb0.xy=r2(-.5)*fb0.xy;h=U(h,vec2(cap(fb0,vec3(-.20,0.,0.),vec3(.20,0.,0.),.13),5.));
  }else if(md==2){
   float sp=length(q)-1.06;
   float g1=abs(q.y)-.045,g2=abs(q.x-.18*sin(q.y*2.4))-.045;
   float d=max(sp,-min(g1,g2));
   h=U(h,vec2(d*.82,1.));
   h=U(h,vec2(length(vec2(length(q.xz)-1.03,q.y))-.055,4.));
   h=U(h,vec2(length(q-vec3(1.16,.72,.28))-.28,2.));
   h=U(h,vec2(length(q-vec3(-1.12,-.64,.36))-.22,3.));
  }else{
   for(int i=0;i<5;i++){float f=float(i)-2.;vec3 u=q-vec3(f*.48,f*.30+.14*sin(f*1.8),-.14*abs(f));u.yz=r2(1.22)*u.yz;u.xz=r2(.35+f*.22)*u.xz;
    float cn=cyl(u,.46,.075,.04);cn=max(cn,-(cyl(u-vec3(0.,.065,0.),.32,.03,.015)));
    h=U(h,vec2(cn,1.+mod(float(i),3.)));
    h=U(h,vec2(length(u-vec3(0.,.06,0.))-.13,4.));}
  }
  return h;}`,`Mt mat(float i,vec3 p,vec3 n){if(i<.5)return Mt(G,.08,.40,0.,1.);if(i<1.5)return Mt(A,1.35,.024,0.,1.);if(i<2.5)return Mt(B,1.3,.026,0.,1.);if(i<3.5)return Mt(C,1.25,.028,0.,1.);if(i<4.5)return Mt(vec3(.78,.82,.88),2.4,.055,0.,1.);return Mt(K,1.6,.09,0.,1.);}`],
};
