//! Bundler proyek Remotion canvas -> satu JS untuk WKWebView.
//!
//! Manifest masuk sebagai JSON {"path":"isi teks",...}. Modul lokal
//! di-resolve rekursif dari src/index.ts(x); 'remotion'/'react' diganti
//! shim runtime di bawah; JSON di-inline. TS ringan di-strip dan JSX
//! diubah jadi panggilan __h() (nama h bisa ditimpa variabel proyek). Proyek three.js/@react-three/fiber/
//! @remotion/three didukung lewat vendor three 0.169.0 di app
//! (penanda /*c2v-three*/ di awal bundle); overlay DOM di-composite
//! manual dan capture JPEG supaya transfer dari WKWebView kecil.

use std::collections::HashMap;
use std::rc::Rc;

use crate::zip::json_escape;

// ---------------------------------------------------------------------
// Runtime shim (remotion + react minimal, deterministik per frame)
// ---------------------------------------------------------------------
const RUNTIME: &str = r#"
'use strict';
window.__frame=0;window.__config=null;window.__comp=null;window.__root=null;
window.__audioSrc=null;window.__hooks={};window.__hookStack=[];window.__effects=[];
window.__seqStack=[];window.__bundleError=window.__bundleError||null;window.__assets=window.__assets||{};
function __errText(e){var m=(e&&e.message)||String(e);var st=e&&e.stack?String(e.stack).split('\n').slice(0,4).join(' | '):'';
  return m+(st&&st.indexOf(m)<0?' @ '+st:(st?' @ '+st:''));}
window.__errText=__errText;
window.__assetImages={};
try{Object.keys(window.__assets).forEach(function(k){
  if(String(window.__assets[k]).indexOf('data:image')!==0)return;
  var im=new Image();im.src=window.__assets[k];window.__assetImages[k]=im;
  window.__assetImages[window.__assets[k]]=im;});}catch(e){}
// FontFace url(font.ttf) relatif gagal di halaman app (about:blank):
// alihkan ke aset public/ tertanam (data URI) bila ada.
try{if(window.FontFace&&!window.__c2vFontPatched){window.__c2vFontPatched=true;
  var __OrigFF=window.FontFace;
  window.FontFace=function(family,source,desc){
    if(typeof source==='string'){
      var m=source.match(/url\(['"]?([^'")]+)['"]?\)/);
      if(m&&m[1].indexOf('data:')!==0){
        var a=window.__assets||{},base=m[1].split('/').pop();
        var uri=a[m[1]]||a[base];
        if(uri)source='url('+uri+')';
      }
    }
    return new __OrigFF(family,source,desc);};
  window.FontFace.prototype=__OrigFF.prototype;}}catch(e){}
// State async (mis. setOk setelah siapkan/font selesai) harus memicu
// render ulang frame preview terakhir, kalau tidak preview hitam
// sampai user menggeser scrubber.
window.__previewFrame=null;window.__rendering=false;window.__rerenderQueued=false;
// Vendor three memasang window.__THREE; proyek/mesin yang memakai
// global THREE (tanpa import / tanpa three.min.js lokal) harus jalan.
if(window.__THREE&&!window.THREE)window.THREE=window.__THREE;
// delayRender/continueRender: handle pending dicatat; __capture
// menunggu sampai kosong (frame awal tidak hitam), continueRender
// saat render tidak memicu rerender (anti loop tak berujung).
window.__delayHandles={};window.__delaySeq=0;window.__continueRerenders=0;
function __delayPending(){return Object.keys(window.__delayHandles);}
function __delayRender(label){
  var id=++window.__delaySeq;
  window.__delayHandles[id]={label:label===undefined?'':String(label),at:Date.now()};
  return id;}
function __continueRender(handle){
  if(handle===undefined||handle===null){
    // continueRender() tanpa handle: lepaskan semua (perilaku lama
    // proyek yang mengabaikan handle), tapi jangan rerender saat render.
    var had=__delayPending().length>0;window.__delayHandles={};
    if(had&&!window.__rendering)__queueRerender();return;}
  if(!(handle in window.__delayHandles))return;
  delete window.__delayHandles[handle];
  if(__delayPending().length===0&&!window.__rendering)__queueRerender();}
window.__pendingDelayCount=function(){return __delayPending().length;};
// Aset import: id unik per path; nilai dari __assets (path penuh,
// tanpa src//public/), basename hanya bila tidak ambigu.
function __assetValue(path){
  var a=window.__assets||{};
  var cands=[path,path.replace(/^src\//,''),path.replace(/^public\//,''),
    'public/'+path.replace(/^public\//,'')];
  for(var i=0;i<cands.length;i++)if(a[cands[i]])return a[cands[i]];
  var base=String(path).split('/').pop(),vals={};
  Object.keys(a).forEach(function(k){
    if(k===base||k.slice(-base.length-1)==='/'+base)vals[a[k]]=k;});
  var uniq=Object.keys(vals);
  if(uniq.length===1)return uniq[0];
  if(uniq.length>1)throw new Error('Aset \''+path+'\' ambigu: ada beberapa file bernama \''+base+'\' di ZIP; pindahkan aset ini ke public/ dengan path unik atau ganti nama salah satunya');
  throw new Error('Aset \''+path+'\' tidak ditemukan di ZIP (tidak ada di __assets). Pindahkan file ke public/ (staticFile) atau pastikan file ikut ter-zip; import aset dari src/ hanya jalan bila file-nya tersedia sebagai aset public');}
function __decorateClass(decorators,ctor){
  var result=ctor;
  decorators.forEach(function(d){
    if(typeof d!=='function')throw new Error('decorator class bukan fungsi: '+String(d));
    var r=d(result);if(r!==undefined&&r!==null)result=r;});
  return result;}
function __decorateMember(target,key,decorators){
  decorators.forEach(function(d){
    if(typeof d!=='function')throw new Error('decorator member \''+key+'\' bukan fungsi: '+String(d));
    var desc=Object.getOwnPropertyDescriptor(target,key);
    var r=d(target,key,desc);
    if(r&&typeof r==='object')Object.defineProperty(target,key,r);});}
var __importMeta={url:(typeof location!=='undefined'&&location.href)||'about:blank',
  env:{MODE:'production',DEV:false,PROD:true,SSR:false,BASE_URL:'/'},
  glob:function(){return{};},globEager:function(){return{};},
  resolve:function(spec){return String(spec);}};
function __dynImportExpr(value){
  if(typeof value==='string'&&(window.__modules&&__modules[value]||
     ['remotion','react','react-dom','react-dom/client','three',
      '@react-three/fiber','@remotion/three','@remotion/media-utils',
      '@remotion/google-fonts'].indexOf(value)>=0))
    return __dynImport(value);
  return Promise.reject(new Error('dynamic import non-literal \''+String(value)+'\' tidak bisa di-resolve saat bundle di HP; pakai string literal, mis. import(\'./Lazy\')'));}
function __queueRerender(){
  if(window.__previewFrame===null||window.__rerenderQueued)return;
  if(++window.__continueRerenders>50){
    window.__lastFrameError='rerender berantai >50x dihentikan (continueRender/setState loop?)';return;}
  window.__rerenderQueued=true;
  setTimeout(function(){window.__rerenderQueued=false;
    if(window.__previewFrame!==null&&!window.__rendering){
      try{window.__setFrame(window.__previewFrame);}catch(e){}}},0);
}
function __dynImport(id){try{return Promise.resolve(__require(id));}
  catch(e){return Promise.reject(new Error('dynamic import \''+id+'\': '+__errText(e)));}}
function __hook(init){
  var top=window.__hookStack[window.__hookStack.length-1];
  var key=top?top.path+'#'+(top.idx++):'root#0';
  if(!(key in window.__hooks))window.__hooks[key]=init();
  return window.__hooks[key];
}
var React={
  createElement:function(t,p){return __h(t,p,[].slice.call(arguments,2));},
  createRef:function(){return{current:null};},
  Fragment:'__fragment',
  useRef:function(init){return __hook(function(){return{current:init===undefined?null:init};});},
  useState:function(init){var s=__hook(function(){return{v:typeof init==='function'?init():init};});
    return [s.v,function(nv){var next=typeof nv==='function'?nv(s.v):nv;
      if(next!==s.v){s.v=next;__queueRerender();}}];},
  useMemo:function(fn,deps){var src=String(fn);var slot=__hook(function(){return{};});
    if(slot.src===src&&slot.deps&&deps&&slot.deps.length===deps.length&&
       slot.deps.every(function(d,i){return d===deps[i];}))return slot.val;
    slot.src=src;slot.deps=deps?deps.slice():null;slot.val=fn();return slot.val;},
  useCallback:function(fn){return fn;},
  useReducer:function(red,init,initFn){var s=__hook(function(){return{v:initFn?initFn(init):init};});
    return [s.v,function(a){s.v=red(s.v,a);}];},
  useImperativeHandle:function(ref,create){var v=create();if(typeof ref==='function')ref(v);
    else if(ref&&typeof ref==='object')ref.current=v;},
  useDebugValue:function(){},
  useId:function(){return __hook(function(){return ':c2v'+Math.floor(Math.random()*1e9)+':';});},
  useTransition:function(){return [false,function(fn){fn();}];},
  useDeferredValue:function(v){return v;},
  useSyncExternalStore:function(sub,get){return get();},
  useInsertionEffect:function(fn){fn();},
  startTransition:function(fn){fn();},
  Suspense:function(p){return p.children;},
  StrictMode:function(p){return p.children;},
  lazy:function(){return function(){throw new Error('React.lazy belum didukung di HP; import komponennya langsung');};},
  isValidElement:function(e){return !!(e&&typeof e==='object'&&(e.__vnode||e.nodeType||e.__composition));},
  cloneElement:function(el,props){
    if(el&&el.__vnode){var p={};for(var k in el.props)p[k]=el.props[k];
      for(var k2 in props)p[k2]=props[k2];
      return __h(el.tag,p,el.children);}
    return el;},
  useEffect:function(fn){window.__effects.push(fn);},
  useLayoutEffect:function(fn){window.__effects.push(fn);},
  useContext:function(ctx){return ctx&&ctx._current!==undefined?ctx._current:null;},
  createContext:function(def){var c={_current:def,Provider:function(p){return p.children;}};
    c.Provider.__c2vKind='provider';c.Provider.__ctx=c;
    c.Consumer=function(p){return typeof p.children==='function'?p.children(c._current):p.children;};
    return c;},
  memo:function(fn){return fn;},
  forwardRef:function(fn){return function(p){return fn(p,p&&p.ref);};},
  Children:{map:function(c,fn){return (Array.isArray(c)?c:[c]).map(fn);},toArray:function(c){return Array.isArray(c)?c:[c];}}
};
function __Component(props){this.props=props||{};this.state={};}
__Component.prototype.setState=function(part){var n=typeof part==='function'?part(this.state,this.props):part;
  for(var k in n)this.state[k]=n[k];};
__Component.prototype.isReactComponent={};
React.Component=__Component;React.PureComponent=__Component;
React.default=React;
function __applyStyle(el,style){if(!style)return;for(var k in style){var v=style[k];
  if(typeof v==='number'&&!/opacity|zIndex|fontWeight|flex|order|lineHeight/.test(k))v=v+'px';
  el.style[k]=v;}}
function __h(tag,props,children){
  props=props||{};
  var kids=[];
  (function flat(c){if(c===null||c===undefined||c===false||c===true)return;
    if(Array.isArray(c)){c.forEach(flat);}else kids.push(c);})(children);
  return {__vnode:true,tag:tag,props:props,children:kids};
}
function __renderChildren(kids,path){
  return kids.map(function(c,i){return __render(c,path+'.'+i);});
}
function __render(node,path){
  path=path||'r';
  if(node===null||node===undefined||node===false||node===true)return null;
  if(Array.isArray(node))return node.map(function(c,i){return __render(c,path+'.'+i);});
  if(typeof node==='string'||typeof node==='number')return node;
  if(node.nodeType||node.isObject3D||node.isBufferGeometry||node.isMaterial||
     node.isColor||node.isFog||node.__composition)return node;
  if(!node.__vnode)return node;
  var tag=node.tag,props=node.props,kids=node.children;
  if(tag==='__fragment')return __renderChildren(kids,path);
  if(typeof tag==='function'){
    var kind=tag.__c2vKind;
    if(kind==='provider'){
      var ctx=tag.__ctx,prev=ctx._current;
      ctx._current=props.value;
      try{return __renderChildren(kids,path);}
      finally{ctx._current=prev;}
    }
    if(kind==='sequence'){
      var from=props.from||0,dur=props.durationInFrames;
      var local=window.__frame-__seqOffset()-from;
      if(local<0||(dur!==undefined&&local>=dur))return null;
      window.__seqStack.push(from);
      try{
        var rendered=__renderChildren(kids,path);
        if(props.layout==='none')return rendered;
        return __render(__h('div',{style:Object.assign(
          {position:'absolute',top:0,left:0,right:0,bottom:0,width:'100%',height:'100%'},
          props.style||{})},rendered),path+'.fill');
      }finally{window.__seqStack.pop();}
    }
    if(kind==='loop'){
      var ldur=props.durationInFrames;
      if(!ldur)return __renderChildren(kids,path);
      var llocal=window.__frame-__seqOffset();
      window.__seqStack.push(llocal-(llocal%ldur));
      try{return __renderChildren(kids,path);}
      finally{window.__seqStack.pop();}
    }
    if(kind==='freeze'){
      var flocal=window.__frame-__seqOffset();
      window.__seqStack.push(flocal-(props.frame||0));
      try{return __renderChildren(kids,path);}
      finally{window.__seqStack.pop();}
    }
    if(kind==='series'){
      var cursor=0,out=[];
      kids.forEach(function(kid,i){
        if(!kid||!kid.__vnode||kid.tag.__c2vKind!=='seriesSeq'){
          if(kid)out.push(__render(kid,path+'.'+i));
          return;
        }
        var sp=kid.props;
        var sdur=sp.durationInFrames===undefined?Infinity:sp.durationInFrames;
        var slocal=window.__frame-__seqOffset()-cursor;
        if(slocal>=0&&slocal<sdur){
          window.__seqStack.push(cursor);
          try{
            var rendered=__renderChildren(kid.children,path+'.'+i);
            out.push(sp.layout==='none'?rendered:__render(__h('div',{style:Object.assign(
              {position:'absolute',top:0,left:0,right:0,bottom:0,width:'100%',height:'100%'},
              sp.style||{})},rendered),path+'.'+i+'.fill'));
          }finally{window.__seqStack.pop();}
        }
        cursor+=sdur===Infinity?0:sdur-(sp.offset||0);
      });
      return out;
    }
    if(kind==='seriesSeq')return __renderChildren(kids,path);
    if(kind==='threeCanvas'){
      var p2={};for(var k2 in props)p2[k2]=props[k2];
      p2.children=__renderChildren(kids,path);
      return __threeCanvas(p2);
    }
    var p={};for(var k in props)p[k]=props[k];
    p.children=kids.length===1?kids[0]:kids;
    var name=tag.name||'anon';
    window.__hookStack.push({path:path+'/'+name,idx:0});
    var result;
    try{
      if(tag.prototype&&tag.prototype.isReactComponent){
        var inst=new tag(p);inst.props=p;
        if(inst.componentWillMount)inst.componentWillMount();
        result=inst.render();
      }else{
        result=tag(p);
      }
    }finally{window.__hookStack.pop();}
    return __render(result,path+'.r');
  }
  if(typeof tag==='string'&&typeof __isThreeTag==='function'&&__isThreeTag(tag)){
    return __threeElement(tag,props,__renderChildren(kids,path));
  }
  var el;
  if(tag==='canvas'){
    el=document.getElementById('c2v-canvas');
    if(!el){el=document.createElement('canvas');el.id='c2v-canvas';}
  }else{
    el=document.createElement(tag);
  }
  for(var key in props){
    if(key==='children'||key==='key')continue;
    var val=props[key];
    if(key==='ref'){if(typeof val==='function')val(el);else if(val&&typeof val==='object')val.current=el;continue;}
    if(key==='style'){__applyStyle(el,val);continue;}
    if(key==='className'){el.className=val;continue;}
    if(key==='dangerouslySetInnerHTML'){el.innerHTML=val&&val.__html||'';continue;}
    if(/^on[A-Z]/.test(key))continue;
    if(tag==='canvas'&&(key==='width'||key==='height')){
      if(el[key]!==val)el[key]=val;continue;
    }
    try{el.setAttribute(key,val);}catch(e){}
    try{el[key]=val;}catch(e){}
  }
  while(el.firstChild)el.removeChild(el.firstChild);
  __renderChildren(kids,path).forEach(function(c){
    (function append(x){
      if(x===null||x===undefined)return;
      if(Array.isArray(x)){x.forEach(append);return;}
      if(typeof x==='string'||typeof x==='number')el.appendChild(document.createTextNode(String(x)));
      else if(x&&x.nodeType)el.appendChild(x);
    })(c);
  });
  return el;
}
function __clamp01(v){return Math.max(0,Math.min(1,v));}
var Easing={
  linear:function(t){return t;},
  ease:function(t){return t*t*(3-2*t);},
  quad:function(t){return t*t;},
  cubic:function(t){return t*t*t;},
  sin:function(t){return 1-Math.cos(t*Math.PI/2);},
  circle:function(t){return 1-Math.sqrt(1-t*t);},
  exp:function(t){return t===0?0:Math.pow(2,10*t-10);},
  in:function(fn){return fn;},
  out:function(fn){return function(t){return 1-fn(1-t);};}
};
Easing.inOut=function(fn){return function(t){return t<0.5?fn(2*t)/2:1-fn(2-2*t)/2;};};
Easing.quart=function(t){return t*t*t*t;};
Easing.quint=function(t){return t*t*t*t*t;};
Easing.poly=function(n){return function(t){return Math.pow(t,n);};};
Easing.back=function(s){s=s===undefined?1.70158:s;return function(t){return t*t*((s+1)*t-s);};};
Easing.bounce=function(t){var n=7.5625,d=2.75;
  if(t<1/d)return n*t*t;if(t<2/d)return n*(t-=1.5/d)*t+.75;
  if(t<2.5/d)return n*(t-=2.25/d)*t+.9375;return n*(t-=2.625/d)*t+.984375;};
Easing.elastic=function(b){b=b||1;return function(t){return t===0?0:t===1?1:
  -Math.pow(2,10*t-10)*Math.sin((t*10-10.75)*(2*Math.PI/3))*b;};};
Easing.bezier=function(x1,y1,x2,y2){return function(t){
  // aproksimasi cubic-bezier: cari u via bisection pada x(u)=t
  function bx(u){var v=1-u;return 3*v*v*u*x1+3*v*u*u*x2+u*u*u;}
  function by(u){var v=1-u;return 3*v*v*u*y1+3*v*u*u*y2+u*u*u;}
  var lo=0,hi=1,u=t;for(var i=0;i<24;i++){u=(lo+hi)/2;if(bx(u)<t)lo=u;else hi=u;}
  return by(u);};};
function interpolate(input,inputRange,outputRange,opts){
  opts=opts||{};
  if(opts.extrapolate){opts.extrapolateLeft=opts.extrapolateLeft||opts.extrapolate;
    opts.extrapolateRight=opts.extrapolateRight||opts.extrapolate;}
  var n=inputRange.length;
  if(input<=inputRange[0]){
    if(opts.extrapolateLeft==='clamp')return outputRange[0];
    if(opts.extrapolateLeft==='identity')return input;
  }
  if(input>=inputRange[n-1]){
    if(opts.extrapolateRight==='clamp')return outputRange[n-1];
    if(opts.extrapolateRight==='identity')return input;
  }
  var i=0;while(i<n-2&&input>inputRange[i+1])i++;
  var a=inputRange[i],b=inputRange[i+1];
  var t=b===a?0:(input-a)/(b-a);
  if(opts.easing)t=opts.easing(__clamp01(t));
  return outputRange[i]+(outputRange[i+1]-outputRange[i])*t;
}
function spring(opts){
  var frame=opts.frame,fps=opts.fps||30;
  var cfg=opts.config||{};
  var damping=cfg.damping||10,mass=cfg.mass||1,stiffness=cfg.stiffness||100;
  var from=opts.from!==undefined?opts.from:0,to=opts.to!==undefined?opts.to:1;
  var t=Math.max(0,(frame-(opts.delay||0))/fps);
  var zeta=damping/(2*Math.sqrt(stiffness*mass));
  var w=Math.sqrt(stiffness/mass),v;
  if(zeta<1){var wd=w*Math.sqrt(1-zeta*zeta);
    v=1-Math.exp(-zeta*w*t)*(Math.cos(wd*t)+(zeta*w/wd)*Math.sin(wd*t));
  }else{v=1-Math.exp(-w*t)*(1+w*t);}
  if(cfg.overshootClamping)v=__clamp01(v);
  return from+(to-from)*v;
}
function __parseColor(c){
  if(typeof c!=='string')throw new Error('interpolateColors: warna bukan string: '+String(c));
  c=c.trim().toLowerCase();
  var named={transparent:[0,0,0,0],black:[0,0,0,1],white:[255,255,255,1],
    red:[255,0,0,1],green:[0,128,0,1],blue:[0,0,255,1],yellow:[255,255,0,1],
    orange:[255,165,0,1],purple:[128,0,128,1],pink:[255,192,203,1],
    gray:[128,128,128,1],grey:[128,128,128,1],cyan:[0,255,255,1],
    magenta:[255,0,255,1],lime:[0,255,0,1],brown:[165,42,42,1]};
  if(named[c])return named[c].slice();
  var m=c.match(/^#([0-9a-f]{3,8})$/);
  if(m){var h=m[1];
    if(h.length===3||h.length===4)h=h.split('').map(function(x){return x+x;}).join('');
    if(h.length===6)h+='ff';
    if(h.length!==8)throw new Error('interpolateColors: warna hex tidak valid: '+c);
    return [parseInt(h.slice(0,2),16),parseInt(h.slice(2,4),16),
      parseInt(h.slice(4,6),16),parseInt(h.slice(6,8),16)/255];}
  m=c.match(/^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,\/\s]+([\d.]+%?))?\s*\)$/);
  if(m){var a=m[4]===undefined?1:parseFloat(m[4]);
    if(m[4]&&m[4].indexOf('%')>=0)a/=100;
    return [parseFloat(m[1]),parseFloat(m[2]),parseFloat(m[3]),a];}
  throw new Error('interpolateColors: format warna belum didukung: '+c+' (pakai #hex atau rgb()/rgba())');}
function interpolateColors(input,inputRange,outputRange,opts){
  opts=opts||{};
  var colors=outputRange.map(__parseColor);
  var channels=[0,1,2,3].map(function(ch){
    return interpolate(input,inputRange,colors.map(function(c){return c[ch];}),
      {easing:opts.easing,extrapolateLeft:'clamp',extrapolateRight:'clamp'});});
  var r=Math.round(channels[0]),g=Math.round(channels[1]),b=Math.round(channels[2]);
  var a=Math.max(0,Math.min(1,channels[3]));
  return a>=1?'rgb('+r+', '+g+', '+b+')'
    :'rgba('+r+', '+g+', '+b+', '+(Math.round(a*1000)/1000)+')';}
function __seqOffset(){var s=0;window.__seqStack.forEach(function(v){s+=v;});return s;}
function __videoStub(props){
  // Video eksternal tidak di-decode per frame di HP: tampilkan poster
  // bila ada, selain itu kotak gelap; audio-nya tetap di-mux bila src
  // file lokal. (Batasan dicatat di README.)
  if(props.src&&typeof props.src==='string'&&/\.(mp3|m4a|wav|aac)$/i.test(props.src))
    window.__audioSrc=props.src;
  if(props.poster)return __h('img',{src:props.poster,style:props.style},[]);
  var style={background:'#111',width:'100%',height:'100%'};
  if(props.style)for(var k in props.style)style[k]=props.style[k];
  return __h('div',{style:style},[]);
}
var Remotion={
  registerRoot:function(root){window.__root=root;},
  Composition:function(props){return{__composition:props};},
  Still:function(props){var p={};for(var k in props)p[k]=props[k];
    p.fps=props.fps||30;p.durationInFrames=1;p.__still=true;
    return{__composition:p};},
  Folder:function(props){return props.children;},
  AbsoluteFill:function(props){
    var p={};for(var k in props)p[k]=props[k];
    var style={position:'absolute',top:0,left:0,right:0,bottom:0,width:'100%',height:'100%'};
    if(props.style)for(var s in props.style)style[s]=props.style[s];
    p.style=style;
    return __h('div',p,[props.children]);
  },
  Sequence:function(props){
    var from=props.from||0;
    var dur=props.durationInFrames;
    var local=window.__frame-__seqOffset()-from;
    if(local<0||(dur!==undefined&&local>=dur))return null;
    window.__seqStack.push(from);
    try{
      var kids=props.children;
      if(props.layout==='none')return kids;
      return Remotion.AbsoluteFill({style:props.style,children:kids});
    }finally{window.__seqStack.pop();}
  },
  Audio:function(props){if(props.src&&!window.__audioSrc)window.__audioSrc=props.src;return null;},
  Html5Audio:function(props){if(props.src&&!window.__audioSrc)window.__audioSrc=props.src;return null;},
  Video:function(props){return __videoStub(props);},
  Html5Video:function(props){return __videoStub(props);},
  OffthreadVideo:function(props){return __videoStub(props);},
  Img:function(props){return __h('img',props,[]);},
  IFrame:function(props){return __h('iframe',props,[]);},
  staticFile:function(p){
    try{return __assetValue(String(p).replace(/^\//,''));}
    catch(e){
      if(/ambigu/.test(e.message))throw e;
      return p;}
  },
  useCurrentFrame:function(){return window.__frame-__seqOffset();},
  useVideoConfig:function(){return window.__config||{width:1080,height:1920,fps:30,durationInFrames:1,id:'Episode'};},
  interpolate:interpolate,
  interpolateColors:interpolateColors,
  spring:spring,
  Easing:Easing,
  random:function(seed){
    var s=0,str=String(seed);
    for(var i=0;i<str.length;i++)s=(s*31+str.charCodeAt(i))>>>0;
    s=(s*16807)%2147483647;return s/2147483647;
  },
  delayRender:__delayRender,
  continueRender:__continueRender,
  cancelRender:function(err){throw err;},
  getInputProps:function(){return {};},
  Loop:function(props){
    var dur=props.durationInFrames;
    if(!dur)return props.children;
    var local=window.__frame-__seqOffset();
    var offset=local-(local%dur);
    window.__seqStack.push(offset);
    try{return props.children;}finally{window.__seqStack.pop();}
  },
  Freeze:function(props){
    var target=props.frame||0;
    var local=window.__frame-__seqOffset();
    window.__seqStack.push(local-target);
    try{return props.children;}finally{window.__seqStack.pop();}
  },
  Series:function(props){
    var kids=Array.isArray(props.children)?props.children:[props.children];
    var cursor=0,out=[];
    kids.forEach(function(kid){
      if(!kid||!kid.__seriesSeq){if(kid)out.push(kid);return;}
      var p=kid.__seriesSeq;
      var dur=p.durationInFrames===undefined?Infinity:p.durationInFrames;
      var local=window.__frame-__seqOffset()-cursor;
      if(local>=0&&local<dur){
        window.__seqStack.push(cursor);
        try{
          out.push(p.layout==='none'?p.children:
            Remotion.AbsoluteFill({style:p.style,children:p.children}));
        }finally{window.__seqStack.pop();}
      }
      cursor+=dur===Infinity?0:dur-(p.offset||0);
    });
    return out;
  },
  useRemotionEnvironment:function(){return{isRendering:true,isStudio:false,isPlayer:false};},
  measureSpring:function(){return 30;}
};
Remotion.Series.Sequence=function(props){return props.children;};
Remotion.Sequence.__c2vKind='sequence';
Remotion.Series.__c2vKind='series';
Remotion.Series.Sequence.__c2vKind='seriesSeq';
Remotion.Loop.__c2vKind='loop';
Remotion.Freeze.__c2vKind='freeze';
__threeCanvas.__c2vKind='threeCanvas';
Remotion.useCurrentScale=function(){return 1;};
Remotion.getRemotionEnvironment=Remotion.useRemotionEnvironment;
var __modules={},__cache={};
function __require(id){
  if(id==='remotion')return Remotion;
  if(id==='react')return React;
  if(id==='react-dom'||id==='react-dom/client')return{createRoot:function(){return{render:function(){}};},render:function(){}};
  if(id==='three'){
    if(!window.__THREE)throw new Error('three.js vendor belum dimuat di app');
    if(!window.THREE)window.THREE=window.__THREE;
    return window.__THREE;
  }
  if(id.indexOf('three/examples/')===0||id.indexOf('three/addons/')===0){
    var name=id.split('/').pop().replace(/\.js$/,'');
    var ex=window.__THREE_EXAMPLES&&window.__THREE_EXAMPLES[name];
    if(!ex)throw new Error('Modul three examples \''+name+'\' belum dibundle di app (tersedia: RoomEnvironment, RoundedBoxGeometry, Reflector)');
    var mod={};mod[name]=ex;mod.default=ex;return mod;
  }
  if(id==='@react-three/fiber')return Fiber;
  if(id==='@remotion/three')return RemotionThree;
  if(id==='@remotion/media-utils')return MediaUtils;
  if(id==='@remotion/google-fonts')return{
    loadFont:function(){return{fontFamily:'sans-serif',fonts:{},unicodeRanges:{}};},
    getAvailableFonts:function(){return[];}
  };
  if(__cache[id])return __cache[id].exports;
  var fn=__modules[id];
  if(!fn)throw new Error('Modul tidak ditemukan: '+id);
  var module={exports:{}};
  __cache[id]=module;
  var prevTHREE=window.THREE;
  fn(module,module.exports,__require);
  // Interop CJS/UMD: modul lokal seperti three.min.js (UMD) mengisi
  // `exports` langsung tanpa `.default`, padahal import default ESM
  // dipetakan ke `__m.default` -> undefined (regresi POV Lantai 12:
  // `import THREE from './three.js'` lalu `new T.DataTexture` gagal).
  // Samakan dengan esModuleInterop: default = module.exports itu
  // sendiri. Bila UMD malah memasang global THREE (exports kosong),
  // pakai global itu. Shim vendor untuk import 'three' tidak lewat
  // sini, jadi tidak berubah.
  var ex=module.exports;
  if(ex&&typeof ex==='object'&&Object.keys(ex).length===0&&
     window.THREE&&window.THREE!==prevTHREE){
    ex=window.THREE;module.exports=ex;
  }
  if(ex&&(typeof ex==='object'||typeof ex==='function')&&ex.default===undefined){
    try{ex.default=ex;}catch(e){}
  }
  return module.exports;
}
// ---------------------------------------------------------------------
// three.js / R3F minimal + composite overlay DOM + capture JPEG.
// Vendor three dimuat Swift sebelum bundle bila ada penanda c2v-three:
// window.__THREE (namespace three 0.169.0) + window.__THREE_EXAMPLES.
// ---------------------------------------------------------------------
window.__threeCtx=null;window.__frameCallbacks=[];window.__compCanvas=null;
function __ensureThree(){
  if(window.__threeCtx)return window.__threeCtx;
  var T=window.__THREE;
  if(!T)throw new Error('three.js vendor belum dimuat di app (Code2Video/Vendor/three-vendor.js)');
  var cfg=window.__config||{width:1080,height:1920,fps:30};
  var canvas=document.createElement('canvas');
  canvas.id='c2v-three-canvas';
  canvas.width=cfg.width;canvas.height=cfg.height;
  canvas.style.width='100%';canvas.style.height='100%';canvas.style.display='block';
  var gl=new T.WebGLRenderer({canvas:canvas,antialias:true,preserveDrawingBuffer:true,alpha:false});
  gl.setPixelRatio(1);
  gl.setSize(cfg.width,cfg.height,false);
  gl.shadowMap.enabled=true;
  gl.shadowMap.type=T.PCFSoftShadowMap;
  gl.outputColorSpace=T.SRGBColorSpace;
  gl.toneMapping=T.ACESFilmicToneMapping;
  var scene=new T.Scene();
  var camera=new T.PerspectiveCamera(36,cfg.width/cfg.height,0.1,1000);
  camera.position.set(0,0,5);
  // Env proyek membuat PMREM RoomEnvironment tiap render; cache hasil
  // pertama per renderer supaya tidak generate ulang tiap frame.
  if(T.PMREMGenerator&&!T.PMREMGenerator.prototype.__c2vCached){
    var origFromScene=T.PMREMGenerator.prototype.fromScene;
    T.PMREMGenerator.prototype.fromScene=function(){
      if(window.__pmremCache)return{texture:window.__pmremCache};
      var rt=origFromScene.apply(this,arguments);
      window.__pmremCache=rt.texture;
      return rt;
    };
    T.PMREMGenerator.prototype.__c2vCached=true;
  }
  window.__threeCtx={gl:gl,scene:scene,camera:camera,canvas:canvas,
    size:{width:cfg.width,height:cfg.height},
    viewport:{width:cfg.width,height:cfg.height,aspect:cfg.width/cfg.height}};
  return window.__threeCtx;
}
function __disposeThree(obj){
  if(!obj||obj.__c2vKeep)return;
  if(obj.children)obj.children.slice().forEach(__disposeThree);
  if(obj.geometry&&obj.geometry.dispose)obj.geometry.dispose();
  var mats=Array.isArray(obj.material)?obj.material:(obj.material?[obj.material]:[]);
  mats.forEach(function(m){
    for(var k in m){var v=m[k];if(v&&v.isTexture&&v.dispose)v.dispose();}
    if(m.dispose)m.dispose();
  });
  if(obj.renderTarget&&obj.renderTarget.dispose)obj.renderTarget.dispose();
}
function __applyThreeProp(obj,key,val){
  if(val===undefined)return;
  if(key==='position'||key==='rotation'||key==='scale'){
    if(Array.isArray(val))obj[key].set.apply(obj[key],val);
    else if(typeof val==='number'&&key==='scale')obj.scale.setScalar(val);
    return;
  }
  if(key==='shadow-mapSize'&&Array.isArray(val))
    val=[Math.min(val[0]||1024,1024),Math.min(val[1]||1024,1024)];
  if(key.indexOf('-')>0){
    var parts=key.split('-'),target=obj;
    for(var i=0;i<parts.length-1;i++){target=target[parts[i]];if(!target)return;}
    var last=parts[parts.length-1];
    if(Array.isArray(val)&&target[last]&&target[last].set)target[last].set.apply(target[last],val);
    else target[last]=val;
    return;
  }
  if(obj[key]&&obj[key].isColor){obj[key].set(val);return;}
  obj[key]=val;
}
var __THREE_TAGS={mesh:1,group:1,primitive:1,sprite:1,points:1,line:1,lineSegments:1,
  ambientLight:1,directionalLight:1,pointLight:1,spotLight:1,hemisphereLight:1,
  rectAreaLight:1,fog:1,fogExp2:1,color:1,scene:1,perspectiveCamera:1,orthographicCamera:1};
function __isThreeTag(tag){
  return !!(__THREE_TAGS[tag]||/Geometry$/.test(tag)||/Material$/.test(tag));
}
function __threeElement(tag,props,kids){
  var T=window.__THREE;
  if(!T)throw new Error('three.js vendor belum dimuat di app');
  var obj;
  if(tag==='primitive'){
    obj=props.object;
    if(!obj)throw new Error('<primitive> tanpa prop object');
    obj.__c2vKeep=true;
  }else{
    var name=tag.charAt(0).toUpperCase()+tag.slice(1);
    var Ctor=T[name];
    if(!Ctor)throw new Error('Elemen three <'+tag+'> ('+name+') tidak dikenal');
    obj=props.args?new (Function.prototype.bind.apply(Ctor,[null].concat(props.args)))():new Ctor();
  }
  for(var key in props){
    if(key==='args'||key==='attach'||key==='children'||key==='key'||key==='object')continue;
    var val=props[key];
    if(key==='ref'){if(typeof val==='function')val(obj);else if(val&&typeof val==='object')val.current=obj;continue;}
    if(/^on[A-Z]/.test(key)&&key!=='onBeforeCompile')continue;
    __applyThreeProp(obj,key,val);
  }
  kids.forEach(function(c){
    if(!c||typeof c!=='object')return;
    if(c.__c2vAttach){
      var parts=c.__c2vAttach.split('-'),target=obj;
      for(var i=0;i<parts.length-1;i++)target=target[parts[i]];
      target[parts[parts.length-1]]=c;return;
    }
    if(c.isBufferGeometry){obj.geometry=c;return;}
    if(c.isMaterial){obj.material=c;return;}
    if(c.isObject3D){obj.add(c);return;}
    if(c.isColor){obj.background=c;return;}
    if(c.isFog){obj.fog=c;return;}
  });
  if(props.attach){
    obj.__c2vAttach=props.attach;
  }
  return obj;
}
function __threeCanvas(props){
  var ctx=__ensureThree();
  var cfg=window.__config||{width:1080,height:1920};
  var w=props.width||cfg.width,h=props.height||cfg.height;
  if(ctx.canvas.width!==w||ctx.canvas.height!==h){
    ctx.gl.setSize(w,h,false);
    ctx.size={width:w,height:h};
    ctx.viewport={width:w,height:h,aspect:w/h};
  }
  if(props.shadows!==undefined)ctx.gl.shadowMap.enabled=!!props.shadows;
  if(props.camera&&props.camera.fov)ctx.camera.fov=props.camera.fov;
  ctx.camera.aspect=w/h;
  ctx.camera.updateProjectionMatrix();
  if(props.style)__applyStyle(ctx.canvas,props.style);
  // Buang scene graph frame sebelumnya (geometri/material), kecuali
  // objek <primitive> yang dipakai ulang (mis. Reflector).
  ctx.scene.children.slice().forEach(__disposeThree);
  ctx.scene.children.length=0;
  var kids=props.children===undefined?[]:(Array.isArray(props.children)?props.children:[props.children]);
  (function add(c){
    if(!c)return;
    if(Array.isArray(c)){c.forEach(add);return;}
    if(c.isObject3D)ctx.scene.add(c);
    else if(c.isColor)ctx.scene.background=c;
    else if(c.isFog)ctx.scene.fog=c;
  })(kids);
  if(typeof props.onCreated==='function')props.onCreated(__threeState());
  return ctx.canvas;
}
function __threeState(){
  var ctx=__ensureThree();
  return{gl:ctx.gl,scene:ctx.scene,camera:ctx.camera,size:ctx.size,
    viewport:ctx.viewport,canvas:ctx.canvas,
    clock:{getElapsedTime:function(){return window.__frame/((window.__config||{}).fps||30);}}};
}
function __renderThree(){
  if(!window.__threeCtx)return;
  var ctx=window.__threeCtx;
  var cbs=window.__frameCallbacks;window.__frameCallbacks=[];
  var state=__threeState();
  var delta=1/((window.__config||{}).fps||30);
  cbs.forEach(function(cb){cb(state,delta);});
  ctx.gl.render(ctx.scene,ctx.camera);
}
var Fiber={
  Canvas:__threeCanvas,
  useThree:function(sel){var s=__threeState();return typeof sel==='function'?sel(s):s;},
  useFrame:function(cb){window.__frameCallbacks.push(cb);},
  useLoader:function(){throw new Error('useLoader belum didukung di HP');},
  extend:function(){},
  createRoot:function(){return{render:function(){},unmount:function(){}};}
};
Fiber.default=Fiber;
var RemotionThree={ThreeCanvas:__threeCanvas};
RemotionThree.default=RemotionThree;
var MediaUtils={
  // Audio viz belum dianalisis di HP: kembalikan nol supaya proyek
  // jalan (mis. gerak mulut dari volume audio jadi diam).
  useAudioData:function(){return{numberOfChannels:1,sampleRate:44100,duration:0,
    channelData:[typeof Float32Array!=='undefined'?new Float32Array(0):[]]};},
  getAudioData:function(){return Promise.resolve(MediaUtils.useAudioData());},
  visualizeAudio:function(opts){
    var n=(opts&&opts.numberOfSamples)||16,out=[];
    for(var i=0;i<n;i++)out.push(0);
    return out;
  },
  visualizeAudioWaveform:function(opts){
    var n=(opts&&opts.numberOfSamples)||16,out=[];
    for(var i=0;i<n;i++)out.push(0);
    return out;
  }
};
MediaUtils.default=MediaUtils;

// ---------------------------------------------------------------------
// Composite overlay DOM di atas canvas (judul/subtitle/vignette/TAMAT).
// Painter manual untuk subset style yang dipakai proyek: background
// solid/gradient, teks absolut dengan font/color/textAlign/textShadow.
// ---------------------------------------------------------------------
function __styleOf(el,parent){
  // Hanya properti teks yang diwarisi; layout/background/opacity TIDAK
  // (kalau ikut, div subtitle mewarisi background AbsoluteFill dan
  // menutupi scene).
  var s={};
  ['color','font','fontSize','fontWeight','fontFamily','lineHeight',
   'textAlign','textShadow','letterSpacing'].forEach(function(k){
    if(parent[k]!==undefined)s[k]=parent[k];
  });
  var st=el.style||{};
  var keys=['position','top','bottom','left','right','width','height','background',
    'backgroundColor','color','font','fontSize','fontWeight','fontFamily','lineHeight',
    'textAlign','textShadow','opacity','letterSpacing','justifyContent','alignItems','display','visibility'];
  keys.forEach(function(key){
    var v=st[key];
    if(v!==undefined&&v!==null&&v!=='')s[key]=v;
  });
  return s;
}
function __px(v,total){
  if(v===undefined||v===null||v==='auto')return null;
  if(typeof v==='number')return v;
  v=String(v);
  if(v.slice(-1)==='%')return parseFloat(v)/100*total;
  var n=parseFloat(v);
  return isNaN(n)?null:n;
}
function __boxOf(style,W,H,parentBox){
  var box={x:parentBox.x,y:parentBox.y,w:parentBox.w,h:parentBox.h};
  if(style.position==='absolute'||style.position==='fixed'){
    var left=__px(style.left,W),right=__px(style.right,W);
    var top=__px(style.top,H),bottom=__px(style.bottom,H);
    var w=__px(style.width,W),h=__px(style.height,H);
    if(left!==null)box.x=left;
    if(w!==null){box.w=w;if(left===null&&right!==null)box.x=W-right-w;}
    else if(left!==null&&right!==null)box.w=W-left-right;
    else if(right!==null){box.x=parentBox.x;box.w=W-right-parentBox.x;box.rightAligned=true;}
    if(top!==null)box.y=top;
    if(h!==null)box.h=h;
    else if(top!==null&&bottom!==null)box.h=H-top-bottom;
    else box.h=null;
    box.bottom=bottom;
  }
  return box;
}
function __fontOf(style){
  var size=52,weight='400',family='Arial, sans-serif',lh=null;
  if(style.font){
    var m=String(style.font).match(/(?:(\d{3}|bold|normal)\s+)?(\d+(?:\.\d+)?)px(?:\/(\d+(?:\.\d+)?)(px)?)?\s+(.+)/);
    if(m){weight=m[1]||weight;size=parseFloat(m[2]);
      if(m[3])lh=m[4]?parseFloat(m[3]):parseFloat(m[3])*size;
      family=m[5];}
  }
  if(style.fontSize)size=parseFloat(style.fontSize)||size;
  if(style.fontWeight)weight=String(style.fontWeight);
  if(style.fontFamily)family=style.fontFamily;
  if(style.lineHeight){
    var l=parseFloat(style.lineHeight);
    if(!isNaN(l))lh=String(style.lineHeight).indexOf('px')>=0?l:l*size;
  }
  return{css:weight+' '+size+'px '+family,size:size,lineHeight:lh||size*1.25};
}
function __splitTop(str){
  var out=[],depth=0,cur='';
  for(var i=0;i<str.length;i++){
    var c=str[i];
    if(c==='(')depth++;
    if(c===')')depth--;
    if(c===','&&depth===0){out.push(cur.trim());cur='';}
    else cur+=c;
  }
  if(cur.trim())out.push(cur.trim());
  return out;
}
function __paintBackground(g,bg,box,W,H){
  if(!bg||bg==='transparent'||bg==='none')return;
  var h=box.h===null?H-box.y:box.h;
  if(bg.indexOf('gradient(')>=0){
    var inner=bg.slice(bg.indexOf('(')+1,bg.lastIndexOf(')'));
    var parts=__splitTop(inner);
    var stops=[];
    parts.forEach(function(p){
      var m=p.match(/^(.*?)\s+(\d+(?:\.\d+)?)%$/);
      if(m&&(m[1].indexOf('rgb')===0||m[1].charAt(0)==='#'||m[1]==='transparent'))
        stops.push({color:m[1]==='transparent'?'rgba(0,0,0,0)':m[1],at:parseFloat(m[2])/100});
    });
    if(!stops.length)return;
    var grad;
    if(bg.indexOf('radial-gradient')===0){
      var cx=W/2,cy=H/2;
      var at=parts[0]&&parts[0].match(/at\s+(\d+(?:\.\d+)?)%\s+(\d+(?:\.\d+)?)%/);
      if(at){cx=parseFloat(at[1])/100*W;cy=parseFloat(at[2])/100*H;}
      var r=Math.sqrt(Math.pow(Math.max(cx,W-cx),2)+Math.pow(Math.max(cy,H-cy),2));
      grad=g.createRadialGradient(cx,cy,0,cx,cy,r);
    }else{
      grad=g.createLinearGradient(box.x,box.y,box.x,box.y+h);
    }
    stops.forEach(function(s){grad.addColorStop(Math.max(0,Math.min(1,s.at)),s.color);});
    g.fillStyle=grad;
  }else{
    g.fillStyle=bg;
  }
  g.fillRect(box.x,box.y,box.w,h);
}
function __wrapText(g,text,maxW){
  var words=String(text).split(/\s+/).filter(Boolean),lines=[],cur='';
  words.forEach(function(w){
    var trial=cur?cur+' '+w:w;
    if(g.measureText(trial).width>maxW&&cur){lines.push(cur);cur=w;}
    else cur=trial;
  });
  if(cur)lines.push(cur);
  return lines.length?lines:[''];
}
// Kumpulkan paragraf teks: [{text,style}] ; <br> dan div anak = paragraf baru.
function __textParagraphs(el,style){
  var paras=[],cur=null;
  function push(text,st){
    if(!text)return;
    if(!cur){cur={text:'',style:st};paras.push(cur);}
    cur.text+=text;
  }
  (function walk(node,st){
    var kids=node.childNodes||[];
    for(var i=0;i<kids.length;i++){
      var c=kids[i];
      if(c.nodeType===3){push(c.textContent!==undefined?c.textContent:c.text,st);}
      else if(c.nodeType===1){
        var tag=(c.tagName||'').toLowerCase();
        if(tag==='br'){cur=null;continue;}
        if(tag==='canvas')continue;
        var cs=__styleOf(c,st);
        var before=cur;cur=null;
        walk(c,cs);
        cur=null;
        if(before&&before.text.trim()){/* paragraf anak berdiri sendiri */}
      }
    }
  })(el,style);
  return paras.filter(function(p){return p.text.trim()!=='';});
}
function __paintText(g,el,style,box,W,H){
  var paras=__textParagraphs(el,style);
  if(!paras.length)return;
  var blocks=paras.map(function(p){
    var f=__fontOf(p.style);
    g.font=f.css;
    try{g.letterSpacing=p.style.letterSpacing||'0px';}catch(e){}
    return{lines:__wrapText(g,p.text.trim(),box.w),font:f,style:p.style};
  });
  var totalH=0;
  blocks.forEach(function(b){totalH+=b.lines.length*b.font.lineHeight;});
  var y=box.y;
  if(box.h!==null&&style.justifyContent==='center')y=box.y+(box.h-totalH)/2;
  else if(box.bottom!==null&&box.bottom!==undefined&&box.h===null)y=H-box.bottom-totalH;
  blocks.forEach(function(b){
    g.font=b.font.css;
    g.fillStyle=b.style.color||'#fff';
    try{g.letterSpacing=b.style.letterSpacing||'0px';}catch(e){}
    g.shadowColor='rgba(0,0,0,0)';g.shadowBlur=0;g.shadowOffsetX=0;g.shadowOffsetY=0;
    if(b.style.textShadow){
      var m=String(b.style.textShadow).match(/(-?\d+(?:\.\d+)?)px\s+(-?\d+(?:\.\d+)?)px\s+(\d+(?:\.\d+)?)px\s+([^,]+)/);
      if(m){g.shadowOffsetX=parseFloat(m[1]);g.shadowOffsetY=parseFloat(m[2]);
        g.shadowBlur=parseFloat(m[3]);g.shadowColor=m[4].trim();}
    }
    var align=b.style.textAlign||(box.rightAligned?'right':'left');
    g.textAlign=align;
    g.textBaseline='top';
    var x=align==='center'?box.x+box.w/2:(align==='right'?box.x+box.w:box.x);
    b.lines.forEach(function(line){
      g.fillText(line,x,y);
      if(b.style.textShadow)g.fillText(line,x,y);
      y+=b.font.lineHeight;
    });
  });
  g.shadowColor='rgba(0,0,0,0)';g.shadowBlur=0;g.shadowOffsetX=0;g.shadowOffsetY=0;
  try{g.letterSpacing='0px';}catch(e){}
}
function __hasAbsoluteChild(el){
  var kids=el.childNodes||[];
  for(var i=0;i<kids.length;i++){
    var c=kids[i];
    if(c.nodeType===1){
      var st=c.style||{};
      if(st.position==='absolute'||st.position==='fixed')return true;
      if(__hasAbsoluteChild(c))return true;
    }
  }
  return false;
}
function __hasCanvasOrBlock(el){
  var kids=el.childNodes||[];
  for(var i=0;i<kids.length;i++){
    var c=kids[i];
    if(c.nodeType===1){
      var tag=(c.tagName||'').toLowerCase();
      if(tag==='canvas')return true;
      if(__hasCanvasOrBlock(c))return true;
    }
  }
  return false;
}
function __paintNode(g,el,parentStyle,parentBox,W,H){
  if(!el||el.nodeType!==1)return;
  var tag=(el.tagName||'').toLowerCase();
  if(tag==='canvas'){
    if(el.width>0&&el.height>0)g.drawImage(el,0,0,W,H);
    return;
  }
  if(tag==='img'){
    var st0=__styleOf(el,parentStyle),bx0=__boxOf(st0,W,H,parentBox);
    var srcImg=el;
    if(!(el.complete&&el.naturalWidth>0)){
      var pre=window.__assetImages&&(window.__assetImages[el.src]||
        window.__assetImages[String(el.src).split('/').pop()]);
      if(pre)srcImg=pre;
    }
    if(srcImg.complete&&srcImg.naturalWidth>0){
      var iw=__px(st0.width,W)||bx0.w,ih=__px(st0.height,H)||(iw*srcImg.naturalHeight/srcImg.naturalWidth);
      g.save();g.globalAlpha*=st0.opacity===undefined?1:parseFloat(st0.opacity)||1;
      g.drawImage(srcImg,bx0.x,bx0.y,iw,ih);g.restore();
    }
    return;
  }
  var style=__styleOf(el,parentStyle);
  if(style.display==='none'||style.visibility==='hidden')return;
  var opacity=style.opacity===undefined?1:parseFloat(style.opacity);
  if(isNaN(opacity))opacity=1;
  if(opacity<=0)return;
  var box=__boxOf(style,W,H,parentBox);
  g.save();
  g.globalAlpha*=opacity;
  __paintBackground(g,style.background||style.backgroundColor,box,W,H);
  if(__hasCanvasOrBlock(el)||__hasAbsoluteChild(el)){
    var kids=el.childNodes||[];
    for(var i=0;i<kids.length;i++)__paintNode(g,kids[i],style,box,W,H);
    // Teks langsung di elemen yang juga punya canvas/block (mis. TAMAT
    // di AbsoluteFill flex) tetap digambar.
    var ownText='';
    for(var j=0;j<kids.length;j++){
      if(kids[j].nodeType===3)ownText+=(kids[j].textContent!==undefined?kids[j].textContent:kids[j].text);
    }
    if(ownText.trim()){
      var fake={childNodes:[{nodeType:3,textContent:ownText,text:ownText}]};
      __paintText(g,fake,style,box,W,H);
    }
  }else{
    __paintText(g,el,style,box,W,H);
  }
  g.restore();
}
function __composite(){
  var cfg=window.__config||{width:1080,height:1920};
  var W=cfg.width,H=cfg.height;
  var canvas=window.__compCanvas;
  if(!canvas){canvas=document.createElement('canvas');window.__compCanvas=canvas;}
  if(canvas.width!==W)canvas.width=W;
  if(canvas.height!==H)canvas.height=H;
  var g=canvas.getContext('2d');
  g.globalAlpha=1;
  g.fillStyle='#000';
  g.fillRect(0,0,W,H);
  var root=document.getElementById('root');
  if(root){
    var box={x:0,y:0,w:W,h:H};
    var kids=root.childNodes||[];
    for(var i=0;i<kids.length;i++)__paintNode(g,kids[i],{},box,W,H);
  }
  return canvas;
}

window.__getConfig=function(){
  try{
    if(window.__bundleError)return 'ERR:js:'+window.__bundleError;
    if(!window.__root)return 'ERR:registerRoot tidak dipanggil proyek (cek src/index.ts)';
    var el=__render({__vnode:true,tag:window.__root,props:{},children:[]},'root');
    var comps=[];
    (function collect(c){
      if(!c)return;
      if(Array.isArray(c)){c.forEach(collect);return;}
      if(c.__composition)comps.push(c.__composition);
    })(el);
    if(!comps.length)return 'ERR:tidak ada <Composition> di Root proyek';
    window.__compositions=comps;
    var props=comps[0];
    window.__comp=props;
    var finish=function(p){
      window.__comp=p;
      window.__config={id:p.id||'Episode',width:p.width,height:p.height,
        fps:p.fps,durationInFrames:p.durationInFrames,
        compositions:comps.map(function(c){return c.id||'Episode';})};
      return JSON.stringify(window.__config);
    };
    if(typeof props.calculateMetadata==='function'){
      var r=props.calculateMetadata({props:props.defaultProps||{},
        defaultProps:props.defaultProps||{},abortSignal:undefined,compositionId:props.id});
      if(r&&typeof r.then==='function')
        return 'ERR:calculateMetadata async (Promise) belum didukung di HP; buat sinkron';
      if(r&&typeof r==='object'){
        var merged={};for(var k in props)merged[k]=props[k];
        for(var k2 in r)merged[k2]=r[k2];
        if(r.props)merged.defaultProps=r.props;
        return finish(merged);
      }
    }
    return finish(props);
  }catch(e){return 'ERR:js:'+__errText(e);}
};
// Preview DOM harus diskala dari piksel komposisi (mis. 1080x1920) ke
// viewport WebView (~360pt): tanpa ini fontSize/posisi overlay tampil
// ~3x terlalu besar dan kepotong di HP. Composite capture membaca
// style mentah, jadi tidak terpengaruh transform ini.
function __fitRoot(){
  var cfg=window.__config;if(!cfg)return;
  var root=document.getElementById('root');if(!root||!root.style)return;
  var vw=window.innerWidth,vh=window.innerHeight;
  if(!vw||!vh)return;
  var scale=Math.min(vw/cfg.width,vh/cfg.height);
  root.style.position='absolute';
  root.style.width=cfg.width+'px';
  root.style.height=cfg.height+'px';
  root.style.left=((vw-cfg.width*scale)/2)+'px';
  root.style.top=((vh-cfg.height*scale)/2)+'px';
  root.style.transformOrigin='0 0';
  root.style.transform='scale('+scale+')';
}
if(typeof window.addEventListener==='function')
  window.addEventListener('resize',__fitRoot);
window.__setFrame=function(f){
  if(!window.__rerenderQueued)window.__continueRerenders=0;
  window.__previewFrame=f;window.__rendering=true;
  try{
  window.__frame=f;window.__hookIdx=0;window.__effects=[];window.__seqStack=[];window.__bundleError=window.__bundleError||null;window.__assets=window.__assets||{};
function __errText(e){var m=(e&&e.message)||String(e);var st=e&&e.stack?String(e.stack).split('\n').slice(0,4).join(' | '):'';
  return m+(st&&st.indexOf(m)<0?' @ '+st:(st?' @ '+st:''));}
function __dynImport(id){try{return Promise.resolve(__require(id));}
  catch(e){return Promise.reject(new Error('dynamic import \''+id+'\': '+__errText(e)));}}window.__frameCallbacks=[];
  if(!window.__comp)throw new Error('Komposisi belum dimuat');
  var el=__render({__vnode:true,tag:window.__comp.component,props:window.__comp.defaultProps||{},children:[]},'comp');
  var root=document.getElementById('root');
  while(root.firstChild)root.removeChild(root.firstChild);
  (function mount(c){
    if(c===null||c===undefined||c===false)return;
    if(Array.isArray(c)){c.forEach(mount);return;}
    if(typeof c==='string'||typeof c==='number'){root.appendChild(document.createTextNode(String(c)));return;}
    if(c.nodeType)root.appendChild(c);
  })(el);
  __fitRoot();
  var effects=window.__effects;window.__effects=[];
  effects.forEach(function(fn){var cleanup=fn();});
  __renderThree();
  }finally{window.__rendering=false;}
};
function __captureNow(f){
  window.__setFrame(f);
  var canvas=__composite();
  var url=canvas.toDataURL('image/jpeg',0.85);
  if(!url||url.length<100)return 'ERR:capture-kosong:'+String(url).slice(0,40);
  return url;}
window.__capture=function(f){
  try{
    var first=__captureNow(f);
    if(__delayPending().length===0)return first;
    // Ada delayRender pending (font/gambar/siapkan async): tunggu
    // sampai continueRender, lalu render ulang frame yang sama.
    // Mengembalikan Promise HANYA dalam kasus ini; capture biasa
    // tetap string sinkron seperti kontrak native sekarang.
    return new Promise(function(resolve){
      var t0=Date.now();
      (function poll(){
        try{
          if(__delayPending().length===0){resolve(__captureNow(f));return;}
          if(Date.now()-t0>25000){
            var labels=__delayPending().map(function(id){
              return window.__delayHandles[id].label||id;}).join(', ');
            resolve('ERR:delayRender tidak selesai dalam 25 detik (handle: '+labels+'); continueRender tidak dipanggil');
            return;}
          setTimeout(poll,16);
        }catch(e){resolve('ERR:js:'+__errText(e));}
      })();
    });
  }catch(e){return 'ERR:js:'+__errText(e);}
};
// Alias async eksplisit untuk native yang bisa menunggu Promise.
window.__captureAsync=function(f){return Promise.resolve(window.__capture(f));};
"#;

// ---------------------------------------------------------------------
// Manifest JSON minimal: {"path":"text",...}
// ---------------------------------------------------------------------
fn parse_manifest(json: &str) -> Result<HashMap<String, String>, String> {
    let b: Vec<char> = json.chars().collect();
    let mut i = 0usize;
    let mut map = HashMap::new();
    let skip_ws = |i: &mut usize| {
        while *i < b.len() && b[*i].is_whitespace() {
            *i += 1;
        }
    };
    let parse_string = |i: &mut usize| -> Result<String, String> {
        if *i >= b.len() || b[*i] != '"' {
            return Err("manifest JSON tidak valid".into());
        }
        *i += 1;
        let mut s = String::new();
        while *i < b.len() {
            let c = b[*i];
            *i += 1;
            match c {
                '"' => return Ok(s),
                '\\' => {
                    if *i >= b.len() {
                        break;
                    }
                    let e = b[*i];
                    *i += 1;
                    match e {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        'b' => s.push('\u{0008}'),
                        'f' => s.push('\u{000c}'),
                        '/' => s.push('/'),
                        '\\' => s.push('\\'),
                        '"' => s.push('"'),
                        'u' => {
                            let hex: String = b.iter().skip(*i).take(4).collect();
                            *i += 4;
                            let mut code = u32::from_str_radix(&hex, 16).unwrap_or(0xfffd);
                            // Pasangan surrogate
                            if (0xd800..0xdc00).contains(&code)
                                && b.get(*i) == Some(&'\\')
                                && b.get(*i + 1) == Some(&'u')
                            {
                                let hex2: String = b.iter().skip(*i + 2).take(4).collect();
                                if let Ok(lo) = u32::from_str_radix(&hex2, 16) {
                                    code = 0x10000 + ((code - 0xd800) << 10) + (lo - 0xdc00);
                                    *i += 6;
                                }
                            }
                            s.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        _ => s.push(e),
                    }
                }
                _ => s.push(c),
            }
        }
        Err("string manifest tidak tertutup".into())
    };
    skip_ws(&mut i);
    if i >= b.len() || b[i] != '{' {
        return Err("manifest harus objek JSON".into());
    }
    i += 1;
    loop {
        skip_ws(&mut i);
        if i < b.len() && b[i] == '}' {
            break;
        }
        let key = parse_string(&mut i)?;
        skip_ws(&mut i);
        if i >= b.len() || b[i] != ':' {
            return Err("manifest JSON tidak valid".into());
        }
        i += 1;
        skip_ws(&mut i);
        let val = parse_string(&mut i)?;
        map.insert(key, val);
        skip_ws(&mut i);
        if i < b.len() && b[i] == ',' {
            i += 1;
        }
    }
    Ok(map)
}

// ---------------------------------------------------------------------
// Scanner/transformer modul
// ---------------------------------------------------------------------
struct Scanner {
    // Rc: lookahead (generic arrow, type assertion, regex di params)
    // meng-clone Scanner; dengan Vec itu O(n) per cek -> O(n^2) modul
    // besar. Rc membuat clone O(1).
    chars: Rc<Vec<char>>,
    pos: usize,
}

impl Scanner {
    fn new(s: &str) -> Self {
        Scanner { chars: Rc::new(s.chars().collect()), pos: 0 }
    }
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }
    fn peek_at(&self, n: usize) -> Option<char> {
        self.chars.get(self.pos + n).copied()
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }
    fn starts_with(&self, s: &str) -> bool {
        s.chars()
            .enumerate()
            .all(|(i, c)| self.peek_at(i) == Some(c))
    }
    fn skip_ws_comments(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => {
                    self.pos += 1;
                }
                Some('/') if self.peek_at(1) == Some('/') => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                Some('/') if self.peek_at(1) == Some('*') => {
                    self.pos += 2;
                    while self.pos < self.chars.len() && !self.starts_with("*/") {
                        self.pos += 1;
                    }
                    self.pos = (self.pos + 2).min(self.chars.len());
                }
                _ => break,
            }
        }
    }
    fn read_ident(&mut self) -> String {
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if c.is_alphanumeric() || c == '_' || c == '$' {
                s.push(c);
                self.pos += 1;
            } else {
                break;
            }
        }
        s
    }
    fn read_string(&mut self) -> String {
        // pos di quote pembuka; kembalikan isi mentah tanpa quote
        let q = self.bump().unwrap_or('"');
        let mut s = String::new();
        while let Some(c) = self.bump() {
            if c == '\\' {
                if let Some(n) = self.bump() {
                    s.push(n);
                }
            } else if c == q {
                break;
            } else {
                s.push(c);
            }
        }
        s
    }
}

fn is_ident_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}


/// Salin regex literal di posisi '/' (termasuk flag). WAJIB dipakai di
/// semua pass: regex berisi quote (mis. /[.?!]"?$/) kalau dibaca
/// sebagai string akan menelan kode sesudahnya (bug Sumur Part 3:
/// `export const Episode` lolos tanpa transformasi).
fn copy_regex(sc: &mut Scanner) {
    sc.bump(); // /
    let mut in_class = false;
    while let Some(ch) = sc.bump() {
        match ch {
            '\\' => { sc.bump(); }
            '[' => in_class = true,
            ']' => in_class = false,
            '/' if !in_class => break,
            '\n' => break,
            _ => {}
        }
    }
    while sc.peek().map(|c| c.is_alphabetic()).unwrap_or(false) {
        sc.bump();
    }
}

/// Lewati decorator @nama(.nama)*(\(...\))? berurutan.
fn skip_decorators(sc: &mut Scanner) {
    loop {
        sc.skip_ws_comments();
        if sc.peek() != Some('@') { return; }
        sc.bump();
        let _ = sc.read_ident();
        loop {
            let save = sc.pos;
            sc.skip_ws_comments();
            if sc.peek() == Some('.') {
                sc.bump(); sc.skip_ws_comments();
                let _ = sc.read_ident();
            } else { sc.pos = save; break; }
        }
        sc.skip_ws_comments();
        if sc.peek() == Some('(') {
            let mut depth = 0i32;
            while let Some(c) = sc.bump() {
                match c {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => { depth -= 1; if depth == 0 { break; } }
                    '"' | '\'' | '`' => { sc.pos -= 1; copy_string_like(sc); }
                    _ => {}
                }
            }
        }
    }
}

/// Span mentah decorator berurutan di posisi '@' (untuk diteruskan ke
/// transform_code yang menjalankan semantiknya).
fn read_decorators_raw(sc: &mut Scanner) -> String {
    let start = sc.pos;
    skip_decorators(sc);
    sc.chars[start..sc.pos].iter().collect()
}

/// Lewati ekspresi {...} seimbang mentah (isi JSX attr/children):
/// string/template/komentar/regex/JSX bersarang dikenali.
fn skip_balanced_expr_raw(sc: &mut Scanner, depth: usize) -> bool {
    if sc.peek() != Some('{') || depth > 400 { return false; }
    sc.bump();
    let mut brace = 1i32;
    let mut prev_sig: Option<char> = Some('{');
    let mut prev_ident = String::new();
    while let Some(c) = sc.peek() {
        match c {
            '"' | '\'' | '`' => { copy_string_like(sc); prev_sig = Some(c); prev_ident.clear(); }
            '/' if sc.peek_at(1) == Some('/') || sc.peek_at(1) == Some('*') => {
                sc.skip_ws_comments();
            }
            '/' if regex_allowed(prev_sig, &prev_ident) => {
                copy_regex(sc); prev_sig = Some('/'); prev_ident.clear();
            }
            '<' if jsx_allowed(prev_sig, &prev_ident)
                && (sc.peek_at(1).map(is_ident_start).unwrap_or(false)
                    || sc.peek_at(1) == Some('>'))
                && !generic_arrow_ahead(sc) =>
            {
                if skip_jsx_raw(sc, depth + 1) {
                    prev_sig = Some(')'); prev_ident.clear();
                } else {
                    sc.bump(); prev_sig = Some('<'); prev_ident.clear();
                }
            }
            '{' => { brace += 1; sc.bump(); prev_sig = Some('{'); prev_ident.clear(); }
            '}' => {
                brace -= 1; sc.bump();
                if brace == 0 { return true; }
                prev_sig = Some('}'); prev_ident.clear();
            }
            _ if is_ident_start(c) => {
                prev_ident = sc.read_ident();
                prev_sig = prev_ident.chars().last();
            }
            _ => {
                sc.bump();
                if !c.is_whitespace() {
                    prev_sig = Some(c);
                    if c != '.' { prev_ident.clear(); }
                }
            }
        }
    }
    false
}

/// Lewati satu elemen JSX mentah di posisi '<'. False (posisi
/// dipulihkan) bila ternyata bukan JSX (mis. generik/perbandingan).
fn skip_jsx_raw(sc: &mut Scanner, depth: usize) -> bool {
    if depth > 200 { return false; }
    let save = sc.pos;
    sc.bump(); // <
    if sc.peek() == Some('>') {
        sc.bump();
        return skip_jsx_children_raw(sc, depth);
    }
    let mut tag = String::new();
    while let Some(c) = sc.peek() {
        if c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '-' | ':') {
            tag.push(c); sc.bump();
        } else { break; }
    }
    if tag.is_empty() { sc.pos = save; return false; }
    // Komponen generik <List<Item> ... />
    if sc.peek() == Some('<') && !skip_balanced_angle(sc) {
        sc.pos = save; return false;
    }
    loop {
        sc.skip_ws_comments();
        match sc.peek() {
            Some('/') if sc.peek_at(1) == Some('>') => { sc.pos += 2; return true; }
            Some('>') => { sc.bump(); return skip_jsx_children_raw(sc, depth); }
            Some('{') => {
                if !skip_balanced_expr_raw(sc, depth + 1) { sc.pos = save; return false; }
            }
            Some(c) if is_ident_start(c) => {
                while let Some(ch) = sc.peek() {
                    if ch.is_alphanumeric() || matches!(ch, '_' | '$' | '-' | ':') {
                        sc.bump();
                    } else { break; }
                }
                sc.skip_ws_comments();
                if sc.peek() == Some('=') {
                    sc.bump(); sc.skip_ws_comments();
                    match sc.peek() {
                        Some('"') | Some('\'') => { sc.read_string(); }
                        Some('{') => {
                            if !skip_balanced_expr_raw(sc, depth + 1) {
                                sc.pos = save; return false;
                            }
                        }
                        _ => { sc.pos = save; return false; }
                    }
                }
            }
            _ => { sc.pos = save; return false; }
        }
    }
}

fn skip_jsx_children_raw(sc: &mut Scanner, depth: usize) -> bool {
    loop {
        match sc.peek() {
            None => return false,
            Some('<') if sc.peek_at(1) == Some('/') => {
                sc.pos += 2;
                while let Some(c) = sc.peek() {
                    sc.bump();
                    if c == '>' { break; }
                }
                return true;
            }
            Some('<') if sc.peek_at(1).map(is_ident_start).unwrap_or(false)
                || sc.peek_at(1) == Some('>') =>
            {
                if !skip_jsx_raw(sc, depth + 1) { sc.bump(); }
            }
            Some('{') => {
                if !skip_balanced_expr_raw(sc, depth + 1) { return false; }
            }
            Some(_) => { sc.bump(); }
        }
    }
}

/// Akhir span deklarasi namespace mentah; sc tepat setelah kata
/// `namespace`. None bila bukan pola namespace Nama(.Nama)* { ... }.
fn namespace_raw_end(sc: &Scanner) -> Option<usize> {
    let mut tmp = Scanner { chars: sc.chars.clone(), pos: sc.pos };
    loop {
        tmp.skip_ws_comments();
        if !tmp.peek().map(is_ident_start).unwrap_or(false) {
            return None;
        }
        tmp.read_ident();
        tmp.skip_ws_comments();
        if tmp.peek() == Some('.') {
            tmp.bump();
            continue;
        }
        break;
    }
    tmp.skip_ws_comments();
    if tmp.peek() != Some('{') {
        return None;
    }
    if skip_balanced_expr_raw(&mut tmp, 0) {
        Some(tmp.pos)
    } else {
        None
    }
}

/// enum TS -> objek JS. Nilai numerik auto-increment + reverse mapping,
/// string/computed sederhana dipertahankan.
fn parse_enum(sc: &mut Scanner, name: &str) -> String {
    // sc tepat setelah kata `enum`, sebelum nama (nama sudah dibaca caller? tidak:
    // caller memposisikan setelah `enum`; di sini baca nama bila belum)
    let _ = name;
    sc.skip_ws_comments();
    if sc.peek() != Some('{') {
        // bukan enum valid; kembalikan kosong
        return String::new();
    }
    sc.bump();
    let mut members: Vec<(String, Option<String>)> = Vec::new();
    loop {
        sc.skip_ws_comments();
        match sc.peek() {
            None => break,
            Some('}') => { sc.bump(); break; }
            Some(',') => { sc.bump(); continue; }
            Some('"') | Some('\'') => {
                let m = sc.read_string();
                sc.skip_ws_comments();
                let val = if sc.peek() == Some('=') {
                    sc.bump(); Some(read_enum_value(sc))
                } else { None };
                members.push((m, val));
            }
            Some(c) if is_ident_start(c) => {
                let m = sc.read_ident();
                sc.skip_ws_comments();
                let val = if sc.peek() == Some('=') {
                    sc.bump(); Some(read_enum_value(sc))
                } else { None };
                members.push((m, val));
            }
            _ => { sc.bump(); }
        }
    }
    // Merge deklarasi enum berulang + self-reference: objek lama
    // dipakai ulang (typeof guard untuk deklarasi pertama), nama enum
    // dan member sebelumnya terikat lokal di IIFE sehingga
    // enum E{A=1,B=A+1} dan B=E.A+1 jalan.
    let mut out = String::from("((__o)=>{let n=0;");
    out.push_str("Object.keys(__o).forEach(function(k){if(typeof __o[k]==='number')n=Math.max(n,__o[k]+1);});");
    if !name.is_empty() && is_ident_start(name.chars().next().unwrap_or(' ')) {
        out.push_str(&format!("const {name}=__o;"));
    }
    const RESERVED: &[&str] = &["default", "new", "delete", "typeof", "void",
        "in", "of", "instanceof", "return", "class", "function", "var",
        "let", "const", "enum", "extends", "super", "this", "null",
        "true", "false", "if", "else", "for", "while", "do", "switch",
        "case", "break", "continue", "try", "catch", "finally", "throw"];
    let mut declared: Vec<String> = Vec::new();
    for (m, val) in members {
        match val {
            Some(v) => {
                let v = transform_code(&v, false, &HashMap::new()).unwrap_or(v);
                out.push_str(&format!(
                    "__o['{}']=({});if(typeof __o['{}']==='number'){{n=__o['{}']+1;__o[__o['{}']]='{}';}}",
                    json_escape(&m), v.trim(), json_escape(&m), json_escape(&m),
                    json_escape(&m), json_escape(&m)));
            }
            None => {
                out.push_str(&format!("__o['{}']=n;__o[n]='{}';n++;",
                    json_escape(&m), json_escape(&m)));
            }
        }
        if m != name && !declared.contains(&m) && !RESERVED.contains(&m.as_str())
            && m.chars().next().map(is_ident_start).unwrap_or(false)
            && m.chars().all(is_ident_part)
        {
            declared.push(m.clone());
            out.push_str(&format!("const {m}=__o['{}'];", json_escape(&m)));
        }
    }
    if !name.is_empty() {
        out.push_str(&format!(
            "return __o;}})(typeof {name}!=='undefined'&&{name}||{{}})"));
    } else {
        out.push_str("return __o;})({})");
    }
    out
}

fn read_enum_value(sc: &mut Scanner) -> String {
    let mut depth = 0i32;
    let mut out = String::new();
    while let Some(c) = sc.peek() {
        match c {
            '(' | '[' | '{' => { depth += 1; out.push(c); sc.bump(); }
            ')' | ']' => { depth -= 1; out.push(c); sc.bump(); }
            '}' if depth == 0 => break,
            ',' if depth == 0 => break,
            '"' | '\'' | '`' => {
                let start = sc.pos;
                copy_string_like(sc);
                out.extend(&sc.chars[start..sc.pos]);
            }
            _ => { out.push(c); sc.bump(); }
        }
    }
    out
}

/// Lewati deklarasi `declare ...` sampai ';' atas atau blok seimbang.
fn skip_declare(sc: &mut Scanner) {
    let mut depth = 0i32;
    let mut seen_brace = false;
    while let Some(c) = sc.peek() {
        match c {
            '"' | '\'' | '`' => { copy_string_like(sc); continue; }
            '{' => { depth += 1; seen_brace = true; }
            '}' => {
                depth -= 1; sc.bump();
                if seen_brace && depth <= 0 {
                    sc.skip_ws_comments();
                    if sc.peek() == Some(';') { sc.bump(); }
                    return;
                }
                continue;
            }
            ';' if depth == 0 => { sc.bump(); return; }
            _ => {}
        }
        sc.bump();
    }
}


/// Parse {a, b as c, type D, 'str' as e} pada posisi '{'.
fn parse_named_imports(sc: &mut Scanner, named: &mut Vec<(String, String)>) {
    sc.bump(); // {
    loop {
        sc.skip_ws_comments();
        match sc.peek() {
            Some('}') => { sc.bump(); break; }
            Some(',') => { sc.bump(); continue; }
            None => break,
            _ => {}
        }
        // inline `type X` (tapi `type` sendiri bisa nama impor)
        let save = sc.pos;
        if sc.peek().map(is_ident_start).unwrap_or(false) {
            let w = sc.read_ident();
            if w == "type" {
                sc.skip_ws_comments();
                if sc.peek().map(is_ident_start).unwrap_or(false)
                    || matches!(sc.peek(), Some('"') | Some('\'')) {
                    // type-only: baca nama + as opsional, buang
                    if matches!(sc.peek(), Some('"') | Some('\'')) { sc.read_string(); }
                    else { sc.read_ident(); }
                    sc.skip_ws_comments();
                    if sc.starts_with("as") {
                        sc.pos += 2; sc.skip_ws_comments(); sc.read_ident();
                    }
                    continue;
                }
            }
            sc.pos = save;
        }
        let first = if matches!(sc.peek(), Some('"') | Some('\'')) {
            sc.read_string()
        } else {
            sc.read_ident()
        };
        sc.skip_ws_comments();
        let local = if sc.starts_with("as")
            && !sc.peek_at(2).map(is_ident_part).unwrap_or(false) {
            sc.pos += 2;
            sc.skip_ws_comments();
            sc.read_ident()
        } else {
            first.clone()
        };
        if !first.is_empty() && !local.is_empty() {
            named.push((first, local));
        }
    }
}


/// namespace TS -> objek JS (merge bila diulang). sc setelah `namespace`.
/// Mengembalikan (nama akar, JS).
fn transform_namespace(
    sc: &mut Scanner,
    is_tsx: bool,
    resolve: &dyn Fn(&str) -> Result<String, String>,
) -> Result<(String, String), String> {
    thread_local! {
        static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    let depth = DEPTH.with(|d| { let v = d.get() + 1; d.set(v); v });
    if depth > 64 {
        DEPTH.with(|d| d.set(d.get() - 1));
        return Err("namespace bersarang terlalu dalam (>64)".into());
    }
    let result = transform_namespace_inner(sc, is_tsx, resolve);
    DEPTH.with(|d| d.set(d.get() - 1));
    result
}

fn transform_namespace_inner(
    sc: &mut Scanner,
    is_tsx: bool,
    resolve: &dyn Fn(&str) -> Result<String, String>,
) -> Result<(String, String), String> {
    sc.skip_ws_comments();
    let mut parts: Vec<String> = Vec::new();
    loop {
        sc.skip_ws_comments();
        let name = sc.read_ident();
        if name.is_empty() { break; }
        parts.push(name);
        sc.skip_ws_comments();
        if sc.peek() == Some('.') { sc.bump(); continue; }
        break;
    }
    sc.skip_ws_comments();
    if parts.is_empty() || sc.peek() != Some('{') {
        return Err("namespace tanpa nama/blok tidak didukung".into());
    }
    sc.bump();
    let start = sc.pos;
    let mut depth = 1i32;
    let mut prev_sig: Option<char> = Some('{');
    let mut prev_ident = String::new();
    while sc.pos < sc.chars.len() && depth > 0 {
        let c = sc.chars[sc.pos];
        match c {
            '"' | '\'' | '`' => { copy_string_like(sc); prev_sig = Some(c); prev_ident.clear(); }
            '/' if sc.peek_at(1) == Some('/') || sc.peek_at(1) == Some('*') => {
                sc.skip_ws_comments();
            }
            '/' if regex_allowed(prev_sig, &prev_ident) => {
                copy_regex(sc); prev_sig = Some('/'); prev_ident.clear();
            }
            '<' if is_tsx && jsx_allowed(prev_sig, &prev_ident)
                && (sc.peek_at(1).map(is_ident_start).unwrap_or(false)
                    || sc.peek_at(1) == Some('>'))
                && !generic_arrow_ahead(sc) =>
            {
                if skip_jsx_raw(sc, 0) {
                    prev_sig = Some(')'); prev_ident.clear();
                } else {
                    sc.bump(); prev_sig = Some('<'); prev_ident.clear();
                }
            }
            '{' => { depth += 1; sc.bump(); prev_sig = Some('{'); prev_ident.clear(); }
            '}' => {
                depth -= 1;
                if depth == 0 { break; }
                sc.bump(); prev_sig = Some('}'); prev_ident.clear();
            }
            _ if is_ident_start(c) => {
                prev_ident = sc.read_ident();
                prev_sig = prev_ident.chars().last();
            }
            _ => {
                sc.bump();
                if !c.is_whitespace() { prev_sig = Some(c); if c != '.' { prev_ident.clear(); } }
            }
        }
    }
    let inner: String = sc.chars[start..sc.pos].iter().collect();
    if sc.peek() == Some('}') { sc.bump(); }
    let body = transform_module(&inner, is_tsx, resolve)?;
    let root = parts[0].clone();
    let mut js = format!("var {root};{root}={root}||{{}};");
    let mut path = root.clone();
    for part in &parts[1..] {
        path = format!("{path}.{part}");
        js.push_str(&format!("{path}={path}||{{}};"));
    }
    js.push_str(&format!(
        "(function(exports){{{body}\n}})({path});"));
    Ok((root, js))
}

/// Transform satu modul. `resolve` memetakan specifier impor ke id modul
/// final (atau error). Mengembalikan JS badan modul.
fn transform_module(
    src: &str,
    is_tsx: bool,
    resolve: &dyn Fn(&str) -> Result<String, String>,
) -> Result<String, String> {
    // Pass 1: kumpulkan impor (pernyataan import di awal baris/statement).
    let mut imports: Vec<(String, Vec<(String, String)>, Option<String>, Option<String>)> =
        Vec::new(); // (spec, [(imported,local)], default_local, namespace_local)
    let mut body = String::new();
    let mut sc = Scanner::new(src);
    let mut export_assigns: Vec<String> = Vec::new();
    let mut import_map: HashMap<String, String> = HashMap::new();
    // (spec, mode) mode: "*" | "* as ns" | "a as b,c"
    let mut reexports: Vec<(String, String)> = Vec::new();
    let mut mod_counter = 0usize;

    // Kita proses dalam dua tahap: pertama pisahkan pernyataan import/export
    // dengan scanner tingkat atas, sisanya ditransform di tahap kedua.
    // Untuk kesederhanaan, tahap ini memindai seluruh sumber dan mencatat
    // rentang import yang harus dibuang.
    let mut stripped = String::new();
    let mut prev_sig: Option<char> = None;
    let mut prev_ident = String::new();
    while sc.pos < sc.chars.len() {
        let c = sc.peek().unwrap();
        // String / template / komentar: salin apa adanya
        if c == '"' || c == '\'' || c == '`' {
            let start = sc.pos;
            copy_string_like(&mut sc);
            stripped.extend(&sc.chars[start..sc.pos]);
            prev_sig = Some(c);
            prev_ident.clear();
            continue;
        }
        if c == '/' && (sc.peek_at(1) == Some('/') || sc.peek_at(1) == Some('*')) {
            let start = sc.pos;
            sc.skip_ws_comments();
            stripped.extend(&sc.chars[start..sc.pos]);
            continue;
        }
        if c == '/' && regex_allowed(prev_sig, &prev_ident) {
            let start = sc.pos;
            copy_regex(&mut sc);
            stripped.extend(&sc.chars[start..sc.pos]);
            prev_sig = Some('/');
            prev_ident.clear();
            continue;
        }
        if c == '<' && is_tsx && jsx_allowed(prev_sig, &prev_ident)
            && (sc.peek_at(1).map(is_ident_start).unwrap_or(false)
                || sc.peek_at(1) == Some('>'))
            && !generic_arrow_ahead(&sc)
        {
            // Elemen JSX disalin mentah: tanpa ini </div> dibaca
            // sebagai regex dan menelan export/import berikutnya.
            let start = sc.pos;
            if skip_jsx_raw(&mut sc, 0) {
                stripped.extend(&sc.chars[start..sc.pos]);
                prev_sig = Some(')');
                prev_ident.clear();
                continue;
            }
        }
        if is_ident_start(c) {
            let start = sc.pos;
            let ident = sc.read_ident();
            if ident == "namespace" && prev_sig != Some('.') {
                // Namespace lokal disalin mentah utuh: export di
                // dalamnya adalah member namespace, bukan export
                // modul (dulu ter-hoist ke modul dan isi namespace
                // hilang saat runtime).
                if let Some(end) = namespace_raw_end(&sc) {
                    stripped.extend(&sc.chars[start..end]);
                    sc.pos = end;
                    prev_sig = Some('}');
                    prev_ident.clear();
                    continue;
                }
            }
            if ident == "import"
                && prev_sig != Some('.')
                && {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    let n = sc.peek();
                    sc.pos = save;
                    n != Some('(') && n != Some('.')
                }
            {
                // Parse pernyataan import
                sc.skip_ws_comments();
                // import X = require('...') / import X = Ns.Y -> jelas
                {
                    let save = sc.pos;
                    if sc.peek().map(is_ident_start).unwrap_or(false) {
                        let w = sc.read_ident();
                        sc.skip_ws_comments();
                        if sc.peek() == Some('=') && sc.peek_at(1) != Some('=') {
                            return Err(format!(
                                "import-equals 'import {w} = ...' belum didukung di HP; pakai import biasa"));
                        }
                    }
                    sc.pos = save;
                }
                // import type ... (tapi `import type from 'x'` = default bernama type)
                let mut type_only = false;
                let save = sc.pos;
                if sc.peek().map(is_ident_start).unwrap_or(false) {
                    let w = sc.read_ident();
                    if w == "type" {
                        sc.skip_ws_comments();
                        // type-only bila berikutnya {, *, atau ident bukan `from`
                        let is_type_only = match sc.peek() {
                            Some('{') | Some('*') => true,
                            Some(c) if is_ident_start(c) => {
                                let save2 = sc.pos;
                                let w2 = sc.read_ident();
                                sc.pos = save2;
                                w2 != "from"
                            }
                            _ => false,
                        };
                        if is_type_only {
                            type_only = true;
                        } else {
                            sc.pos = save;
                        }
                    } else {
                        sc.pos = save;
                    }
                }
                sc.skip_ws_comments();
                let mut named: Vec<(String, String)> = Vec::new();
                let mut default_local: Option<String> = None;
                let mut ns_local: Option<String> = None;
                let mut had_braces = false;
                if sc.peek() == Some('{') {
                    had_braces = true;
                    parse_named_imports(&mut sc, &mut named);
                } else if sc.peek() == Some('*') {
                    sc.bump();
                    sc.skip_ws_comments();
                    let _ = sc.read_ident(); // as
                    sc.skip_ws_comments();
                    ns_local = Some(sc.read_ident());
                } else if sc.peek().map(is_ident_start).unwrap_or(false) {
                    default_local = Some(sc.read_ident());
                    sc.skip_ws_comments();
                    if sc.peek() == Some(',') {
                        sc.bump();
                        sc.skip_ws_comments();
                        if sc.peek() == Some('{') {
                            had_braces = true;
                            parse_named_imports(&mut sc, &mut named);
                        } else if sc.peek() == Some('*') {
                            sc.bump();
                            sc.skip_ws_comments();
                            let _ = sc.read_ident(); // as
                            sc.skip_ws_comments();
                            ns_local = Some(sc.read_ident());
                        }
                    }
                }
                sc.skip_ws_comments();
                // from '...'
                if sc.peek().map(is_ident_start).unwrap_or(false) {
                    let _ = sc.read_ident();
                    sc.skip_ws_comments();
                }
                let spec = if matches!(sc.peek(), Some('"') | Some('\'')) {
                    sc.read_string()
                } else {
                    String::new()
                };
                sc.skip_ws_comments();
                // import assertions: assert {type:'json'} / with {...}
                {
                    let save = sc.pos;
                    if sc.peek().map(is_ident_start).unwrap_or(false) {
                        let w = sc.read_ident();
                        if w == "assert" || w == "with" {
                            sc.skip_ws_comments();
                            if sc.peek() == Some('{') {
                                let mut depth = 0i32;
                                while let Some(c) = sc.bump() {
                                    match c {
                                        '{' => depth += 1,
                                        '}' => { depth -= 1; if depth == 0 { break; } }
                                        '"' | '\'' | '`' => { sc.pos -= 1; copy_string_like(&mut sc); }
                                        _ => {}
                                    }
                                }
                            }
                        } else {
                            sc.pos = save;
                        }
                    }
                }
                sc.skip_ws_comments();
                if sc.peek() == Some(';') {
                    sc.bump();
                }
                // import type / import {type X} dari paket atau modul
                // yang tidak ada harus ter-erase total (tidak di-resolve).
                let elided = type_only
                    || (had_braces && named.is_empty()
                        && default_local.is_none() && ns_local.is_none());
                if !spec.is_empty() && !elided {
                    imports.push((spec, named, default_local, ns_local));
                }
                prev_sig = Some(';');
                prev_ident.clear();
                continue;
            }
            if ident == "export" && prev_sig != Some('.') {
                sc.skip_ws_comments();
                // export @decorator class ...: decorator diteruskan
                // ke stripped agar semantiknya dijalankan transform_code.
                let mut decorator_raw = String::new();
                if sc.peek() == Some('@') {
                    decorator_raw = read_decorators_raw(&mut sc);
                    sc.skip_ws_comments();
                }
                let save = sc.pos;
                let w = if sc.peek().map(is_ident_start).unwrap_or(false) {
                    sc.read_ident()
                } else {
                    String::new()
                };
                match w.as_str() {
                    "type" | "interface" => {
                        // export type {A}/* from '...' juga dibuang utuh
                        sc.skip_ws_comments();
                        if sc.peek() == Some('*') {
                            sc.bump();
                            sc.skip_ws_comments();
                            if sc.peek().map(is_ident_start).unwrap_or(false) {
                                let _ = sc.read_ident(); // as/from
                                sc.skip_ws_comments();
                                if sc.peek().map(is_ident_start).unwrap_or(false) {
                                    let _ = sc.read_ident();
                                    sc.skip_ws_comments();
                                }
                            }
                            if matches!(sc.peek(), Some('"') | Some('\'')) {
                                sc.read_string();
                            }
                            sc.skip_ws_comments();
                            if sc.peek() == Some(';') { sc.bump(); }
                            prev_sig = Some(';');
                            prev_ident.clear();
                            continue;
                        }
                        if sc.peek() == Some('{') {
                            let mut named = Vec::new();
                            parse_named_imports(&mut sc, &mut named);
                            sc.skip_ws_comments();
                            if sc.peek().map(is_ident_start).unwrap_or(false) {
                                let _ = sc.read_ident();
                                sc.skip_ws_comments();
                                if matches!(sc.peek(), Some('"') | Some('\'')) {
                                    sc.read_string();
                                }
                            }
                            sc.skip_ws_comments();
                            if sc.peek() == Some(';') { sc.bump(); }
                        } else {
                            skip_type_decl(&mut sc);
                        }
                        prev_sig = Some(';');
                        prev_ident.clear();
                        continue;
                    }
                    "declare" => {
                        skip_declare(&mut sc);
                        prev_sig = Some(';');
                        prev_ident.clear();
                        continue;
                    }
                    "default" => {
                        sc.skip_ws_comments();
                        // export default interface/type ... -> buang
                        let save2 = sc.pos;
                        let w2 = if sc.peek().map(is_ident_start).unwrap_or(false) {
                            sc.read_ident()
                        } else { String::new() };
                        if w2 == "interface" || w2 == "type" {
                            skip_type_decl(&mut sc);
                            prev_sig = Some(';');
                            prev_ident.clear();
                            continue;
                        }
                        sc.pos = save2;
                        let mut default_decorator = String::new();
                        if sc.peek() == Some('@') {
                            default_decorator = read_decorators_raw(&mut sc);
                            sc.skip_ws_comments();
                        }
                        // export default abstract class -> buang abstract
                        let save3 = sc.pos;
                        if sc.peek().map(is_ident_start).unwrap_or(false) {
                            let w3 = sc.read_ident();
                            if w3 != "abstract" { sc.pos = save3; }
                        }
                        stripped.push_str("exports.default=");
                        stripped.push_str(&default_decorator);
                        prev_sig = Some('=');
                        prev_ident.clear();
                        continue;
                    }
                    "enum" => {
                        sc.skip_ws_comments();
                        let name = sc.read_ident();
                        let obj = parse_enum(&mut sc, &name);
                        stripped.push_str(&format!("var {name}={obj};"));
                        export_assigns.push(format!(
                            "Object.defineProperty(exports,'{name}',{{enumerable:true,get:()=>{name}}});"));
                        prev_sig = Some(';');
                        prev_ident.clear();
                        continue;
                    }
                    "namespace" => {
                        let (name, js) = transform_namespace(&mut sc, is_tsx, resolve)?;
                        stripped.push_str(&js);
                        export_assigns.push(format!(
                            "Object.defineProperty(exports,'{name}',{{enumerable:true,get:()=>{name}}});"));
                        prev_sig = Some(';');
                        prev_ident.clear();
                        continue;
                    }
                    "abstract" => {
                        // export abstract class Foo ... -> class Foo
                        sc.skip_ws_comments();
                        let save2 = sc.pos;
                        let w2 = sc.read_ident();
                        if w2 == "class" {
                            stripped.push_str(&decorator_raw);
                            stripped.push_str("class ");
                            sc.skip_ws_comments();
                            let name = sc.read_ident();
                            if !name.is_empty() {
                                export_assigns.push(format!(
                                    "Object.defineProperty(exports,'{name}',{{enumerable:true,get:()=>{name}}});"));
                            }
                            sc.pos = save2;
                            // lewati kata class di stripped? sudah ditulis;
                            // posisikan scanner setelah class
                            sc.skip_ws_comments();
                            let _ = sc.read_ident();
                            prev_sig = Some(' ');
                            prev_ident = "class".into();
                            continue;
                        }
                        return Err("export abstract selain class belum didukung".into());
                    }
                    "const" | "let" | "var" | "function" | "class" | "async" => {
                        // const enum
                        if w == "const" {
                            let save2 = sc.pos;
                            sc.skip_ws_comments();
                            let w2 = if sc.peek().map(is_ident_start).unwrap_or(false) {
                                sc.read_ident()
                            } else { String::new() };
                            if w2 == "enum" {
                                sc.skip_ws_comments();
                                let name = sc.read_ident();
                                let obj = parse_enum(&mut sc, &name);
                                stripped.push_str(&format!("var {name}={obj};"));
                                export_assigns.push(format!(
                                    "Object.defineProperty(exports,'{name}',{{enumerable:true,get:()=>{name}}});"));
                                prev_sig = Some(';');
                                prev_ident.clear();
                                continue;
                            }
                            sc.pos = save2;
                        }
                        if w == "function" || w == "async" {
                            // export [async] function[*] nama: prefix
                            // ditulis utuh SEKALI dan scanner maju
                            // melewati nama (dulu prefix ditulis lalu
                            // pos direset -> "async function * function*"
                            // SyntaxError).
                            if !decorator_raw.is_empty() {
                                return Err("decorator pada export function belum didukung di HP; pindahkan decorator ke class/member".into());
                            }
                            let mut prefix = String::new();
                            if w == "async" {
                                sc.skip_ws_comments();
                                let w2 = sc.read_ident();
                                if w2 != "function" {
                                    return Err(format!(
                                        "export async '{w2}' belum didukung di HP (hanya export async function)"));
                                }
                                prefix.push_str("async ");
                            }
                            prefix.push_str("function");
                            sc.skip_ws_comments();
                            if sc.peek() == Some('*') {
                                sc.bump();
                                prefix.push('*');
                            }
                            sc.skip_ws_comments();
                            let name = sc.read_ident();
                            if name.is_empty() {
                                return Err("export function tanpa nama tidak valid".into());
                            }
                            stripped.push_str(&format!("{prefix} {name}"));
                            export_assigns.push(format!(
                                "Object.defineProperty(exports,'{name}',{{enumerable:true,get:()=>{name}}});"));
                            prev_sig = name.chars().last();
                            prev_ident = name;
                            continue;
                        }
                        if !decorator_raw.is_empty() && w != "class" {
                            return Err(format!(
                                "decorator pada export {w} belum didukung di HP; decorator hanya untuk class/member"));
                        }
                        stripped.push_str(&decorator_raw);
                        stripped.push_str(&w);
                        stripped.push(' ');
                        let save2 = sc.pos;
                        sc.skip_ws_comments();
                        let names = if matches!(w.as_str(), "const" | "let" | "var") {
                            declarator_names(&sc.chars, sc.pos, is_tsx)
                        } else {
                            let mut sc2 = Scanner { chars: sc.chars.clone(), pos: sc.pos };
                            let name = sc2.read_ident();
                            if name.is_empty() { Vec::new() } else { vec![name] }
                        };
                        sc.pos = save2;
                        for name in names {
                            if w == "let" || w == "var" {
                                export_assigns.push(format!(
                                    "Object.defineProperty(exports,'{name}',{{enumerable:true,get:()=>{name},set:v=>{{ {name}=v; }}}});"
                                ));
                            } else {
                                export_assigns.push(format!(
                                    "Object.defineProperty(exports,'{name}',{{enumerable:true,get:()=>{name}}});"));
                            }
                        }
                        prev_sig = Some(' ');
                        prev_ident = w.clone();
                        continue;
                    }
                    "" => {
                        sc.pos = save;
                        sc.skip_ws_comments();
                        if sc.peek() == Some('*') {
                            // export * from '...' / export * as ns from '...'
                            sc.bump();
                            sc.skip_ws_comments();
                            let mut mode = "*".to_string();
                            let save2 = sc.pos;
                            if sc.peek().map(is_ident_start).unwrap_or(false) {
                                let w2 = sc.read_ident();
                                if w2 == "as" {
                                    sc.skip_ws_comments();
                                    mode = format!("* as {}", sc.read_ident());
                                } else {
                                    sc.pos = save2;
                                }
                            }
                            sc.skip_ws_comments();
                            if sc.peek().map(is_ident_start).unwrap_or(false) {
                                let _ = sc.read_ident(); // from
                                sc.skip_ws_comments();
                            }
                            let spec = if matches!(sc.peek(), Some('"') | Some('\'')) {
                                sc.read_string()
                            } else { String::new() };
                            sc.skip_ws_comments();
                            if sc.peek() == Some(';') { sc.bump(); }
                            if spec.is_empty() {
                                return Err("export * tanpa 'from' tidak valid".into());
                            }
                            reexports.push((spec, mode));
                            prev_sig = Some(';');
                            prev_ident.clear();
                            continue;
                        }
                        if sc.peek() == Some('{') {
                            let mut named = Vec::new();
                            parse_named_imports(&mut sc, &mut named);
                            sc.skip_ws_comments();
                            // re-export {a as b} from '...'
                            let save2 = sc.pos;
                            let mut spec = String::new();
                            if sc.peek().map(is_ident_start).unwrap_or(false) {
                                let w2 = sc.read_ident();
                                if w2 == "from" {
                                    sc.skip_ws_comments();
                                    if matches!(sc.peek(), Some('"') | Some('\'')) {
                                        spec = sc.read_string();
                                    }
                                } else {
                                    sc.pos = save2;
                                }
                            }
                            sc.skip_ws_comments();
                            if sc.peek() == Some(';') { sc.bump(); }
                            if !spec.is_empty() && !named.is_empty() {
                                let mode = named.iter()
                                    .map(|(a, b)| format!("{a} as {b}"))
                                    .collect::<Vec<_>>().join(",");
                                reexports.push((spec, mode));
                            } else {
                                for (first, exported) in named {
                                    export_assigns.push(format!(
                                        "Object.defineProperty(exports,'{exported}',{{enumerable:true,get:()=>{first}}});"));
                                }
                            }
                            prev_sig = Some(';');
                            prev_ident.clear();
                            continue;
                        }
                        return Err("export tidak dikenal di proyek (bentuk belum didukung)".into());
                    }
                    _ => {
                        return Err(format!(
                            "export '{w}' belum didukung di HP"));
                    }
                }
            }
            if (ident == "type" || ident == "interface")
                && prev_sig != Some('.')
                && matches!(prev_sig, None | Some(';') | Some('{') | Some('}') | Some('\n'))
            {
                // Deklarasi type/interface tingkat atas: buang.
                let save = sc.pos;
                sc.skip_ws_comments();
                if sc.peek().map(is_ident_start).unwrap_or(false) {
                    let _ = sc.read_ident();
                    sc.skip_ws_comments();
                    if matches!(sc.peek(), Some('=') | Some('{') | Some('<')) {
                        skip_type_decl(&mut sc);
                        prev_sig = Some(';');
                        continue;
                    }
                }
                sc.pos = save;
            }
            stripped.extend(&sc.chars[start..sc.pos]);
            prev_sig = ident.chars().last();
            prev_ident = ident;
            continue;
        }
        stripped.push(c);
        if !c.is_whitespace() {
            prev_sig = Some(c);
            if c != '.' { prev_ident.clear(); }
        }
        sc.pos += 1;
    }

    // Bangun import_map + prelude require
    let mut prelude = String::new();
    for (spec, named, default_local, ns_local) in &imports {
        let id = resolve(spec)?;
        let var = format!("__m{}", mod_counter);
        mod_counter += 1;
        prelude.push_str(&format!("const {var}=__require('{}');\n", json_escape(&id)));
        for (imported, local) in named {
            import_map.insert(local.clone(), format!("{var}.{imported}"));
        }
        if let Some(d) = default_local {
            import_map.insert(d.clone(), format!("{var}.default"));
        }
        if let Some(ns) = ns_local {
            import_map.insert(ns.clone(), var.clone());
        }
    }

    // Re-export: require + getter/assign di prelude
    for (spec, mode) in &reexports {
        let id = resolve(spec)?;
        let var = format!("__m{}", mod_counter);
        mod_counter += 1;
        prelude.push_str(&format!("const {var}=__require('{}');\n", json_escape(&id)));
        if mode == "*" {
            prelude.push_str(&format!(
                "Object.keys({var}).forEach(function(k){{if(k!=='default'&&!(k in exports))Object.defineProperty(exports,k,{{enumerable:true,get:function(){{return {var}[k];}}}});}});\n"));
        } else if let Some(ns) = mode.strip_prefix("* as ") {
            prelude.push_str(&format!(
                "Object.defineProperty(exports,'{ns}',{{enumerable:true,get:()=>{var}}});\n"));
        } else {
            for pair in mode.split(',') {
                if let Some((a, b)) = pair.split_once(" as ") {
                    prelude.push_str(&format!(
                        "Object.defineProperty(exports,'{b}',{{enumerable:true,get:()=>{var}.{a}}});\n"));
                }
            }
        }
    }
    let transformed = transform_code_r(&stripped, is_tsx, &import_map, resolve)?;
    body.push_str(&prelude);
    // Getter export di-hoist sebelum badan modul: circular import yang
    // mengakses fungsi/const setelah inisialisasi tetap jalan.
    for a in &export_assigns {
        body.push_str(a);
        body.push('\n');
    }
    body.push_str(&transformed);
    body.push('\n');
    Ok(body)
}


/// Nama-nama declarator pada `const a=1,b=f(2,3),c;` mulai dari pos
/// (tepat setelah kata const/let/var). Berhenti di `;` tingkat atas.
fn declarator_names(chars: &Rc<Vec<char>>, start: usize, is_tsx: bool) -> Vec<String> {
    let mut names = Vec::new();
    let mut i = start;
    let skip_ws = |mut i: usize| {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        i
    };
    loop {
        i = skip_ws(i);
        if i >= chars.len() {
            break;
        }
        if chars[i] == '{' || chars[i] == '[' {
            // Destructuring: kumpulkan ident di dalamnya (kasar tapi cukup:
            // nama properti ikut, tidak berbahaya sebagai exports ekstra
            // hanya bila juga variabel lokal; batasi ke pola {a, b: c}).
            let close = if chars[i] == '{' { '}' } else { ']' };
            i += 1;
            let mut depth = 1;
            let mut last_ident = String::new();
            while i < chars.len() && depth > 0 {
                let c = chars[i];
                if c == '{' || c == '[' {
                    depth += 1;
                    i += 1;
                } else if c == close || c == '}' || c == ']' {
                    depth -= 1;
                    if depth == 0 && !last_ident.is_empty() {
                        names.push(last_ident.clone());
                        last_ident.clear();
                    }
                    i += 1;
                } else if is_ident_start(c) {
                    let s0 = i;
                    while i < chars.len() && is_ident_part(chars[i]) {
                        i += 1;
                    }
                    last_ident = chars[s0..i].iter().collect();
                } else if c == ',' && depth == 1 {
                    if !last_ident.is_empty() {
                        names.push(last_ident.clone());
                        last_ident.clear();
                    }
                    i += 1;
                } else {
                    i += 1;
                }
            }
        } else if is_ident_start(chars[i]) {
            let s0 = i;
            while i < chars.len() && is_ident_part(chars[i]) {
                i += 1;
            }
            names.push(chars[s0..i].iter().collect());
        } else {
            break;
        }
        // Lewati anotasi tipe + initializer sampai koma/semicolon atas.
        let mut depth = 0i32;
        let mut next_declarator = false;
        let mut prev_sig: Option<char> = Some('=');
        let mut prev_id = String::new();
        while i < chars.len() {
            let c = chars[i];
            match c {
                '<' if is_tsx && jsx_allowed(prev_sig, &prev_id)
                    && chars.get(i + 1).map(|c| is_ident_start(*c) || *c == '>').unwrap_or(false) =>
                {
                    let mut tmp = Scanner { chars: Rc::clone(chars), pos: i };
                    if generic_arrow_ahead(&tmp) || !skip_jsx_raw(&mut tmp, 0) {
                        prev_sig = Some('<'); prev_id.clear(); i += 1;
                    } else {
                        i = tmp.pos; prev_sig = Some(')'); prev_id.clear();
                    }
                }
                '/' if regex_allowed(prev_sig, &prev_id)
                    && chars.get(i + 1).map(|c| *c != '/' && *c != '*').unwrap_or(false) =>
                {
                    let mut tmp = Scanner { chars: Rc::clone(chars), pos: i };
                    copy_regex(&mut tmp);
                    i = tmp.pos;
                    prev_sig = Some('/');
                    prev_id.clear();
                }
                '"' | '\'' | '`' => {
                    i += 1;
                    while i < chars.len() && chars[i] != c {
                        if chars[i] == '\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                    i += 1;
                }
                '/' if i + 1 < chars.len() && chars[i + 1] == '*' => {
                    i += 2;
                    while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                        i += 1;
                    }
                    i += 2;
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    prev_sig = Some(c); prev_id.clear();
                    i += 1;
                }
                ')' | ']' | '}' => {
                    if depth == 0 {
                        return names;
                    }
                    depth -= 1;
                    prev_sig = Some(c); prev_id.clear();
                    i += 1;
                }
                ',' if depth == 0 => {
                    i += 1;
                    next_declarator = true;
                    break;
                }
                ';' if depth == 0 => return names,
                _ if is_ident_start(c) => {
                    let s0 = i;
                    while i < chars.len() && is_ident_part(chars[i]) { i += 1; }
                    prev_id = chars[s0..i].iter().collect();
                    prev_sig = prev_id.chars().last();
                }
                _ => {
                    if !c.is_whitespace() {
                        prev_sig = Some(c);
                        if c != '.' { prev_id.clear(); }
                    }
                    i += 1;
                }
            }
        }
        if !next_declarator {
            break;
        }
    }
    names
}

fn copy_string_like(sc: &mut Scanner) {
    let q = sc.bump().unwrap_or('"');
    if q == '`' {
        while let Some(c) = sc.bump() {
            if c == '\\' {
                sc.bump();
            } else if c == '`' {
                break;
            } else if c == '$' && sc.peek() == Some('{') {
                sc.bump();
                let mut depth = 1;
                while depth > 0 {
                    match sc.bump() {
                        None => break,
                        Some('{') => depth += 1,
                        Some('}') => depth -= 1,
                        Some(sq @ ('"' | '\'' | '`')) => {
                            sc.pos -= 1;
                            let _ = sq;
                            copy_string_like(sc);
                        }
                        _ => {}
                    }
                }
            }
        }
    } else {
        while let Some(c) = sc.bump() {
            if c == '\\' {
                sc.bump();
            } else if c == q {
                break;
            }
        }
    }
}

/// Lewati deklarasi type/interface: sampai ';' di kedalaman 0 atau
/// blok {...} seimbang selesai.
fn skip_type_decl(sc: &mut Scanner) {
    let mut depth = 0i32;
    let mut seen_brace = false;
    while let Some(c) = sc.peek() {
        match c {
            '"' | '\'' | '`' => {
                copy_string_like(sc);
                continue;
            }
            '/' if sc.peek_at(1).map(|c| c != '/' && c != '*').unwrap_or(false) => {
                // regex di dalam type literal jarang, tapi jangan sampai
                // quote di dalamnya menelan sisa deklarasi
                copy_regex(sc);
                continue;
            }
            '{' => {
                depth += 1;
                seen_brace = true;
            }
            '}' => {
                depth -= 1;
                sc.bump();
                if seen_brace && depth <= 0 {
                    sc.skip_ws_comments();
                    if sc.peek() == Some(';') {
                        sc.bump();
                    }
                    return;
                }
                continue;
            }
            ';' if depth == 0 => {
                sc.bump();
                return;
            }
            _ => {}
        }
        sc.bump();
    }
}

/// Transform kode: JSX -> h(), strip anotasi TS ringan, rewrite impor.
fn transform_code(
    src: &str,
    is_tsx: bool,
    import_map: &HashMap<String, String>,
) -> Result<String, String> {
    transform_code_r(src, is_tsx, import_map, &|spec| {
        Err(format!("dynamic import '{spec}' tidak bisa di-resolve di konteks ini"))
    })
}

fn transform_code_r(
    src: &str,
    is_tsx: bool,
    import_map: &HashMap<String, String>,
    resolve: &dyn Fn(&str) -> Result<String, String>,
) -> Result<String, String> {
    let mut sc = Scanner::new(src);
    let mut out = String::new();
    transform_into(&mut sc, is_tsx, import_map, resolve, &mut out, false, true, false)?;
    Ok(out)
}

struct ClassFrame {
    return_name: String,
    decorators: Vec<String>,
    member_apps: Vec<String>,
    wrapped: bool,
}

struct PendingClass {
    body_pos: Option<usize>,
    return_name: String,
    decorators: Vec<String>,
    wrapped: bool,
    insert_name: bool,
}

/// Nama + posisi '{' badan class; sc tepat setelah kata `class`.
fn class_lookahead(sc: &Scanner) -> (Option<String>, Option<usize>) {
    let mut tmp = Scanner { chars: sc.chars.clone(), pos: sc.pos };
    tmp.skip_ws_comments();
    let mut name = None;
    if tmp.peek().map(is_ident_start).unwrap_or(false) {
        let save = tmp.pos;
        let w = tmp.read_ident();
        if w != "extends" {
            name = Some(w);
        } else {
            tmp.pos = save;
        }
    }
    tmp.skip_ws_comments();
    if tmp.peek() == Some('<') {
        let save = tmp.pos;
        if !skip_balanced_angle(&mut tmp) {
            tmp.pos = save;
        }
    }
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut prev_sig: Option<char> = Some('s');
    let mut prev_ident = String::new();
    while let Some(c) = tmp.peek() {
        match c {
            '"' | '\'' | '`' => { copy_string_like(&mut tmp); prev_sig = Some(c); prev_ident.clear(); }
            '/' if tmp.peek_at(1) == Some('/') || tmp.peek_at(1) == Some('*') => {
                tmp.skip_ws_comments();
            }
            '/' if regex_allowed(prev_sig, &prev_ident) => {
                copy_regex(&mut tmp); prev_sig = Some('/'); prev_ident.clear();
            }
            '<' if jsx_allowed(prev_sig, &prev_ident)
                && (tmp.peek_at(1).map(is_ident_start).unwrap_or(false)
                    || tmp.peek_at(1) == Some('>'))
                && !generic_arrow_ahead(&tmp) =>
            {
                if skip_jsx_raw(&mut tmp, 0) {
                    prev_sig = Some(')'); prev_ident.clear();
                } else {
                    tmp.bump(); prev_sig = Some('<'); prev_ident.clear();
                }
            }
            '(' => { paren += 1; tmp.bump(); prev_sig = Some('('); prev_ident.clear(); }
            ')' => { paren -= 1; tmp.bump(); prev_sig = Some(')'); prev_ident.clear(); }
            '[' => { bracket += 1; tmp.bump(); prev_sig = Some('['); prev_ident.clear(); }
            ']' => { bracket -= 1; tmp.bump(); prev_sig = Some(']'); prev_ident.clear(); }
            '{' if paren == 0 && bracket == 0 => return (name, Some(tmp.pos)),
            ';' if paren == 0 && bracket == 0 => return (name, None),
            _ if is_ident_start(c) => {
                prev_ident = tmp.read_ident();
                prev_sig = prev_ident.chars().last();
            }
            _ => {
                tmp.bump();
                if !c.is_whitespace() {
                    prev_sig = Some(c);
                    if c != '.' { prev_ident.clear(); }
                }
            }
        }
    }
    (name, None)
}

/// Ada decorator di level member dalam badan class di body_pos?
fn class_body_has_decorator(sc: &Scanner, body_pos: usize) -> bool {
    let mut tmp = Scanner { chars: sc.chars.clone(), pos: body_pos };
    tmp.bump(); // {
    let mut brace = 1i32;
    let mut prev_sig: Option<char> = Some('{');
    let mut prev_ident = String::new();
    while let Some(c) = tmp.peek() {
        match c {
            '"' | '\'' | '`' => { copy_string_like(&mut tmp); prev_sig = Some(c); prev_ident.clear(); }
            '/' if tmp.peek_at(1) == Some('/') || tmp.peek_at(1) == Some('*') => {
                tmp.skip_ws_comments();
            }
            '/' if regex_allowed(prev_sig, &prev_ident) => {
                copy_regex(&mut tmp); prev_sig = Some('/'); prev_ident.clear();
            }
            '@' if brace == 1 => return true,
            '{' => { brace += 1; tmp.bump(); prev_sig = Some('{'); prev_ident.clear(); }
            '}' => {
                brace -= 1; tmp.bump();
                if brace == 0 { return false; }
                prev_sig = Some('}'); prev_ident.clear();
            }
            _ if is_ident_start(c) => {
                prev_ident = tmp.read_ident();
                prev_sig = prev_ident.chars().last();
            }
            _ => {
                tmp.bump();
                if !c.is_whitespace() {
                    prev_sig = Some(c);
                    if c != '.' { prev_ident.clear(); }
                }
            }
        }
    }
    false
}

fn prepare_class(
    sc: &Scanner,
    decorators: Option<(Vec<String>, bool)>,
    is_declaration: bool,
    anon_seq: &mut usize,
) -> Result<(Option<PendingClass>, String), String> {
    let (name, body_pos) = class_lookahead(sc);
    let (decorators, decl_from_decorator) = match decorators {
        Some((d, decl)) => (d, decl),
        None => (Vec::new(), is_declaration),
    };
    if body_pos.is_none() {
        if !decorators.is_empty() {
            return Err("decorator pada declare class tanpa badan belum didukung di HP".into());
        }
        return Ok((None, String::new()));
    }
    let has_member_decorator = body_pos
        .map(|pos| class_body_has_decorator(sc, pos))
        .unwrap_or(false);
    let wrapped = !decorators.is_empty() || has_member_decorator;
    if wrapped && name.is_none() && decl_from_decorator {
        return Err("decorator pada class declaration tanpa nama tidak valid".into());
    }
    let insert_name = wrapped && name.is_none();
    let return_name = match &name {
        Some(n) => n.clone(),
        None => {
            *anon_seq += 1;
            format!("__c2vCls{}", anon_seq)
        }
    };
    let prefix = if wrapped {
        if decl_from_decorator {
            format!("let {return_name}=(function(){{")
        } else {
            "(function(){".to_string()
        }
    } else {
        String::new()
    };
    Ok((Some(PendingClass {
        body_pos,
        return_name,
        decorators,
        wrapped,
        insert_name,
    }), prefix))
}

fn await_allowed_now(
    brace_is_fn: &[bool],
    brace_is_async_fn: &[bool],
    arrow_scopes: &[(bool, i32, i32, usize)],
    async_ctx: bool,
) -> bool {
    if let Some((is_async, _, _, brace_len)) = arrow_scopes.last() {
        if *brace_len >= brace_is_fn.len() {
            return *is_async;
        }
    }
    for i in (0..brace_is_fn.len()).rev() {
        if brace_is_fn[i] {
            return brace_is_async_fn[i];
        }
    }
    async_ctx
}

/// Proses sampai akhir atau (bila stop_at_brace) '}' penutup kedalaman 0
/// (tidak dikonsumsi). Mengembalikan prev_sig terakhir.
fn transform_into(
    sc: &mut Scanner,
    is_tsx: bool,
    import_map: &HashMap<String, String>,
    resolve: &dyn Fn(&str) -> Result<String, String>,
    out: &mut String,
    stop_at_brace: bool,
    top_level: bool,
    async_ctx: bool,
) -> Result<Option<char>, String> {
    thread_local! {
        static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    let depth = DEPTH.with(|d| { let v = d.get() + 1; d.set(v); v });
    if depth > 400 {
        DEPTH.with(|d| d.set(d.get() - 1));
        return Err("ekspresi bersarang terlalu dalam (>400); sederhanakan proyek".into());
    }
    let result = transform_into_inner(
        sc, is_tsx, import_map, resolve, out, stop_at_brace, top_level, async_ctx);
    DEPTH.with(|d| d.set(d.get() - 1));
    result
}

fn transform_into_inner(
    sc: &mut Scanner,
    is_tsx: bool,
    import_map: &HashMap<String, String>,
    resolve: &dyn Fn(&str) -> Result<String, String>,
    out: &mut String,
    stop_at_brace: bool,
    top_level: bool,
    async_ctx: bool,
) -> Result<Option<char>, String> {
    let mut prev_sig: Option<char> = None;
    let mut prev_ident = String::new();
    let mut depth_brace = 0i32;
    let mut brace_is_object: Vec<bool> = Vec::new();
    let mut brace_is_class: Vec<bool> = Vec::new();
    let mut pending_class = false;
    let mut class_extends = false;
    let mut pending_param_props: Vec<String> = Vec::new();
    // Konteks class/decorator/async untuk semantik decorator, modifier
    // member, dan deteksi top-level await yang akurat.
    let mut brace_is_fn: Vec<bool> = Vec::new();
    let mut brace_is_async_fn: Vec<bool> = Vec::new();
    let mut brace_class_frames: Vec<Option<ClassFrame>> = Vec::new();
    let mut pending_classes: Vec<PendingClass> = Vec::new();
    let mut next_class_decorators: Option<(Vec<String>, bool)> = None;
    let mut anon_class_seq = 0usize;
    let mut paren_depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut paren_prev: Vec<String> = Vec::new();
    let mut last_closed_paren_prev = String::new();
    let mut arrow_scopes: Vec<(bool, i32, i32, usize)> = Vec::new();
    let mut pending_arrow_body: Option<bool> = None;
    let mut pending_async_arrow = false;
    let mut pending_async_fn = false;
    let mut pending_async_method = false;
    let mut next_paren_is_for_await = false;
    let _ = top_level;
    while let Some(c) = sc.peek() {
        if stop_at_brace && c == '}' && depth_brace == 0 {
            break;
        }
        if let Some(is_async) = pending_arrow_body {
            let is_comment = c == '/'
                && matches!(sc.peek_at(1), Some('/') | Some('*'));
            if !c.is_whitespace() && c != '{' && !is_comment {
                arrow_scopes.push((is_async, paren_depth, bracket_depth,
                    brace_is_fn.len()));
                pending_arrow_body = None;
            }
        }
        match c {
            '"' | '\'' => {
                let start = sc.pos;
                copy_string_like(sc);
                out.extend(&sc.chars[start..sc.pos]);
                prev_sig = Some(c);
                prev_ident.clear();
            }
            '`' => {
                // Template literal: salin, tapi transform ${...}
                out.push('`');
                sc.bump();
                loop {
                    match sc.peek() {
                        None => break,
                        Some('\\') => {
                            out.push('\\');
                            sc.bump();
                            if let Some(n) = sc.bump() {
                                out.push(n);
                            }
                        }
                        Some('`') => {
                            out.push('`');
                            sc.bump();
                            break;
                        }
                        Some('$') if sc.peek_at(1) == Some('{') => {
                            out.push_str("${");
                            sc.pos += 2;
                            transform_into(sc, is_tsx, import_map, resolve, out, true, false,
                                await_allowed_now(&brace_is_fn, &brace_is_async_fn, &arrow_scopes, async_ctx))?;
                            if sc.peek() == Some('}') {
                                out.push('}');
                                sc.bump();
                            }
                        }
                        Some(ch) => {
                            out.push(ch);
                            sc.bump();
                        }
                    }
                }
                prev_sig = Some('`');
                prev_ident.clear();
            }
            '/' if sc.peek_at(1) == Some('/') || sc.peek_at(1) == Some('*') => {
                let start = sc.pos;
                sc.skip_ws_comments();
                out.extend(&sc.chars[start..sc.pos]);
            }
            '/' if regex_allowed(prev_sig, &prev_ident) => {
                // Regex literal
                out.push('/');
                sc.bump();
                let mut in_class = false;
                while let Some(ch) = sc.bump() {
                    out.push(ch);
                    match ch {
                        '\\' => {
                            if let Some(n) = sc.bump() {
                                out.push(n);
                            }
                        }
                        '[' => in_class = true,
                        ']' => in_class = false,
                        '/' if !in_class => break,
                        '\n' => break,
                        _ => {}
                    }
                }
                while sc.peek().map(|c| c.is_alphabetic()).unwrap_or(false) {
                    out.push(sc.bump().unwrap());
                }
                prev_sig = Some('/');
                prev_ident.clear();
            }
            '@' => {
                // Decorator: jalankan semantik dasar (class/member),
                // bentuk lain error jelas, tidak dibuang diam-diam.
                let is_declaration = matches!(prev_sig,
                    None | Some(';') | Some('{') | Some('}'));
                let in_class_member = brace_is_class.last().copied().unwrap_or(false);
                let mut decorators: Vec<String> = Vec::new();
                while sc.peek() == Some('@') {
                    sc.bump();
                    sc.skip_ws_comments();
                    let start = sc.pos;
                    if sc.peek() == Some('(') {
                        let mut depth = 0i32;
                        while let Some(ch) = sc.bump() {
                            match ch {
                                '(' | '[' | '{' => depth += 1,
                                ')' | ']' | '}' => {
                                    depth -= 1;
                                    if depth == 0 { break; }
                                }
                                '"' | '\'' | '`' => {
                                    sc.pos -= 1; copy_string_like(sc);
                                }
                                _ => {}
                            }
                        }
                    } else if sc.peek().map(is_ident_start).unwrap_or(false) {
                        let _ = sc.read_ident();
                        loop {
                            let save = sc.pos;
                            sc.skip_ws_comments();
                            if sc.peek() == Some('.') {
                                sc.bump(); sc.skip_ws_comments();
                                let _ = sc.read_ident();
                            } else if sc.peek() == Some('[') {
                                let mut depth = 0i32;
                                while let Some(ch) = sc.bump() {
                                    match ch {
                                        '[' | '(' | '{' => depth += 1,
                                        ']' | ')' | '}' => {
                                            depth -= 1;
                                            if depth == 0 { break; }
                                        }
                                        '"' | '\'' | '`' => {
                                            sc.pos -= 1; copy_string_like(sc);
                                        }
                                        _ => {}
                                    }
                                }
                            } else {
                                sc.pos = save;
                                break;
                            }
                        }
                        sc.skip_ws_comments();
                        if sc.peek() == Some('(') {
                            let mut depth = 0i32;
                            while let Some(ch) = sc.bump() {
                                match ch {
                                    '(' | '[' | '{' => depth += 1,
                                    ')' | ']' | '}' => {
                                        depth -= 1;
                                        if depth == 0 { break; }
                                    }
                                    '"' | '\'' | '`' => {
                                        sc.pos -= 1; copy_string_like(sc);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    } else {
                        return Err("decorator tidak valid di proyek".into());
                    }
                    let raw: String = sc.chars[start..sc.pos].iter().collect();
                    let expr = transform_code_r(&raw, is_tsx, import_map, resolve)?;
                    decorators.push(expr.trim().to_string());
                    sc.skip_ws_comments();
                }
                // Urutan aplikasi legacy: decorator terdekat target dulu.
                decorators.reverse();
                // Lookahead target decorator.
                let mut look = Scanner { chars: sc.chars.clone(), pos: sc.pos };
                look.skip_ws_comments();
                let mut words: Vec<String> = Vec::new();
                {
                    let mut l2 = Scanner { chars: sc.chars.clone(), pos: sc.pos };
                    for _ in 0..6 {
                        l2.skip_ws_comments();
                        if l2.peek() == Some('*') {
                            words.push("*".into());
                            l2.bump();
                        } else if l2.peek().map(is_ident_start).unwrap_or(false) {
                            words.push(l2.read_ident());
                        } else {
                            break;
                        }
                    }
                }
                let first = words.first().cloned().unwrap_or_default();
                let is_class_target = first == "class"
                    || (first == "abstract"
                        && words.get(1).map(|w| w == "class").unwrap_or(false));
                if is_class_target {
                    next_class_decorators = Some((decorators, is_declaration));
                    prev_sig = Some(' ');
                    prev_ident = "__decorator".into();
                    continue;
                }
                if first == "accessor" {
                    return Err("decorator pada accessor belum didukung di HP; pakai field biasa + decorator member".into());
                }
                if in_class_member {
                    // Member: lewati modifier untuk nama + static.
                    let mut idx = 0usize;
                    let mut is_static = false;
                    while idx < words.len() {
                        match words[idx].as_str() {
                            "static" => { is_static = true; idx += 1; }
                            "public" | "private" | "protected" | "readonly"
                            | "override" | "abstract" | "declare"
                            | "async" | "get" | "set" | "*" => { idx += 1; }
                            _ => break,
                        }
                    }
                    let member = words.get(idx).cloned().unwrap_or_default();
                    if member.is_empty() {
                        return Err("decorator member tanpa nama member (mis. #private) belum didukung di HP".into());
                    }
                    if member == "constructor" {
                        return Err("decorator pada constructor belum didukung di HP".into());
                    }
                    let frame = brace_class_frames.last_mut()
                        .and_then(|f| f.as_mut());
                    match frame {
                        Some(frame) => {
                            let target = if is_static {
                                frame.return_name.clone()
                            } else {
                                format!("{}.prototype", frame.return_name)
                            };
                            frame.member_apps.push(format!(
                                "__decorateMember({target},'{}',[{}]);",
                                json_escape(&member), decorators.join(",")));
                        }
                        None => {
                            return Err("decorator member di luar class belum didukung di HP".into());
                        }
                    }
                    // Konteks awal member untuk modifier/field berikutnya.
                    prev_sig = Some('{');
                    prev_ident = "__modifier".into();
                    continue;
                }
                if matches!(prev_sig, Some('(') | Some(',')) {
                    return Err(format!(
                        "decorator parameter '@{first}' belum didukung di HP; hapus decorator parameter atau pindahkan logikanya ke constructor"));
                }
                return Err(format!(
                    "decorator '@{first}' pada {first} belum didukung di HP; decorator hanya untuk class dan member class"));
            }
            '<' if generic_arrow_ahead(sc) && jsx_allowed(prev_sig, &prev_ident) => {
                // Arrow generik <T,>(x:T)=>x / <T extends U>(...)=>...
                skip_balanced_angle(sc);
            }
            '<' if !is_tsx
                && sc.peek_at(1).map(is_ident_start).unwrap_or(false)
                && jsx_allowed(prev_sig, &prev_ident)
                && type_assertion_ahead(sc) =>
            {
                // Assertion gaya lama <string>x di .ts
                skip_balanced_angle(sc);
            }
            '<' if is_tsx
                && (sc.peek_at(1).map(is_ident_start).unwrap_or(false)
                    || sc.peek_at(1) == Some('>'))
                && jsx_allowed(prev_sig, &prev_ident) =>
            {
                let el = parse_jsx(sc, import_map, resolve,
                    await_allowed_now(&brace_is_fn, &brace_is_async_fn, &arrow_scopes, async_ctx))?;
                out.push_str(&el);
                prev_sig = Some(')');
                prev_ident.clear();
            }
            '(' => {
                // Mungkin daftar parameter: cek apakah diikuti => atau {
                // dan mengandung anotasi ':' tingkat atas -> strip anotasi.
                if let Some((params, param_props)) = try_strip_params(sc, is_tsx, import_map, &prev_ident, prev_sig)? {
                    if prev_ident == "constructor" && !class_extends {
                        pending_param_props = param_props;
                    }
                    last_closed_paren_prev =
                        if next_paren_is_for_await && prev_ident == "await" {
                            next_paren_is_for_await = false;
                            "for".to_string()
                        } else {
                            prev_ident.clone()
                        };
                    out.push_str(&params);
                    prev_sig = Some(')');
                    prev_ident.clear();
                } else {
                    if next_paren_is_for_await && prev_ident == "await" {
                        paren_prev.push("for".to_string());
                        next_paren_is_for_await = false;
                    } else {
                        paren_prev.push(prev_ident.clone());
                    }
                    paren_depth += 1;
                    out.push('(');
                    sc.bump();
                    prev_sig = Some('(');
                    prev_ident.clear();
                }
            }
            '!' if sc.peek_at(1) != Some('=')
                && (matches!(prev_sig, Some(')') | Some(']') | Some('\"') | Some('\'') | Some('`'))
                    || (!prev_ident.is_empty()
                        // Keyword yang mengharapkan ekspresi: `else!0`,
                        // `return!0` (minified three.js) adalah NOT
                        // logika, bukan non-null assertion.
                        && !matches!(
                            prev_ident.as_str(),
                            "else" | "return" | "typeof" | "void" | "delete" | "in" | "of"
                                | "instanceof" | "new" | "case" | "do" | "yield" | "await"
                                | "throw"
                        ))) =>
            {
                // Non-null assertion TS: getContext('2d')! / x!.y
                sc.bump();
            }
            ':' if prev_sig == Some(')') => {
                // Anotasi return type: ): Type { atau ): Type =>
                let save = sc.pos;
                sc.bump();
                sc.skip_ws_comments();
                if sc.peek().map(is_ident_start).unwrap_or(false)
                    || matches!(sc.peek(), Some('{') | Some('[') | Some('('))
                {
                    skip_type_expr(sc);
                    sc.skip_ws_comments();
                    if sc.peek() == Some('{') || sc.starts_with("=>") {
                        prev_sig = Some(')');
                        continue;
                    }
                }
                sc.pos = save;
                out.push(':');
                sc.bump();
                prev_sig = Some(':');
                prev_ident.clear();
            }
            '{' => {
                depth_brace += 1;
                let class_idx = pending_classes.iter()
                    .position(|pc| pc.body_pos == Some(sc.pos));
                let is_class_body = class_idx.is_some();
                if let Some(idx) = class_idx {
                    let pc = pending_classes.remove(idx);
                    brace_class_frames.push(Some(ClassFrame {
                        return_name: pc.return_name,
                        decorators: pc.decorators,
                        member_apps: Vec::new(),
                        wrapped: pc.wrapped,
                    }));
                    pending_class = !pending_classes.is_empty();
                    class_extends = false;
                } else {
                    brace_class_frames.push(None);
                }
                brace_is_class.push(is_class_body);
                let arrow_async = pending_arrow_body.take();
                let is_fn_body = arrow_async.is_some()
                    || (prev_sig == Some(')')
                        && !matches!(last_closed_paren_prev.as_str(),
                            "" | "if" | "for" | "while" | "switch" | "catch"
                            | "with"));
                brace_is_fn.push(is_fn_body && !is_class_body);
                brace_is_async_fn.push(
                    arrow_async.unwrap_or(false)
                        || (is_fn_body && (pending_async_fn || pending_async_method)));
                if is_fn_body {
                    pending_async_fn = false;
                    pending_async_method = false;
                }
                brace_is_object.push(matches!(
                    prev_sig,
                    Some('=') | Some(':') | Some(',') | Some('(') | Some('[') | Some('?')
                ) || prev_ident == "return"
                    || (stop_at_brace && depth_brace == 1 && prev_sig.is_none()));
                out.push('{');
                sc.bump();
                if !pending_param_props.is_empty() {
                    for name in pending_param_props.drain(..) {
                        out.push_str(&format!("this.{name}={name};"));
                    }
                }
                prev_sig = Some('{');
                prev_ident.clear();
            }
            '}' => {
                depth_brace -= 1;
                brace_is_object.pop();
                brace_is_class.pop();
                brace_is_fn.pop();
                brace_is_async_fn.pop();
                let frame = brace_class_frames.pop().flatten();
                out.push('}');
                sc.bump();
                if let Some(frame) = frame {
                    if frame.wrapped {
                        for app in &frame.member_apps {
                            out.push_str(app);
                        }
                        out.push_str(&format!(
                            "return __decorateClass([{}],{});}})()",
                            frame.decorators.join(","), frame.return_name));
                    } else {
                        for app in &frame.member_apps {
                            out.push_str(app);
                        }
                    }
                    prev_sig = Some(')');
                } else {
                    prev_sig = Some('}');
                }
                while arrow_scopes.last()
                    .map(|(_, _, _, bl)| *bl > brace_is_fn.len())
                    .unwrap_or(false)
                {
                    arrow_scopes.pop();
                }
                prev_ident.clear();
            }
            _ if is_ident_start(c) => {
                let ident = sc.read_ident();
                // dynamic import('...') / import.meta
                if ident == "import" && prev_sig != Some('.') {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    if sc.peek() == Some('(') {
                        sc.bump();
                        sc.skip_ws_comments();
                        // Literal string/template tanpa substitusi:
                        // resolve saat bundle. Selain itu ekspresi
                        // diteruskan ke __dynImportExpr (pesan jelas
                        // bila nilainya bukan modul yang dikenal).
                        let literal: Option<String> =
                            if matches!(sc.peek(), Some('"') | Some('\'')) {
                                Some(sc.read_string())
                            } else if sc.peek() == Some('`') {
                                let mut look = Scanner {
                                    chars: sc.chars.clone(), pos: sc.pos };
                                let start = look.pos;
                                copy_string_like(&mut look);
                                let raw: String =
                                    look.chars[start..look.pos].iter().collect();
                                if raw.contains("${") {
                                    None
                                } else {
                                    sc.pos = look.pos;
                                    Some(raw[1..raw.len().saturating_sub(1)]
                                        .to_string())
                                }
                            } else {
                                None
                            };
                        if let Some(spec) = literal {
                            let id = resolve(&spec)?;
                            out.push_str(&format!("__dynImport('{}')", json_escape(&id)));
                            sc.skip_ws_comments();
                            let mut depth = 1i32;
                            while depth > 0 {
                                match sc.bump() {
                                    None => break,
                                    Some('(') => depth += 1,
                                    Some(')') => depth -= 1,
                                    Some(q @ ('"' | '\'' | '`')) => {
                                        let _ = q; sc.pos -= 1; copy_string_like(sc);
                                    }
                                    _ => {}
                                }
                            }
                        } else {
                            // Kumpulkan ekspresi argumen pertama mentah.
                            let start = sc.pos;
                            let mut depth = 0i32;
                            let mut prev_sig2: Option<char> = Some('(');
                            let mut prev_id2 = String::new();
                            let expr_end;
                            loop {
                                match sc.peek() {
                                    None => { expr_end = sc.pos; break; }
                                    Some(c @ ('"' | '\'' | '`')) => {
                                        copy_string_like(sc);
                                        prev_sig2 = Some(c); prev_id2.clear();
                                    }
                                    Some('/') if regex_allowed(prev_sig2, &prev_id2)
                                        && sc.peek_at(1)
                                            .map(|c| c != '/' && c != '*')
                                            .unwrap_or(false) =>
                                    {
                                        copy_regex(sc);
                                        prev_sig2 = Some('/'); prev_id2.clear();
                                    }
                                    Some('(') | Some('[') | Some('{') => {
                                        depth += 1; sc.bump();
                                        prev_sig2 = sc.peek(); prev_id2.clear();
                                    }
                                    Some(')') if depth == 0 => {
                                        expr_end = sc.pos;
                                        sc.bump();
                                        break;
                                    }
                                    Some(')') | Some(']') | Some('}') => {
                                        depth -= 1; sc.bump();
                                        prev_sig2 = Some(')'); prev_id2.clear();
                                    }
                                    Some(',') if depth == 0 => {
                                        expr_end = sc.pos;
                                        // lewati argumen kedua (options)
                                        let mut d2 = 1i32;
                                        while d2 > 0 {
                                            match sc.bump() {
                                                None => break,
                                                Some('(') => d2 += 1,
                                                Some(')') => d2 -= 1,
                                                Some(q @ ('"' | '\'' | '`')) => {
                                                    let _ = q;
                                                    sc.pos -= 1;
                                                    copy_string_like(sc);
                                                }
                                                _ => {}
                                            }
                                        }
                                        break;
                                    }
                                    Some(c) if is_ident_start(c) => {
                                        prev_id2 = sc.read_ident();
                                        prev_sig2 = prev_id2.chars().last();
                                    }
                                    Some(c) => {
                                        sc.bump();
                                        if !c.is_whitespace() {
                                            prev_sig2 = Some(c);
                                            if c != '.' { prev_id2.clear(); }
                                        }
                                    }
                                }
                            }
                            let raw: String =
                                sc.chars[start..expr_end].iter().collect();
                            let expr = transform_code_r(
                                raw.trim(), is_tsx, import_map, resolve)?;
                            out.push_str(&format!(
                                "__dynImportExpr(({}))", expr.trim()));
                        }
                        prev_sig = Some(')');
                        prev_ident.clear();
                        continue;
                    }
                    if sc.peek() == Some('.') {
                        let save2 = sc.pos;
                        sc.bump();
                        sc.skip_ws_comments();
                        let w = sc.read_ident();
                        if w == "meta" {
                            out.push_str("__importMeta");
                            prev_sig = Some('a');
                            prev_ident.clear();
                            continue;
                        }
                        sc.pos = save2;
                    }
                    sc.pos = save;
                }
                // await di luar async function (termasuk di blok dan
                // for-await top-level): error jelas.
                if ident == "await" && prev_sig != Some('.') {
                    let mut look = Scanner { chars: sc.chars.clone(), pos: sc.pos };
                    look.skip_ws_comments();
                    let next = look.peek();
                    let in_class_or_object =
                        brace_is_class.last().copied().unwrap_or(false)
                            || brace_is_object.last().copied().unwrap_or(false);
                    let is_identifier = (next == Some(':')
                            && matches!(prev_sig,
                                None | Some('{') | Some(',') | Some(';') | Some('}')))
                        || (next == Some('(') && in_class_or_object
                            && matches!(prev_sig,
                                Some('{') | Some(';') | Some('}') | Some(',')))
                        || (matches!(next, Some('=') | Some(';') | Some('}'))
                            && (in_class_or_object
                                || matches!(prev_ident.as_str(),
                                    "let" | "var" | "const")));
                    if !is_identifier
                        && !await_allowed_now(&brace_is_fn, &brace_is_async_fn,
                            &arrow_scopes, async_ctx)
                    {
                        return Err("top-level await belum didukung di HP (await di luar async function); bungkus dalam async function".into());
                    }
                }
                if ident == "for" && prev_sig != Some('.') {
                    let mut look = Scanner { chars: sc.chars.clone(), pos: sc.pos };
                    look.skip_ws_comments();
                    if look.peek().map(is_ident_start).unwrap_or(false)
                        && look.read_ident() == "await"
                    {
                        if !await_allowed_now(&brace_is_fn, &brace_is_async_fn,
                            &arrow_scopes, async_ctx)
                        {
                            return Err("for await di luar async function (top-level await) belum didukung di HP; bungkus dalam async function".into());
                        }
                        // Blok for-await bukan badan fungsi.
                        next_paren_is_for_await = true;
                    }
                }
                // enum lokal / const enum
                if (ident == "enum"
                    || (ident == "const" && {
                        let save = sc.pos;
                        sc.skip_ws_comments();
                        let w = if sc.peek().map(is_ident_start).unwrap_or(false) {
                            sc.read_ident()
                        } else { String::new() };
                        let is_enum = w == "enum";
                        if !is_enum { sc.pos = save; }
                        is_enum
                    }))
                    && prev_sig != Some('.')
                    && {
                        // pola enum Nama { (bukan variabel bernama enum)
                        let mut look = Scanner {
                            chars: sc.chars.clone(), pos: sc.pos };
                        look.skip_ws_comments();
                        let ok = look.peek().map(is_ident_start).unwrap_or(false)
                            && { look.read_ident(); look.skip_ws_comments();
                                 look.peek() == Some('{') };
                        ok
                    }
                {
                    sc.skip_ws_comments();
                    let name = sc.read_ident();
                    if !name.is_empty() {
                        let obj = parse_enum(sc, &name);
                        out.push_str(&format!("var {name}={obj};"));
                        prev_sig = Some(';');
                        prev_ident.clear();
                        continue;
                    }
                }
                // namespace lokal (pola namespace Nama(.Nama)* {,
                // juga setelah statement tanpa titik koma)
                if ident == "namespace"
                    && prev_sig != Some('.')
                    && {
                        let mut look = Scanner {
                            chars: sc.chars.clone(), pos: sc.pos };
                        let mut ok = false;
                        loop {
                            look.skip_ws_comments();
                            if !look.peek().map(is_ident_start).unwrap_or(false) {
                                break;
                            }
                            look.read_ident();
                            look.skip_ws_comments();
                            if look.peek() == Some('.') {
                                look.bump();
                                continue;
                            }
                            ok = look.peek() == Some('{');
                            break;
                        }
                        ok
                    }
                {
                    let (_name, js) = transform_namespace(sc, is_tsx, resolve)?;
                    out.push_str(&js);
                    prev_sig = Some(';');
                    prev_ident.clear();
                    continue;
                }
                // declare ... -> buang deklarasi
                if ident == "declare"
                    && !brace_is_class.last().copied().unwrap_or(false)
                    && matches!(prev_sig, None | Some(';') | Some('{') | Some('}'))
                {
                    skip_declare(sc);
                    prev_sig = Some(';');
                    prev_ident.clear();
                    continue;
                }
                // abstract class -> class
                if ident == "abstract" && prev_sig != Some('.') {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    let w = if sc.peek().map(is_ident_start).unwrap_or(false) {
                        sc.read_ident()
                    } else { String::new() };
                    if w == "class" {
                        let is_declaration = matches!(prev_sig,
                            None | Some(';') | Some('{') | Some('}'));
                        let (pending, prefix) = prepare_class(
                            sc, next_class_decorators.take(),
                            is_declaration, &mut anon_class_seq)?;
                        out.push_str(&prefix);
                        out.push_str("class");
                        if let Some(pc) = pending {
                            if pc.insert_name {
                                out.push_str(&format!(" {}", pc.return_name));
                            }
                            pending_classes.push(pc);
                            pending_class = true;
                        }
                        prev_sig = Some('s');
                        prev_ident = "class".into();
                        continue;
                    }
                    sc.pos = save;
                }
                // implements X, Y { -> buang sampai {
                if ident == "implements" && prev_sig != Some('.') {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    if sc.peek().map(is_ident_start).unwrap_or(false) {
                        loop {
                            skip_type_expr(sc);
                            sc.skip_ws_comments();
                            if sc.peek() == Some(',') {
                                sc.bump();
                                continue;
                            }
                            break;
                        }
                        prev_sig = Some('s');
                        prev_ident.clear();
                        continue;
                    }
                    sc.pos = save;
                }
                // Modifier member class: public/private/protected/
                // readonly/override/declare/accessor/abstract, juga
                // berantai (public readonly, protected override async
                // foo(){}): strip bila diikuti nama member, walau nama
                // itu method. Method bernama modifier (public(){})
                // dipertahankan karena berikutnya '(' langsung.
                if matches!(ident.as_str(),
                    "public" | "private" | "protected" | "readonly"
                    | "override" | "accessor" | "abstract" | "declare")
                    && brace_is_class.last().copied().unwrap_or(false)
                    && (matches!(prev_sig, Some('{') | Some(';') | Some('}'))
                        || prev_ident == "static" || prev_ident == "__modifier")
                {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    let next_ok = sc.peek().map(is_ident_start).unwrap_or(false)
                        || matches!(sc.peek(), Some('#') | Some('[') | Some('*'));
                    if next_ok {
                        prev_sig = Some(' ');
                        prev_ident = "__modifier".into();
                        continue;
                    }
                    sc.pos = save;
                }
                // `as Type` / `satisfies Type` cast (bisa berantai:
                // x as unknown as T, x satisfies T as U)
                if (ident == "as" || ident == "satisfies")
                    && prev_sig != Some('.')
                    && !matches!(prev_sig, Some('{') | Some(','))
                {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    if sc.peek().map(is_ident_start).unwrap_or(false)
                        || matches!(sc.peek(), Some('{') | Some('[') | Some('('))
                    {
                        skip_type_expr(sc);
                        // rantai as/satisfies berikutnya ditangani
                        // iterasi berikut (prev_sig bukan { atau ,)
                        prev_sig = Some('a');
                        prev_ident.clear();
                        continue;
                    }
                    sc.pos = save;
                }
                // Generik panggilan: useRef<T>(...) / foo<T>(...)
                if sc.peek() == Some('<') {
                    let save = sc.pos;
                    if skip_balanced_angle(sc) {
                        sc.skip_ws_comments();
                        let after_ok = sc.peek() == Some('(')
                            || sc.peek() == Some('{')
                            || {
                                let save2 = sc.pos;
                                let w = if sc.peek().map(is_ident_start).unwrap_or(false) {
                                    sc.read_ident()
                                } else { String::new() };
                                let ok = w == "extends" || w == "implements";
                                sc.pos = save2;
                                ok
                            };
                        if !after_ok {
                            sc.pos = save;
                        }
                    } else {
                        sc.pos = save;
                    }
                }
                // Anotasi variabel: const x: Type = ...
                if matches!(prev_ident.as_str(), "const" | "let" | "var") {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    if matches!(sc.peek(), Some('!') | Some('?'))
                        && sc.peek_at(1) == Some(':') {
                        sc.bump();
                    }
                    if sc.peek() == Some(':') {
                        sc.bump();
                        skip_type_expr(sc);
                    } else {
                        sc.pos = save;
                    }
                }
                // Signature method abstrak/overload: nama<T>(...): Type;
                // atau nama(...); di badan class -> buang utuh.
                if brace_is_class.last().copied().unwrap_or(false)
                    && (matches!(prev_sig, Some('{') | Some(';') | Some('}'))
                        || matches!(prev_ident.as_str(),
                            "__modifier" | "static" | "async" | "get" | "set"))
                {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    if sc.peek() == Some('<') {
                        let save_angle = sc.pos;
                        if !skip_balanced_angle(sc) {
                            sc.pos = save_angle;
                        }
                        sc.skip_ws_comments();
                    }
                    if sc.peek() == Some('(') {
                        let mut depth = 0i32;
                        while let Some(ch) = sc.bump() {
                            match ch {
                                '(' | '[' | '{' => depth += 1,
                                ')' | ']' | '}' => {
                                    depth -= 1;
                                    if depth == 0 { break; }
                                }
                                '"' | '\'' | '`' => {
                                    sc.pos -= 1; copy_string_like(sc);
                                }
                                _ => {}
                            }
                        }
                        sc.skip_ws_comments();
                        if sc.peek() == Some(':') {
                            sc.bump();
                            skip_type_expr(sc);
                            sc.skip_ws_comments();
                        }
                        if sc.peek() == Some(';') {
                            sc.bump();
                            prev_sig = Some(';');
                            prev_ident.clear();
                            continue;
                        }
                    }
                    sc.pos = save;
                }
                // Field class: nama: Type = ... / nama?: Type;
                if brace_is_class.last().copied().unwrap_or(false)
                    && (matches!(prev_sig, Some('{') | Some(';') | Some('}'))
                        || matches!(prev_ident.as_str(),
                            "__modifier" | "static" | "async" | "get" | "set"))
                {
                    let in_object = brace_is_object.last().copied().unwrap_or(false);
                    if !in_object {
                        let save = sc.pos;
                        sc.skip_ws_comments();
                        if matches!(sc.peek(), Some('!') | Some('?'))
                            && sc.peek_at(1) == Some(':') {
                            sc.bump();
                        }
                        if sc.peek() == Some(':') {
                            sc.bump();
                            skip_type_expr(sc);
                            sc.skip_ws_comments();
                            if matches!(sc.peek(), Some('=') | Some(';') | Some('}')) {
                                out.push_str(&ident);
                                prev_sig = ident.chars().last();
                                prev_ident = ident;
                                continue;
                            }
                        }
                        sc.pos = save;
                    }
                }
                let mut class_insert_name: Option<String> = None;
                if ident == "async" && prev_sig != Some('.') {
                    let mut look = Scanner { chars: sc.chars.clone(), pos: sc.pos };
                    look.skip_ws_comments();
                    if look.peek().map(is_ident_start).unwrap_or(false) {
                        let save = look.pos;
                        let w = look.read_ident();
                        if w == "function" {
                            pending_async_fn = true;
                        } else {
                            look.skip_ws_comments();
                            if look.starts_with("=>") {
                                pending_async_arrow = true;
                            } else if brace_is_class.last().copied().unwrap_or(false)
                                || brace_is_object.last().copied().unwrap_or(false)
                            {
                                pending_async_method = true;
                            }
                            let _ = save;
                        }
                    } else if look.peek() == Some('(') {
                        // async (...) => ... ?
                        let mut depth = 0i32;
                        while let Some(ch) = look.bump() {
                            match ch {
                                '(' | '[' | '{' => depth += 1,
                                ')' | ']' | '}' => {
                                    depth -= 1;
                                    if depth == 0 { break; }
                                }
                                '"' | '\'' | '`' => {
                                    look.pos -= 1; copy_string_like(&mut look);
                                }
                                _ => {}
                            }
                        }
                        look.skip_ws_comments();
                        if look.peek() == Some(':') {
                            look.bump();
                            skip_type_expr(&mut look);
                            look.skip_ws_comments();
                        }
                        if look.starts_with("=>") {
                            pending_async_arrow = true;
                        }
                    } else if look.peek() == Some('*')
                        && (brace_is_class.last().copied().unwrap_or(false)
                            || brace_is_object.last().copied().unwrap_or(false))
                    {
                        pending_async_method = true;
                    }
                }
                if ident == "class" && prev_sig != Some('.') {
                    let mut look = Scanner { chars: sc.chars.clone(), pos: sc.pos };
                    look.skip_ws_comments();
                    let next = look.peek();
                    if !matches!(next,
                        Some('(') | Some(':') | Some('=') | Some(',')
                        | Some('}') | Some(';') | None)
                    {
                        let is_declaration = matches!(prev_sig,
                            None | Some(';') | Some('{') | Some('}'));
                        let (pending, prefix) = prepare_class(
                            sc, next_class_decorators.take(),
                            is_declaration, &mut anon_class_seq)?;
                        out.push_str(&prefix);
                        if let Some(pc) = pending {
                            if pc.insert_name {
                                class_insert_name = Some(pc.return_name.clone());
                            }
                            pending_classes.push(pc);
                            pending_class = true;
                        }
                    }
                }
                if let Some(repl) = import_map.get(&ident) {
                    if prev_sig == Some('.')
                        || matches!(prev_ident.as_str(),
                            "const" | "let" | "var" | "function" | "class" | "catch")
                        || (brace_is_class.last().copied().unwrap_or(false)
                            && matches!(prev_sig, Some('{') | Some(';') | Some('}')))
                    {
                        out.push_str(&ident);
                    } else {
                        // Kunci objek {x: 1} jangan diubah; shorthand {x}
                        // jadi {x:repl}.
                        let save = sc.pos;
                        sc.skip_ws_comments();
                        let next = sc.peek();
                        sc.pos = save;
                        let in_object = brace_is_object.last().copied().unwrap_or(false);
                        if next == Some(':')
                            && in_object
                            && matches!(prev_sig, Some('{') | Some(','))
                        {
                            out.push_str(&ident);
                        } else if matches!(next, Some('}') | Some(','))
                            && in_object
                            && matches!(prev_sig, Some('{') | Some(','))
                        {
                            out.push_str(&format!("{ident}:{repl}"));
                        } else {
                            out.push_str(repl);
                        }
                    }
                } else {
                    out.push_str(&ident);
                }
                if let Some(insert) = class_insert_name {
                    out.push_str(&format!(" {insert}"));
                }
                if ident == "extends" && pending_class { class_extends = true; }
                prev_sig = ident.chars().last();
                prev_ident = ident;
            }
            _ => {
                if c == ')' {
                    paren_depth -= 1;
                    last_closed_paren_prev =
                        paren_prev.pop().unwrap_or_default();
                }
                if c == '[' { bracket_depth += 1; }
                if c == ']' { bracket_depth -= 1; }
                if c == '>' && prev_sig == Some('=') {
                    pending_arrow_body = Some(pending_async_arrow);
                    pending_async_arrow = false;
                }
                if c == ';' || c == ',' {
                    while arrow_scopes.last().map(|(_, p, b, bl)| {
                        paren_depth <= *p && bracket_depth <= *b
                            && brace_is_fn.len() <= *bl
                    }).unwrap_or(false) {
                        arrow_scopes.pop();
                    }
                }
                if c == ';' {
                    pending_async_fn = false;
                    pending_async_method = false;
                }
                out.push(c);
                sc.bump();
                if !c.is_whitespace() {
                    prev_sig = Some(c);
                    if c != '.' {
                        prev_ident.clear();
                    }
                }
            }
        }
    }
    Ok(prev_sig)
}

fn regex_allowed(prev_sig: Option<char>, prev_ident: &str) -> bool {
    match prev_sig {
        None => true,
        Some(c) => {
            if c.is_alphanumeric() || c == '_' || c == '$' {
                matches!(
                    prev_ident,
                    "return" | "typeof" | "case" | "in" | "of" | "new" | "delete" | "void"
                        | "instanceof" | "yield" | "await" | "else" | "do"
                )
            } else {
                !matches!(c, ')' | ']' | '}' | '"' | '\'' | '`')
            }
        }
    }
}

fn jsx_allowed(prev_sig: Option<char>, prev_ident: &str) -> bool {
    match prev_sig {
        None => true,
        Some(c) => {
            if c.is_alphanumeric() || c == '_' || c == '$' {
                matches!(prev_ident, "return" | "case" | "yield" | "await")
            } else {
                matches!(
                    c,
                    '(' | '=' | ',' | ':' | '?' | '[' | '{' | ';' | '!' | '&' | '|' | '>'
                )
            }
        }
    }
}


/// <T,>(...)=> / <T extends U>(...): T => di posisi '<'?
fn generic_arrow_ahead(sc: &Scanner) -> bool {
    let mut tmp = Scanner { chars: sc.chars.clone(), pos: sc.pos };
    if !skip_balanced_angle(&mut tmp) { return false; }
    tmp.skip_ws_comments();
    if tmp.peek() != Some('(') { return false; }
    // lewati parameter seimbang
    let mut depth = 0i32;
    while let Some(c) = tmp.bump() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => { depth -= 1; if depth == 0 { break; } }
            '"' | '\'' | '`' => { tmp.pos -= 1; copy_string_like(&mut tmp); }
            _ => {}
        }
    }
    tmp.skip_ws_comments();
    if tmp.peek() == Some(':') {
        tmp.bump();
        skip_type_expr(&mut tmp);
        tmp.skip_ws_comments();
    }
    tmp.starts_with("=>")
}

/// <Type>expr di .ts (bukan perbandingan): <Ident(.Ident)*> diikuti
/// ekspresi (ident, (, {, [, string, angka).
fn type_assertion_ahead(sc: &Scanner) -> bool {
    let mut tmp = Scanner { chars: sc.chars.clone(), pos: sc.pos };
    if !skip_balanced_angle(&mut tmp) { return false; }
    tmp.skip_ws_comments();
    matches!(tmp.peek(), Some(c) if is_ident_start(c) || c.is_ascii_digit())
        || matches!(tmp.peek(), Some('(') | Some('{') | Some('[') | Some('"') | Some('\''))
}

fn skip_balanced_angle(sc: &mut Scanner) -> bool {
    if sc.peek() != Some('<') {
        return false;
    }
    let mut depth = 0i32;
    while let Some(c) = sc.peek() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                sc.bump();
                if depth == 0 {
                    return true;
                }
                continue;
            }
            '"' | '\'' | '`' => {
                copy_string_like(sc);
                continue;
            }
            // Isi generik tidak mengandung kurung/blok/arrow;
            // kalau ada, ini perbandingan a < b > c biasa.
            ';' | '(' | ')' if depth > 0 => return false,
            '=' if sc.peek_at(1) == Some('>') => return false,
            '.' if sc.peek_at(1).map(|c| c.is_ascii_digit()).unwrap_or(false) => return false,
            _ => {}
        }
        sc.bump();
    }
    false
}

/// Lewati ekspresi tipe: Ident(.Ident)*(<...>)?([])*( | ...)* dst.
fn skip_type_expr(sc: &mut Scanner) {
    sc.skip_ws_comments();
    // Prefix tipe: readonly/keyof/typeof/infer/unique/abstract/new
    loop {
        let save = sc.pos;
        if sc.peek().map(is_ident_start).unwrap_or(false) {
            let w = sc.read_ident();
            if matches!(w.as_str(), "readonly" | "keyof" | "typeof" | "infer" | "unique") {
                sc.skip_ws_comments();
                continue;
            }
            sc.pos = save;
        }
        break;
    }
    loop {
        match sc.peek() {
            Some('(') => {
                // function type (a: number) => void
                let mut depth = 0i32;
                while let Some(c) = sc.bump() {
                    match c {
                        '(' | '[' | '{' => depth += 1,
                        ')' | ']' | '}' => { depth -= 1; if depth == 0 { break; } }
                        '"' | '\'' | '`' => { sc.pos -= 1; copy_string_like(sc); }
                        _ => {}
                    }
                }
                let save = sc.pos;
                sc.skip_ws_comments();
                if sc.starts_with("=>") {
                    sc.pos += 2;
                    skip_type_expr(sc);
                } else {
                    sc.pos = save;
                }
            }
            Some(c) if c.is_ascii_digit() || c == '-' => {
                // literal number type
                while sc.peek().map(|c| c.is_alphanumeric() || c == '.' || c == '-').unwrap_or(false) {
                    sc.bump();
                }
            }
            Some('{') => {
                let mut depth = 0i32;
                while let Some(c) = sc.bump() {
                    match c {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        '"' | '\'' | '`' => {
                            sc.pos -= 1;
                            copy_string_like(sc);
                        }
                        _ => {}
                    }
                }
            }
            Some('[') => {
                // tuple type [number, number]
                let mut depth = 0i32;
                while let Some(c) = sc.bump() {
                    match c {
                        '[' => depth += 1,
                        ']' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some(c) if is_ident_start(c) => {
                let _ = sc.read_ident();
                loop {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    if sc.peek() == Some('.') {
                        sc.bump();
                        sc.skip_ws_comments();
                        let _ = sc.read_ident();
                    } else if sc.peek() == Some('<') {
                        if !skip_balanced_angle(sc) {
                            sc.pos = save;
                            break;
                        }
                    } else if sc.peek() == Some('[') && sc.peek_at(1) == Some(']') {
                        sc.pos += 2;
                    } else {
                        sc.pos = save;
                        break;
                    }
                }
            }
            Some('"') | Some('\'') => {
                copy_string_like(sc);
            }
            _ => break,
        }
        // Postfix tipe: [] (array) dan [K] (indexed access) berlaku
        // untuk semua tipe primer, bukan cuma ident: {a:number}[],
        // (string|number)[], [number,string][], Foo['bar'], dst.
        // Tanpa ini sisa "[]" bocor ke output (const X[] = ...) dan
        // seluruh bundle gagal parse -> __getConfig undefined.
        loop {
            let save = sc.pos;
            sc.skip_ws_comments();
            if sc.peek() != Some('[') {
                sc.pos = save;
                break;
            }
            // Lewati kurung siku seimbang: [] maupun ['kunci']/ [keyof T]
            let mut depth = 0i32;
            let mut closed = false;
            while let Some(c) = sc.bump() {
                match c {
                    '[' | '(' | '{' => depth += 1,
                    ']' | ')' | '}' => {
                        depth -= 1;
                        if depth == 0 {
                            closed = true;
                            break;
                        }
                    }
                    '"' | '\'' | '`' => {
                        sc.pos -= 1;
                        copy_string_like(sc);
                    }
                    _ => {}
                }
            }
            if !closed {
                sc.pos = save;
                break;
            }
        }
        let save = sc.pos;
        sc.skip_ws_comments();
        if matches!(sc.peek(), Some('|') | Some('&')) {
            sc.bump();
            sc.skip_ws_comments();
            continue;
        }
        sc.pos = save;
        break;
    }
}

/// Bila '(' ini daftar parameter beranotasi, kembalikan versi bersihnya.
fn try_strip_params(
    sc: &mut Scanner,
    is_tsx: bool,
    import_map: &HashMap<String, String>,
    prev_ident: &str,
    prev_sig: Option<char>,
) -> Result<Option<(String, Vec<String>)>, String> {
    let _ = is_tsx;
    // if/while/for/switch/catch/with (...) { bukan parameter
    if matches!(prev_ident, "if" | "while" | "for" | "switch" | "catch" | "with") {
        return Ok(None);
    }
    // Kurung ekspresi (ternary dsb), bukan parameter: two?(a:b:c):d
    if matches!(prev_sig, Some('?') | Some('!') | Some('+') | Some('-')
        | Some('*') | Some('/') | Some('%') | Some('&') | Some('|')
        | Some('<') | Some('>') | Some('^') | Some('~')) {
        return Ok(None);
    }
    let start = sc.pos;
    let mut depth = 0i32;
    let mut i = start;
    let chars = &sc.chars;
    let mut has_colon = false;
    let mut prev_sig: Option<char> = Some('(');
    let mut prev_id = String::new();
    while i < chars.len() {
        match chars[i] {
            '@' if depth == 1 => {
                return Err("decorator parameter belum didukung di HP; hapus decorator parameter atau pindahkan logikanya ke constructor".into());
            }
            '<' if is_tsx && jsx_allowed(prev_sig, &prev_id)
                && chars.get(i + 1)
                    .map(|c| is_ident_start(*c) || *c == '>')
                    .unwrap_or(false) =>
            {
                let mut tmp = Scanner { chars: Rc::clone(chars), pos: i };
                if generic_arrow_ahead(&tmp) || !skip_jsx_raw(&mut tmp, 0) {
                    prev_sig = Some('<'); prev_id.clear(); i += 1;
                } else {
                    i = tmp.pos; prev_sig = Some(')'); prev_id.clear();
                }
                continue;
            }
            '"' | '\'' | '`' => {
                let mut tmp = Scanner { chars: chars.clone(), pos: i };
                copy_string_like(&mut tmp);
                i = tmp.pos;
                prev_sig = Some('"');
                prev_id.clear();
                continue;
            }
            '/' if regex_allowed(prev_sig, &prev_id)
                && chars.get(i + 1).map(|c| *c != '/' && *c != '*').unwrap_or(false) =>
            {
                let mut tmp = Scanner { chars: chars.clone(), pos: i };
                copy_regex(&mut tmp);
                i = tmp.pos;
                prev_sig = Some('/');
                prev_id.clear();
                continue;
            }
            '(' | '[' | '{' => { depth += 1; prev_sig = Some(chars[i]); prev_id.clear(); }
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 { break; }
                prev_sig = Some(chars[i]); prev_id.clear();
            }
            ':' if depth == 1 => { has_colon = true; prev_sig = Some(':'); prev_id.clear(); }
            c if is_ident_start(c) => {
                let s0 = i;
                while i < chars.len() && is_ident_part(chars[i]) { i += 1; }
                prev_id = chars[s0..i].iter().collect();
                prev_sig = prev_id.chars().last();
                continue;
            }
            c => {
                if !c.is_whitespace() { prev_sig = Some(c); if c != '.' { prev_id.clear(); } }
            }
        }
        i += 1;
    }
    if i >= chars.len() || !has_colon {
        return Ok(None);
    }
    let mut j = i + 1;
    while j < chars.len() && chars[j].is_whitespace() { j += 1; }
    let after_ok = (j + 1 < chars.len() && chars[j] == '=' && chars[j + 1] == '>')
        || chars.get(j) == Some(&'{')
        || chars.get(j) == Some(&':');
    if !after_ok {
        return Ok(None);
    }
    // Transform isi: buang anotasi ": type" + "?" optional + modifier
    // parameter-property di kedalaman 0 sebelum '=' default. Kolon
    // ternary di default (setelah '=') dipertahankan.
    let inner: String = chars[start + 1..i].iter().collect();
    let mut psc = Scanner::new(&inner);
    let mut out = String::from("(");
    let mut d = 0i32;
    let mut seen_equals = false;
    let mut at_segment_start = true;
    let mut prev_sig2: Option<char> = Some('(');
    let mut prev_id2 = String::new();
    let mut param_props: Vec<String> = Vec::new();
    let mut pending_param_prop = false;
    while let Some(c) = psc.peek() {
        match c {
            '"' | '\'' | '`' => {
                let s0 = psc.pos;
                copy_string_like(&mut psc);
                out.extend(&psc.chars[s0..psc.pos]);
                prev_sig2 = Some(c); prev_id2.clear(); at_segment_start = false;
            }
            '/' if regex_allowed(prev_sig2, &prev_id2)
                && psc.peek_at(1).map(|c| c != '/' && c != '*').unwrap_or(false) =>
            {
                let s0 = psc.pos;
                copy_regex(&mut psc);
                out.extend(&psc.chars[s0..psc.pos]);
                prev_sig2 = Some('/'); prev_id2.clear(); at_segment_start = false;
            }
            '(' | '[' | '{' => {
                d += 1; out.push(c); psc.bump();
                prev_sig2 = Some(c); prev_id2.clear();
            }
            ')' | ']' | '}' => {
                d -= 1; out.push(c); psc.bump();
                prev_sig2 = Some(c); prev_id2.clear();
            }
            ',' if d == 0 => {
                out.push(c); psc.bump();
                seen_equals = false; at_segment_start = true;
                prev_sig2 = Some(','); prev_id2.clear();
            }
            '=' if d == 0 && psc.peek_at(1) != Some('>') => {
                seen_equals = true;
                out.push(c); psc.bump();
                prev_sig2 = Some('='); prev_id2.clear(); at_segment_start = false;
            }
            '?' if d == 0 && !seen_equals => {
                // optional parameter x?: T -> buang ? (anotasi menyusul)
                let save = psc.pos;
                psc.bump();
                psc.skip_ws_comments();
                if psc.peek() == Some(':') {
                    // buang, kolon ditangani iterasi berikut
                } else {
                    psc.pos = save;
                    out.push(c); psc.bump();
                }
                prev_sig2 = Some('?'); prev_id2.clear();
            }
            ':' if d == 0 && !seen_equals => {
                psc.bump();
                skip_type_expr(&mut psc);
                prev_sig2 = Some(':'); prev_id2.clear();
            }
            _ if is_ident_start(c) => {
                let ident = psc.read_ident();
                // modifier parameter-property di awal segmen
                if at_segment_start && d == 0
                    && matches!(ident.as_str(),
                        "public" | "private" | "protected" | "readonly" | "override")
                {
                    pending_param_prop = true;
                    prev_sig2 = Some(' '); prev_id2.clear();
                    continue;
                }
                if pending_param_prop && d == 0 && at_segment_start {
                    param_props.push(ident.clone());
                    pending_param_prop = false;
                }
                // nama parameter (awal segmen / dalam pola destruktur)
                // jangan di-rewrite ke impor; default value di-rewrite
                let is_param_name = !seen_equals && (at_segment_start || d > 0);
                if !is_param_name {
                    if let Some(repl) = import_map.get(&ident) {
                        out.push_str(repl);
                        prev_sig2 = ident.chars().last(); prev_id2 = ident;
                        at_segment_start = false;
                        continue;
                    }
                }
                out.push_str(&ident);
                prev_sig2 = ident.chars().last(); prev_id2 = ident;
                at_segment_start = false;
            }
            _ => {
                out.push(c); psc.bump();
                if !c.is_whitespace() {
                    prev_sig2 = Some(c);
                    if c != '.' { prev_id2.clear(); }
                    if c != '.' { at_segment_start = false; }
                }
            }
        }
    }
    out.push(')');
    sc.pos = i + 1;
    Ok(Some((out, param_props)))
}


fn decode_jsx_entities(s: &str) -> String {
    if !s.contains('&') { return s.to_string(); }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let mut consumed = 0usize;
        if let Some(semi) = tail.find(';') {
            if semi <= 10 {
                let ent = &tail[1..semi];
                let decoded: Option<String> = match ent {
                    "amp" => Some("&".into()),
                    "lt" => Some("<".into()),
                    "gt" => Some(">".into()),
                    "quot" => Some("\"".into()),
                    "apos" => Some("'".into()),
                    "nbsp" => Some("\u{00a0}".into()),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16).ok()
                            .and_then(char::from_u32).map(|c| c.to_string())
                    }
                    _ if ent.starts_with('#') => {
                        ent[1..].parse::<u32>().ok()
                            .and_then(char::from_u32).map(|c| c.to_string())
                    }
                    _ => None,
                };
                if let Some(d) = decoded {
                    out.push_str(&d);
                    consumed = semi + 1;
                }
            }
        }
        if consumed == 0 {
            out.push('&');
            rest = &tail[1..];
        } else {
            rest = &tail[consumed..];
        }
    }
    out.push_str(rest);
    out
}

/// Parse elemen JSX di posisi '<', kembalikan panggilan h(...).
fn parse_jsx(sc: &mut Scanner, import_map: &HashMap<String, String>, resolve: &dyn Fn(&str) -> Result<String, String>, async_ctx: bool) -> Result<String, String> {
    thread_local! {
        static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    let depth = DEPTH.with(|d| { let v = d.get() + 1; d.set(v); v });
    if depth > 200 {
        DEPTH.with(|d| d.set(d.get() - 1));
        return Err("JSX bersarang terlalu dalam (>200); pecah jadi komponen".into());
    }
    let result = parse_jsx_inner(sc, import_map, resolve, async_ctx);
    DEPTH.with(|d| d.set(d.get() - 1));
    result
}

fn parse_jsx_inner(sc: &mut Scanner, import_map: &HashMap<String, String>, resolve: &dyn Fn(&str) -> Result<String, String>, async_ctx: bool) -> Result<String, String> {
    sc.bump(); // <
    // Fragment <>
    if sc.peek() == Some('>') {
        sc.bump();
        let children = parse_jsx_children(sc, "", import_map, resolve, async_ctx)?;
        return Ok(format!("__h('__fragment',null,[{}])", children.join(",")));
    }
    let mut tag = String::new();
    while let Some(c) = sc.peek() {
        if c.is_alphanumeric() || c == '_' || c == '$' || c == '.' || c == '-' || c == ':' {
            tag.push(c);
            sc.bump();
        } else {
            break;
        }
    }
    if tag.is_empty() {
        return Err("JSX tidak valid".into());
    }
    // Komponen generik <List<Item> items={...} />: buang type args.
    if sc.peek() == Some('<') && !skip_balanced_angle(sc) {
        return Err(format!("type argument JSX <{tag}<...>> tidak valid"));
    }
    let mut attrs: Vec<String> = Vec::new();
    let self_closing;
    loop {
        sc.skip_ws_comments();
        match sc.peek() {
            Some('/') if sc.peek_at(1) == Some('>') => {
                sc.pos += 2;
                self_closing = true;
                break;
            }
            Some('>') => {
                sc.bump();
                self_closing = false;
                break;
            }
            Some('{') => {
                // Spread {...props}
                sc.bump();
                if sc.starts_with("...") {
                    sc.pos += 3;
                    let mut expr = String::new();
                    transform_into(sc, true, import_map, resolve, &mut expr, true, false, async_ctx)?;
                    if sc.peek() == Some('}') {
                        sc.bump();
                    }
                    attrs.push(format!("...({})", expr.trim()));
                } else {
                    return Err("atribut JSX tidak dikenal".into());
                }
            }
            Some(c) if is_ident_start(c) => {
                let mut name = String::new();
                while let Some(ch) = sc.peek() {
                    if ch.is_alphanumeric() || ch == '_' || ch == '$' || ch == '-' || ch == ':' {
                        name.push(ch);
                        sc.bump();
                    } else {
                        break;
                    }
                }
                sc.skip_ws_comments();
                let value = if sc.peek() == Some('=') {
                    sc.bump();
                    sc.skip_ws_comments();
                    match sc.peek() {
                        Some('"') | Some('\'') => {
                            let v = decode_jsx_entities(&sc.read_string());
                            format!("'{}'", json_escape(&v).replace('\'', "\\'"))
                        }
                        Some('{') => {
                            sc.bump();
                            let mut expr = String::new();
                            transform_into(sc, true, import_map, resolve, &mut expr, true, false, async_ctx)?;
                            if sc.peek() == Some('}') {
                                sc.bump();
                            }
                            format!("({})", expr.trim())
                        }
                        _ => return Err("nilai atribut JSX tidak valid".into()),
                    }
                } else {
                    "true".to_string()
                };
                let key = if name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$') {
                    name
                } else {
                    format!("'{}'", name)
                };
                attrs.push(format!("{key}:{value}"));
            }
            other => {
                return Err(format!("JSX rusak di dekat {:?}", other));
            }
        }
    }
    let children = if self_closing {
        Vec::new()
    } else {
        parse_jsx_children(sc, &tag, import_map, resolve, async_ctx)?
    };
    let tag_expr = if tag.contains(':') {
        format!("'{tag}'")
    } else if tag.chars().next().map(|c| c.is_lowercase()).unwrap_or(false)
        && !tag.contains('.')
    {
        format!("'{tag}'")
    } else if let Some(repl) = import_map.get(&tag) {
        repl.clone()
    } else if let Some((base, rest)) = tag.split_once('.') {
        match import_map.get(base) {
            Some(repl) => format!("{repl}.{rest}"),
            None => tag.clone(),
        }
    } else {
        tag.clone()
    };
    Ok(format!(
        "__h({tag_expr},{{{}}},[{}])",
        attrs.join(","),
        children.join(",")
    ))
}

fn parse_jsx_children(
    sc: &mut Scanner,
    tag: &str,
    import_map: &HashMap<String, String>,
    resolve: &dyn Fn(&str) -> Result<String, String>,
    async_ctx: bool,
) -> Result<Vec<String>, String> {
    let mut children = Vec::new();
    let mut text = String::new();
    let flush_text = |text: &mut String, children: &mut Vec<String>| {
        // JSX: baris di-trim lalu digabung spasi; teks satu baris
        // mempertahankan spasi di sekitar ekspresi {..}.
        let normalized = if text.contains('\n') {
            text.lines().map(|l| l.trim()).filter(|l| !l.is_empty())
                .collect::<Vec<_>>().join(" ")
        } else {
            text.clone()
        };
        let t = decode_jsx_entities(&normalized);
        if !t.is_empty() {
            children.push(format!("'{}'", json_escape(&t).replace('\'', "\\'")));
        }
        text.clear();
    };
    loop {
        match sc.peek() {
            None => return Err(format!("JSX <{tag}> tidak tertutup")),
            Some('<') if sc.peek_at(1) == Some('/') => {
                flush_text(&mut text, &mut children);
                sc.pos += 2;
                // nama tag penutup / fragment
                while let Some(c) = sc.peek() {
                    if c == '>' {
                        sc.bump();
                        break;
                    }
                    sc.bump();
                }
                return Ok(children);
            }
            Some('<')
                if sc.peek_at(1).map(is_ident_start).unwrap_or(false)
                    || sc.peek_at(1) == Some('>') =>
            {
                flush_text(&mut text, &mut children);
                children.push(parse_jsx(sc, import_map, resolve, async_ctx)?);
            }
            Some('{') => {
                flush_text(&mut text, &mut children);
                sc.bump();
                let mut expr = String::new();
                transform_into(sc, true, import_map, resolve, &mut expr, true, false, async_ctx)?;
                if sc.peek() == Some('}') {
                    sc.bump();
                }
                let e = expr.trim();
                // Komentar JSX {/* ... */} bukan ekspresi: buang, kalau
                // tidak jadi "()" kosong yang syntax error.
                let mut rest = e;
                loop {
                    rest = rest.trim_start();
                    if let Some(r) = rest.strip_prefix("/*") {
                        match r.find("*/") {
                            Some(end) => rest = &r[end + 2..],
                            None => {
                                rest = "";
                                break;
                            }
                        }
                    } else if let Some(r) = rest.strip_prefix("//") {
                        match r.find('\n') {
                            Some(end) => rest = &r[end + 1..],
                            None => {
                                rest = "";
                                break;
                            }
                        }
                    } else {
                        break;
                    }
                }
                if !rest.trim().is_empty() {
                    if e.starts_with("...") {
                        children.push(e.to_string());
                    } else {
                        children.push(format!("({e})"));
                    }
                }
            }
            Some(c) => {
                text.push(c);
                sc.bump();
            }
        }
    }
}

// ---------------------------------------------------------------------
// Resolusi modul + bundle
// ---------------------------------------------------------------------
fn normalize_path(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn resolve_local(
    files: &HashMap<String, String>,
    from: &str,
    spec: &str,
) -> Result<String, String> {
    let dir = match from.rfind('/') {
        Some(i) => &from[..i],
        None => "",
    };
    let base = normalize_path(&format!("{dir}/{spec}"));
    // import './kit.js' di proyek TS menunjuk kit.ts
    let stem = base
        .strip_suffix(".js")
        .or_else(|| base.strip_suffix(".mjs"))
        .or_else(|| base.strip_suffix(".jsx"))
        .unwrap_or(&base)
        .to_string();
    let candidates = [
        base.clone(),
        format!("{base}.ts"),
        format!("{base}.tsx"),
        format!("{base}.js"),
        format!("{base}.jsx"),
        format!("{base}.mjs"),
        format!("{base}.json"),
        format!("{stem}.ts"),
        format!("{stem}.tsx"),
        format!("{base}/index.ts"),
        format!("{base}/index.tsx"),
        format!("{base}/index.js"),
        format!("{base}/index.jsx"),
        format!("{base}/index.mjs"),
    ];
    for c in &candidates {
        if files.contains_key(c) {
            return Ok(c.clone());
        }
    }
    Err(format!("Modul lokal tidak ditemukan: {spec} (dari {from})"))
}

const UNSUPPORTED: &[&str] = &["@react-three/drei", "@remotion/skia", "@remotion/lottie", "@remotion/gif"];

fn is_three_spec(spec: &str) -> bool {
    spec == "three"
        || spec.starts_with("three/examples/")
        || spec.starts_with("three/addons/")
        || spec == "@react-three/fiber"
        || spec == "@remotion/three"
        || spec == "@remotion/media-utils"
}


fn is_asset_spec(spec: &str) -> bool {
    let lower = spec.to_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".svg", ".ico",
     ".mp4", ".webm", ".mov", ".mp3", ".wav", ".m4a", ".aac", ".ogg",
     ".woff", ".woff2", ".ttf", ".otf", ".eot"]
        .iter().any(|e| lower.ends_with(e))
}

fn is_css_spec(spec: &str) -> bool {
    let lower = spec.to_lowercase();
    [".css", ".scss", ".sass", ".less"].iter().any(|e| lower.ends_with(e))
}

fn is_node_builtin(spec: &str) -> bool {
    let name = spec.strip_prefix("node:").unwrap_or(spec);
    matches!(name.split('/').next().unwrap_or(name),
        "fs" | "path" | "os" | "crypto" | "http" | "https" | "net" | "tls"
        | "stream" | "util" | "events" | "buffer" | "process" | "child_process"
        | "url" | "querystring" | "zlib" | "readline" | "worker_threads"
        | "perf_hooks" | "assert" | "tty" | "dns" | "module" | "vm")
        || spec.starts_with("node:")
}

/// Badan modul stub untuk aset/css, atau None bila modul biasa.
fn stub_module_body(path: &str, src: &str) -> Option<String> {
    if path.to_lowercase().ends_with(".svg") && !src.is_empty() {
        let mut enc = String::new();
        for b in src.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9'
                | b'-' | b'_' | b'.' | b'~' => enc.push(b as char),
                _ => enc.push_str(&format!("%{b:02X}")),
            }
        }
        return Some(format!(
            "module.exports.default='data:image/svg+xml,{enc}';             module.exports.ReactComponent=function(p){{return __h('img',Object.assign({{src:module.exports.default}},p),[]);}};"));
    }
    if let Some(name) = path.strip_prefix("asset:") {
        // Id unik per path ter-resolve (bukan basename): dua aset
        // bernama sama di folder berbeda tidak bertabrakan. Nilai
        // diambil dari __assets; __assetValue melempar error jelas
        // bila file tidak tersedia/ambigu.
        let lower = name.to_lowercase();
        let is_av = [".mp3", ".wav", ".m4a", ".aac", ".ogg",
                     ".mp4", ".webm", ".mov"]
            .iter().any(|e| lower.ends_with(e));
        if is_av && name.starts_with("public/") {
            // Audio/video public di-mux/ditangani native, bukan
            // __assets: nilai = path unik penuh (bukan basename).
            return Some(format!(
                "module.exports.default='{0}';\
                 module.exports.ReactComponent=function(p){{return __h('img',Object.assign({{src:module.exports.default}},p),[]);}};",
                json_escape(name)));
        }
        return Some(format!(
            "module.exports.default=__assetValue('{0}');\
             module.exports.ReactComponent=function(p){{return __h('img',Object.assign({{src:module.exports.default}},p),[]);}};",
            json_escape(name)));
    }
    if path.starts_with("css:") || is_css_spec(path) {
        // CSS tidak diterapkan (overlay painter subset); classnames
        // module mengembalikan nama kelas apa adanya.
        return Some(
            "module.exports.default=new Proxy({},{get:function(t,k){return typeof k==='string'?k:undefined;}});"
                .into());
    }
    None
}

/// Bundle manifest proyek jadi JS, atau "ERR:<pesan>".
pub fn bundle_project(manifest_json: &str) -> String {
    match bundle_inner(manifest_json) {
        Ok(js) => js,
        Err(e) => format!("ERR:{e}"),
    }
}

fn bundle_inner(manifest_json: &str) -> Result<String, String> {
    let files = parse_manifest(manifest_json)?;
    // Entry: src/index.ts(x) di mana pun, atau index.ts(x)
    let entry = files
        .keys()
        .filter(|k| {
            !k.contains("__MACOSX")
                && ["src/index.ts", "src/index.tsx", "src/index.js",
                    "src/index.jsx", "src/index.mjs"]
                    .iter().any(|e| k.ends_with(e))
                || ["index.ts", "index.tsx", "index.js", "index.jsx", "index.mjs"]
                    .contains(&k.as_str())
        })
        .min_by_key(|k| k.len())
        .cloned()
        .ok_or("src/index.ts(x) tidak ditemukan di ZIP; ini bukan proyek Remotion?")?;

    let needs_three = std::cell::Cell::new(false);
    let mut order: Vec<String> = Vec::new();
    let mut bodies: HashMap<String, String> = HashMap::new();
    let mut stack = vec![entry.clone()];
    while let Some(path) = stack.pop() {
        if bodies.contains_key(&path) {
            continue;
        }
        let src = files.get(&path).cloned().unwrap_or_default();
        if let Some(stub) = stub_module_body(&path, &src) {
            bodies.insert(path.clone(), stub);
            order.push(path);
            continue;
        }
        if path.ends_with(".json") {
            let trimmed = src.trim();
            let body = if trimmed.starts_with('{') {
                // named import dari JSON ikut jalan
                format!("module.exports=({trimmed});module.exports.default=module.exports;")
            } else {
                format!("module.exports.default={trimmed};")
            };
            bodies.insert(path.clone(), body);
            order.push(path);
            continue;
        }
        // Kumpulkan dependensi lokal dulu lewat resolve closure yang
        // mencatat ke stack.
        let deps = std::cell::RefCell::new(Vec::new());
        let resolve = |spec: &str| -> Result<String, String> {
            if spec.starts_with('.') || spec.starts_with("@/") || spec.starts_with("~/") {
                let (local_spec, from_path) = if let Some(rest) = spec.strip_prefix("@/")
                    .or_else(|| spec.strip_prefix("~/")) {
                    // alias @/ = src/ dari akar proyek
                    (format!("./{rest}"), "src/index.ts".to_string())
                } else {
                    (spec.to_string(), path.clone())
                };
                // Aset biner (gambar/font/audio/video) tidak ada di
                // manifest teks: stub dengan nama file, staticFile
                // di runtime mengganti dengan data URI dari ZIP.
                let clean_spec = local_spec
                    .split(['?', '#']).next().unwrap_or(&local_spec).to_string();
                if is_asset_spec(&clean_spec) {
                    // SVG teks ada di manifest: embed isinya
                    if clean_spec.to_lowercase().ends_with(".svg") {
                        if let Ok(id) = resolve_local(&files, &from_path, &clean_spec) {
                            deps.borrow_mut().push(id.clone());
                            return Ok(id);
                        }
                    }
                    let dir = match from_path.rfind('/') {
                        Some(i) => &from_path[..i],
                        None => "",
                    };
                    let resolved = normalize_path(&format!("{dir}/{clean_spec}"));
                    let id = format!("asset:{resolved}");
                    deps.borrow_mut().push(id.clone());
                    return Ok(id);
                }
                if is_css_spec(&clean_spec) {
                    let id = resolve_local(&files, &from_path, &clean_spec)
                        .unwrap_or_else(|_| format!("css:{}", clean_spec));
                    deps.borrow_mut().push(id.clone());
                    return Ok(id);
                }
                let id = resolve_local(&files, &from_path, &local_spec)?;
                deps.borrow_mut().push(id.clone());
                Ok(id)
            } else if is_node_builtin(spec) {
                Err(format!(
                    "Modul Node '{spec}' tidak tersedia di HP (render jalan di WKWebView, bukan Node)"))
            } else if spec.starts_with("@remotion/google-fonts") {
                Ok("@remotion/google-fonts".to_string())
            } else if spec == "remotion"
                || spec == "react"
                || spec == "react-dom"
                || spec == "react-dom/client"
                || is_three_spec(spec)
            {
                if is_three_spec(spec) {
                    needs_three.set(true);
                }
                Ok(spec.to_string())
            } else if UNSUPPORTED.iter().any(|u| spec == *u || spec.starts_with(&format!("{u}/"))) {
                Err(format!(
                    "Proyek ini memakai '{spec}' yang belum didukung render di HP. \
                     Yang didukung: remotion, react, three, @react-three/fiber, \
                     @remotion/three, @remotion/media-utils, dan modul lokal."
                ))
            } else {
                Err(format!(
                    "Paket '{spec}' belum didukung di HP (remotion, react, three, \
                     @react-three/fiber, @remotion/three, @remotion/media-utils, modul lokal)."
                ))
            }
        };
        let is_tsx = path.ends_with(".tsx") || path.ends_with(".jsx");
        let body = transform_module(&src, is_tsx, &resolve)?;
        bodies.insert(path.clone(), body);
        order.push(path);
        for d in deps.into_inner() {
            if !bodies.contains_key(&d) {
                stack.push(d);
            }
        }
    }

    let mut out = String::new();
    if needs_three.get() {
        // Penanda untuk Swift: muat Vendor/three-vendor.js sebelum bundle.
        out.push_str("/*c2v-three*/\n");
    }
    out.push_str(RUNTIME);
    out.push('\n');
    for path in &order {
        out.push_str(&format!(
            "__modules['{}']=function(module,exports,__require){{\n{}\n}};\n",
            json_escape(path),
            bodies[path]
        ));
    }
    out.push_str(&format!(
        "try{{__require('{}');}}catch(e){{window.__bundleError=__errText(e);}}\n",
        json_escape(&entry)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(pairs: &[(&str, &str)]) -> String {
        let mut s = String::from("{");
        for (i, (k, v)) in pairs.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("\"{}\":\"{}\"", json_escape(k), json_escape(v)));
        }
        s.push('}');
        s
    }

    #[test]
    fn jsx_basic() {
        let js = transform_code(
            "const el = <AbsoluteFill style={{background:'#000'}}><canvas ref={ref} width={W}/><Audio src={staticFile('a.mp3')}/></AbsoluteFill>;",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("__h(AbsoluteFill,{style:({background:'#000'})}"), "{js}");
        assert!(js.contains("__h('canvas',{ref:(ref),width:(W)},[])"), "{js}");
        assert!(js.contains("__h(Audio,{src:(staticFile('a.mp3'))},[])"), "{js}");
    }

    #[test]
    fn jsx_children_and_fragment() {
        let js = transform_code(
            "return (<><div className=\"x\">Halo {name}!</div>{items.map(i=><span key={i}>{i}</span>)}</>);",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("__h('__fragment',null,["), "{js}");
        assert!(js.contains("__h('div',{className:'x'},['Halo ',(name),'!'])"), "{js}");
        assert!(js.contains("__h('span',{key:(i)},[(i)])"), "{js}");
    }

    #[test]
    fn strips_ts_annotations() {
        let js = transform_code(
            "type V=[number,number]; const SHOTS: Record<string,[V,V]>={a:[1,2]}; const Cam=({shot,k}:{shot:string;k:number}): null=>{const m: Mood = x as Mood; return null;}; const r=useRef<HTMLCanvasElement>(null);",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(!js.contains("Record"), "{js}");
        assert!(!js.contains("shot:string"), "{js}");
        assert!(!js.contains("as Mood"), "{js}");
        assert!(js.contains("useRef(null)"), "{js}");
    }

    #[test]
    fn jsx_comment_child_dropped() {
        let js = transform_code(
            "const el = <div>{/* komentar */}<span>x</span>{/* lain */}</div>;",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(!js.contains("komentar"), "{js}");
        assert!(!js.contains("()"), "{js}");
    }

    #[test]
    fn strips_non_null_assertion() {
        let js = transform_code(
            "const g=c.getContext('2d')!;const y=x!.y;if(!a&&b!=c){f()}",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("getContext('2d');"), "{js}");
        assert!(js.contains("x.y"), "{js}");
        assert!(js.contains("!a&&b!=c"), "{js}");
        // Minified JS: else!0 / return!0 adalah NOT logika.
        let js2 = transform_code(
            "function f(x){if(x){g()}else!0===x&&h();return!0}",
            false,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js2.contains("else!0===x"), "{js2}");
        assert!(js2.contains("return!0"), "{js2}");
    }

    #[test]
    fn comparisons_not_jsx() {
        let js = transform_code(
            "if(a<b && c>d){x=a<b?1:2;} const y=arr.filter(v=>v<3);",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("a<b"), "{js}");
        assert!(!js.contains("__h("), "{js}");
    }

    #[test]
    fn bundle_live_binding_and_json() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {Episode} from './Episode';export const Root=()=><Composition id=\"Episode\" component={Episode} durationInFrames={90} fps={30} width={1080} height={1920}/>;"),
            ("src/Episode.tsx", "import {useRef,useLayoutEffect} from 'react';import {AbsoluteFill,useCurrentFrame} from 'remotion';import {x,setCtx} from './kit';import tl from './timeline.json';export const Episode=()=>{const ref=useRef(null);const f=useCurrentFrame();useLayoutEffect(()=>{setCtx(ref.current.getContext('2d'));x.fillRect(0,0,tl.length,f);},[f]);return <AbsoluteFill><canvas ref={ref} width={1080} height={1920}/></AbsoluteFill>;};"),
            ("src/kit.ts", "export let x;export const setCtx=(c)=>{x=c};"),
            ("src/timeline.json", "[1,2,3]"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        // live binding: x harus dibaca lewat exports modul kit
        assert!(js.contains(".x.fillRect"), "{js}");
        assert!(js.contains("Object.defineProperty(exports,'x'"), "{js}");
        assert!(js.contains("module.exports.default=[1,2,3]"), "{js}");
    }

    #[test]
    fn export_multi_declarator() {
        // Regresi Sumur: export const W=1080,H=1920 -> H harus ter-export,
        // kalau tidak canvas height=undefined -> 0 -> preview hitam.
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {W,H} from './kit';export const Root=()=><Composition id=\"Episode\" component={Root} durationInFrames={1} fps={30} width={W} height={H}/>;"),
            ("src/kit.ts", "export const W=1080,H=1920,TAU=7,K='#000';export let x=1,y=2;"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        for name in ["W", "H", "TAU", "K"] {
            assert!(js.contains(&format!("Object.defineProperty(exports,'{name}'")), "{name} tidak ter-export: {js}");
        }
        assert!(js.contains("Object.defineProperty(exports,'y'"), "{js}");
    }

    #[test]
    fn three_supported() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {ThreeCanvas} from '@remotion/three';import {useThree} from '@react-three/fiber';import {useAudioData,visualizeAudio} from '@remotion/media-utils';import * as THREE from 'three';import {Reflector} from 'three/examples/jsm/objects/Reflector.js';export const Root=()=><ThreeCanvas><mesh position={[0,1,0]}><boxGeometry args={[1,1,1]}/><meshStandardMaterial color=\"#f00\"/></mesh></ThreeCanvas>;"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.starts_with("/*c2v-three*/"), "penanda vendor three");
        assert!(js.contains("__require('@remotion/three')"), "{js}");
        assert!(js.contains("__require('three/examples/jsm/objects/Reflector.js')"), "{js}");
        assert!(js.contains("__h('mesh'"), "{js}");
    }

    #[test]
    fn drei_still_rejected() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {OrbitControls} from '@react-three/drei';export const Root=()=><OrbitControls/>;"),
        ]);
        let js = bundle_project(&m);
        assert!(js.starts_with("ERR:") && js.contains("drei"), "{js}");
    }

    #[test]
    fn regex_with_quote_not_string() {
        // Regresi Sumur Part 3: /[.?!]"?$/ — kutip di regex bukan
        // awal string; export sesudahnya harus tetap ditransform.
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {Episode} from './Episode';export const Root=()=><Composition id=\"Episode\" component={Episode} durationInFrames={90} fps={30} width={1080} height={1920}/>;" ),
            ("src/Episode.tsx", "const re=/[.?!]\"?$/;const ok=re.test('halo.');const bagi=10/2/5;export const Episode=()=><div>{ok?'ya':'tidak'}{bagi}</div>;"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(!js.contains("export const Episode"), "export bocor: {js}");
        assert!(js.contains("/[.?!]\"?$/"), "regex rusak: {js}");
    }

    #[test]
    fn ternary_parens_and_comparison_not_stripped() {
        // Regresi Part 1: len=two?(h?end-cut:cut-line.start):d dan
        // {walk:p<.95} tidak boleh dimakan sebagai anotasi/generik.
        let js = transform_code(
            "const len=two?(h?end-cut:cut-line.start):d;const o={walk:p<.95};const q=a<b?1:2;",
            false,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("two?(h?end-cut:cut-line.start):d"), "{js}");
        assert!(js.contains("walk:p<.95"), "{js}");
        assert!(js.contains("a<b?1:2"), "{js}");
    }

    #[test]
    fn enum_namespace_satisfies_generics() {
        let js = transform_code(
            "enum Warna{Merah='#f00',Biru='#00f'} const enum Arah{Atas,Bawah} namespace Util{export const ganda=(n:number)=>n*2;} const cfg={fps:30} satisfies Record<string,number>; const tup=[1,'a'] as const; const id=<T,>(v:T):T=>v; const ambil=<T extends {id:number}>(v:T)=>v.id; function bungkus<T>(v:T){return [v];} const hasil=Util.ganda(21)+id(1)+ambil({id:2})+bungkus(3)[0];",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("Warna"), "{js}");
        assert!(js.contains("(function(exports)"), "{js}");
        assert!(js.contains("})(Util);"), "{js}");
        assert!(!js.contains("satisfies"), "{js}");
        assert!(!js.contains("as const"), "{js}");
        assert!(!js.contains("<T"), "{js}");
    }

    #[test]
    fn class_modifiers_fields_decorator() {
        let js = transform_code(
            "@sealed class Kotak{public nama:string='x';private readonly isi=1;#rahasia=2;static buat(){return new Kotak();}constructor(private awalan:string){}label(){return this.awalan+this.#rahasia;}} abstract class Dasar{abstract jalan():void;abstract readonly nama:string;} class Turunan extends Dasar implements Bisa{jalan(){}readonly nama='t';}",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(!js.contains("@sealed"), "{js}");
        assert!(!js.contains("public nama"), "{js}");
        assert!(js.contains("this.awalan=awalan;"), "{js}");
        assert!(!js.contains("abstract"), "{js}");
        assert!(!js.contains("implements"), "{js}");
    }

    #[test]
    fn reexport_star_and_alias() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {nilai,versi} from './lib';export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={nilai} fps={30} width={10} height={10}/>;" ),
            ("src/lib/index.ts", "export * from './a';export {versi as versi} from './b';"),
            ("src/lib/a.ts", "export const nilai=42;"),
            ("src/lib/b.ts", "export const versi='v1';"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.contains("enumerable:true"), "{js}");
    }

    #[test]
    fn css_asset_json_named_and_alias_imports() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from '@/Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import './gaya.css';import styles from './gaya.module.css';import logo from './logo.png';import ikon from './ikon.svg';import data,{nama} from './data.json';import {x} from './kit.js';export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={x} fps={30} width={10} height={10}/>;" ),
            ("src/gaya.css", ".a{color:red}"),
            ("src/gaya.module.css", ".kotak{color:blue}"),
            ("src/ikon.svg", "<svg xmlns='http://www.w3.org/2000/svg'><rect width='4' height='4'/></svg>"),
            ("src/data.json", "{\"nama\":\"json-nama\"}"),
            ("src/kit.ts", "export const x=7;"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.contains("data:image/svg+xml,"), "{js}");
        assert!(js.contains("json-nama"), "{js}");
    }

    #[test]
    fn dynamic_import_and_clear_errors() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';const muat=()=>import('./lazy');export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
            ("src/lazy.ts", "export const v=1;"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.contains("__dynImport('src/lazy.ts')"), "{js}");

        for (src, needle) in [
            ("import fs from 'fs';export const Root=()=><div/>;", "fs"),
            ("import pad from 'left-pad';export const Root=()=><div/>;", "left-pad"),
            ("const x=await Promise.resolve(1);export const Root=()=><div/>;", "top-level await"),
            ("import X = require('./x');export const Root=()=><div/>;", "import-equals"),
        ] {
            let m = manifest(&[
                ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
                ("src/Root.tsx", src),
            ]);
            let js = bundle_project(&m);
            assert!(js.starts_with("ERR:") && js.contains(needle), "{needle}: {js}");
        }
    }

    #[test]
    fn jsx_member_entities_spread_children() {
        let js = transform_code(
            "const el=<Member.Judul title=\"a &amp; b\">Sintetis &amp; kawan {...items} &#65;</Member.Judul>;",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("__h(Member.Judul"), "{js}");
        assert!(js.contains("a & b"), "{js}");
        assert!(js.contains("Sintetis & kawan"), "{js}");
        assert!(js.contains("...items"), "{js}");
    }

    #[test]
    fn object_type_array_annotation_promo() {
        // Regresi promo v2: const HEADLINES: {words:string[];sub:string}[]
        // menyisakan "[]" bocor -> bundle gagal parse -> __getConfig
        // undefined. Postfix [] harus berlaku untuk tipe objek/kurung/
        // tuple juga, bukan cuma ident (HeroState[] sudah jalan).
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {Promo} from './Promo';export const Root=()=><Composition id=\"P\" component={Promo} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
            ("src/Promo.tsx", "import {useRef} from 'react';\ntype HeroState={w:number; // lebar\n accent:string;};\nconst STATES: HeroState[]=[{w:1,accent:'a'}];\nconst HEADLINES: {words: string[]; sub: string}[]=[{words:['A'],sub:'b'}];\nconst pasangan: [number,string][]=[[1,'a']];\nconst campuran: (string|number)[]=['a',1];\nconst kunci: HeroState['accent']='a';\nfunction mixState(a: HeroState, b: HeroState, t: number): HeroState { const m=(k: keyof HeroState)=>a[k] as number; return a; }\nconst draw=(ctx: CanvasRenderingContext2D, frame: number, springs: number[])=>springs[0];\nconst lines: string[]=[''];\nexport const Promo=()=>{const ref=useRef<HTMLCanvasElement>(null);return <canvas ref={ref}/>;};"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.contains("const STATES="), "{js}");
        assert!(js.contains("const HEADLINES="), "{js}");
        assert!(js.contains("const pasangan="), "{js}");
        assert!(js.contains("const campuran="), "{js}");
        assert!(js.contains("const kunci='a'"), "{js}");
        assert!(js.contains("function mixState(a, b, t)"), "{js}");
        assert!(!js.contains("keyof"), "{js}");
        assert!(!js.contains("as number"), "{js}");
        assert!(!js.contains("HeroState"), "{js}");
        assert!(js.contains("useRef(null)"), "{js}");
        assert!(!js.contains("[] =") && !js.contains("[]="), "sisa postfix bocor: {js}");
    }

    #[test]
    fn umd_local_three_default_import_pov() {
        // Regresi POV_Lantai12_Part1_Remotion.zip: Video.tsx mengimpor
        // {siapkan,gambar} dari './mesin.js', mesin.js (ESM) mengimpor
        // default THREE dari './three.js' lokal yang UMD. UMD mengisi
        // exports tanpa .default, jadi THREE jadi undefined dan
        // `new T.DataTexture` gagal di HP. Interop di __require harus
        // mengisi default = module.exports (atau global THREE).
        let m = manifest(&[
            ("src/index.tsx", "import {registerRoot,Composition} from 'remotion';import {Video} from './Video';const Root=()=><Composition id=\"POV\" component={Video} fps={30} width={720} height={1280} durationInFrames={90}/>;registerRoot(Root);"),
            ("src/Video.tsx", "import {AbsoluteFill,useCurrentFrame} from 'remotion';import {siapkan,gambar} from './mesin.js';export const Video=()=>{const frame=useCurrentFrame();return <AbsoluteFill><canvas width={720} height={1280}/></AbsoluteFill>;};"),
            ("src/mesin.js", "import THREE from './three.js';\nconst T=THREE;\nconst ramp=new T.DataTexture(new Uint8Array([255,255,255,255]),1,1,T.RGBAFormat);\nexport const siapkan=async(spec)=>{return ramp;};\nexport const gambar=(t)=>null;"),
            ("src/three.js", "!function(t,e){\"object\"==typeof exports&&\"undefined\"!=typeof module?e(exports):\"function\"==typeof define&&define.amd?define([\"exports\"],e):e((t=\"undefined\"!=typeof globalThis?globalThis:t||self).THREE={})}(this,(function(t){\"use strict\";function DataTexture(d,w,h,f){this.data=d;}t.DataTexture=DataTexture;t.RGBAFormat=1023;}));"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        // three lokal: vendor three bawaan tidak perlu dimuat
        assert!(!js.starts_with("/*c2v-three*/"), "three lokal tidak boleh memicu vendor: {js}");
        // interop CJS/UMD ada di runtime __require
        assert!(js.contains("ex.default=ex"), "interop default hilang: {js}");
        assert!(js.contains("window.THREE!==prevTHREE"), "fallback global THREE hilang: {js}");
        // pola import aslinya utuh: mesin membaca .default dari three.js
        assert!(js.contains("__require('src/three.js')"), "{js}");
        assert!(js.contains(".default"), "{js}");
        assert!(js.contains("new T.DataTexture"), "{js}");
    }

    #[test]
    fn jsx_closing_tag_does_not_swallow_following_export_import() {
        // Bug kritis: </div> dibaca regex oleh pass-1 sehingga
        // export/import sesudahnya tertelan.
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {Episode,sesudah} from './Episode';export const Root=()=><Composition id=\"E\" component={Episode} durationInFrames={sesudah} fps={30} width={10} height={10}/>;" ),
            ("src/Episode.tsx", "export const Episode=()=><div><span>halo</span><p>isi</p></div>;\nexport const sesudah=42;\nconst el=<section>{sesudah}</section>;\nimport {tambahan} from './kit';\nexport const total=sesudah+tambahan;"),
            ("src/kit.ts", "export const tambahan=1;"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(!js.contains("export const sesudah"), "export tertelan JSX: {js}");
        assert!(js.contains("Object.defineProperty(exports,'sesudah'"), "{js}");
        assert!(js.contains("Object.defineProperty(exports,'total'"), "{js}");
        assert!(js.contains("__require('src/kit.ts')"), "import sesudah JSX tertelan: {js}");
        assert!(js.contains("__h('div'"), "{js}");
    }

    #[test]
    fn export_async_and_generator_functions() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {ambil,gen,agen} from './kit';export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
            ("src/kit.ts", "export async function ambil(){return 1;}\nexport function* gen(){yield 1;}\nexport async function* agen(){yield 2;}"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.contains("async function ambil"), "{js}");
        assert!(js.contains("function* gen"), "{js}");
        assert!(js.contains("async function* agen"), "{js}");
        assert!(!js.contains("function function"), "{js}");
        assert!(!js.contains("function**"), "{js}");
        for name in ["ambil", "gen", "agen"] {
            assert!(js.contains(&format!("Object.defineProperty(exports,'{name}'")), "{js}");
        }
    }

    #[test]
    fn class_method_modifiers() {
        let js = transform_code(
            "abstract class Dasar{abstract jalan():Promise<void>;abstract nama:string;}\
             class Turunan extends Dasar{\
             protected override async jalan(){}\
             public readonly label(){return 'x';}\
             private static buat(){return new Turunan();}\
             public get nilai(){return 1;}\
             private *gen(){yield 1;}\
             public nama='t';\
             declare cadangan:string;\
             foo(x:string):void;\
             foo(x:unknown){}}",
            true,
            &HashMap::new(),
        )
        .unwrap();
        for bad in ["public ", "private ", "protected ", "override ", "abstract ", "declare "] {
            assert!(!js.contains(bad), "modifier {bad} bocor: {js}");
        }
        assert!(js.contains("async jalan()"), "{js}");
        assert!(js.contains("static buat()"), "{js}");
        assert!(js.contains("get nilai()"), "{js}");
        assert!(js.contains("*gen()"), "{js}");
        assert!(js.contains("foo(x){}"), "overload signature tidak dibuang: {js}");
    }

    #[test]
    fn namespace_enum_merge_and_self_reference() {
        let js = transform_code(
            "const awal=1\nnamespace N{const rahasia=2;export const x=rahasia;export const y=N.x+1;}\
             namespace N{export const z=3;}\
             enum E{A=1,B=A+1,C=E.B+1}\
             enum E{D=10}\
             namespace M{export function f(){return N.z;}}",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("(function(exports)"), "{js}");
        assert!(js.contains("})(N);"), "{js}");
        assert!(js.contains("const rahasia=2"), "isi namespace hilang: {js}");
        // Lewat bundle penuh: export member namespace tidak boleh
        // ter-hoist jadi export modul.
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {hasil} from './kit';export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
            ("src/kit.ts", "namespace N{const rahasia=2;export const x=rahasia;export const y=N.x+1;}export const hasil=N.y;"),
        ]);
        let js2 = bundle_project(&m);
        assert!(!js2.starts_with("ERR:"), "{js2}");
        assert!(js2.contains("(function(exports){Object.defineProperty(exports,'x'"),
            "getter member namespace hilang: {js2}");
        assert_eq!(js.matches("var E=((").count(), 2, "enum merge: {js}");
        assert!(js.contains("var E=((__o)"), "{js}");
        assert!(js.contains("const A=__o['A']"), "self-reference enum: {js}");
        assert!(js.contains("const E=__o"), "{js}");
    }

    #[test]
    fn import_type_from_unknown_erased() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';\
             import type {Foo} from 'paket-tidak-ada';\
             import type Bar from './tidak-ada';\
             import {type Baz} from 'juga-tidak-ada';\
             import type * as Ns from 'ns-tidak-ada';\
             export type {Qux} from 'export-tidak-ada';\
             export {type Quux} from './export-tidak-ada';\
             export type * from 'star-tidak-ada';\
             export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        for bad in ["paket-tidak-ada", "tidak-ada", "juga-tidak-ada", "ns-tidak-ada"] {
            assert!(!js.contains(&format!("__require('{bad}")), "{bad} tidak ter-erase: {js}");
            assert!(!js.contains(&format!("__require('src/{bad}")), "{bad} tidak ter-erase: {js}");
        }
    }

    #[test]
    fn asset_import_unique_per_path() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';\
             import logoA from './a/logo.png';\
             import logoB from './b/logo.png';\
             import font from './font.ttf?url';\
             import suara from './suara.mp3';\
             export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.contains("__modules['asset:src/a/logo.png']"), "{js}");
        assert!(js.contains("__modules['asset:src/b/logo.png']"), "{js}");
        assert!(js.contains("__assetValue('src/a/logo.png')"), "{js}");
        assert!(js.contains("__assetValue('src/font.ttf')"), "{js}");
        assert!(js.contains("__assetValue('src/suara.mp3')"), "{js}");
        assert!(!js.contains("asset:logo.png"), "basename collision: {js}");
        assert!(js.contains("tidak ditemukan di ZIP"), "error aset jelas: {js}");
    }

    #[test]
    fn decorator_semantics_and_clear_errors() {
        let js = transform_code(
            "function sealed(c){return c;}\
             function log(t,k,d){return d;}\
             @sealed class Kotak{@log label(){return 'x';} @log static buat(){return new Kotak();}}\
             const Biasa=class TanpaDecorator{label(){return 'y';}};",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("let Kotak=(function(){class Kotak"), "{js}");
        assert!(js.contains("__decorateMember(Kotak.prototype,'label',[log]);"), "{js}");
        assert!(js.contains("__decorateMember(Kotak,'buat',[log]);"), "{js}");
        assert!(js.contains("return __decorateClass([sealed],Kotak);})()"), "{js}");
        assert!(js.contains("class TanpaDecorator"), "{js}");
        assert!(!js.contains("let TanpaDecorator=(function"), "class tanpa decorator tidak di-wrap: {js}");

        // export @decorator class
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';import {Kotak} from './kit';export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
            ("src/kit.ts", "function sealed(c){c.terkunci=true;return c;}\nexport @sealed class Kotak{}"),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.contains("__decorateClass([sealed],Kotak)"), "{js}");

        for (src, needle) in [
            ("class K{constructor(@Inject() x:string){}}", "decorator parameter"),
            ("@dec function f(){}", "decorator"),
            ("class K{@dec accessor x=1;}", "accessor"),
        ] {
            let err = transform_code(src, true, &HashMap::new()).unwrap_err();
            assert!(err.contains(needle), "{src}: {err}");
        }
    }

    #[test]
    fn dynamic_import_meta_tla_generic_jsx() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition} from 'remotion';\
             const nama='./lazy';const muat=()=>import(nama);\
             const url=import.meta.url;const mode=import.meta.env.MODE;\
             const glob=import.meta.glob('./*.tsx');\
             export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        assert!(js.contains("__dynImportExpr((nama))"), "{js}");
        assert!(js.contains("__importMeta.url"), "{js}");
        assert!(js.contains("__importMeta.env.MODE"), "{js}");
        assert!(js.contains("__importMeta.glob("), "{js}");
        assert!(js.contains("dynamic import non-literal"), "{js}");

        for src in ["{ await x; }", "for await (const x of y) {}", "if (x) { await y; }"] {
            let err = transform_code(src, true, &HashMap::new()).unwrap_err();
            assert!(err.contains("top-level await"), "{src}: {err}");
        }
        let ok = transform_code(
            "async function f(){for await (const x of y) { await g(x); }}\
             const h=async()=>await f();\
             const i=async()=>{await f();};\
             class K{async jalan(){await f();}}",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(ok.contains("for await"), "{ok}");

        let js = transform_code(
            "const el=<List<Item> items={[]}><span>x</span></List>;",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("__h(List,{items:([])}"), "{js}");
    }

    #[test]
    fn shim_missing_exports() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition,Folder,Still,interpolateColors,Html5Audio,Html5Video} from 'remotion';\
             import {createRef} from 'react';\
             const ref=createRef();const warna=interpolateColors(0.5,[0,1],['#000','#fff']);\
             export const Root=()=><Folder name=\"Grup\"><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/><Still id=\"S\" component={Root} width={10} height={10}/></Folder>;" ),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        for needle in ["Folder:function", "Still:function", "interpolateColors:interpolateColors",
                       "Html5Audio:function", "Html5Video:function", "createRef:function"] {
            assert!(js.contains(needle), "shim {needle} hilang: {js}");
        }
    }

    #[test]
    fn delay_render_pending_and_capture_waits() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {Composition,delayRender,continueRender} from 'remotion';\
             export const Root=()=><Composition id=\"E\" component={Root} durationInFrames={1} fps={30} width={10} height={10}/>;" ),
        ]);
        let js = bundle_project(&m);
        assert!(!js.starts_with("ERR:"), "{js}");
        for needle in ["__delayHandles", "delayRender:__delayRender",
                       "continueRender:__continueRender",
                       "__delayPending().length===0)return first",
                       "delayRender tidak selesai dalam 25 detik",
                       "!window.__rendering)__queueRerender"] {
            assert!(js.contains(needle), "{needle}: {js}");
        }
    }

    #[test]
    fn jsx_depth_limit_clear_error() {
        let mut src = String::from("const el=");
        for _ in 0..250 {
            src.push_str("<div>");
        }
        src.push('x');
        for _ in 0..250 {
            src.push_str("</div>");
        }
        src.push(';');
        let err = transform_code(&src, true, &HashMap::new()).unwrap_err();
        assert!(err.contains("JSX bersarang terlalu dalam"), "{err}");
        // Kedalaman wajar tetap jalan.
        let mut src = String::from("const el=");
        for _ in 0..50 {
            src.push_str("<div>");
        }
        src.push('x');
        for _ in 0..50 {
            src.push_str("</div>");
        }
        src.push(';');
        assert!(transform_code(&src, true, &HashMap::new()).is_ok());
    }

}
