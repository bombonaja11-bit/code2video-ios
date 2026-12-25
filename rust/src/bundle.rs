//! Bundler proyek Remotion canvas -> satu JS untuk WKWebView.
//!
//! Manifest masuk sebagai JSON {"path":"isi teks",...}. Modul lokal
//! di-resolve rekursif dari src/index.ts(x); 'remotion'/'react' diganti
//! shim runtime di bawah; JSON di-inline. TS ringan di-strip dan JSX
//! diubah jadi panggilan h(). Proyek three.js ditolak dengan ERR jelas
//! (WebGL tidak didukung jalur capture canvas 2D ini).

use std::collections::HashMap;

use crate::zip::json_escape;

// ---------------------------------------------------------------------
// Runtime shim (remotion + react minimal, deterministik per frame)
// ---------------------------------------------------------------------
const RUNTIME: &str = r#"
'use strict';
window.__frame=0;window.__config=null;window.__comp=null;window.__root=null;
window.__audioSrc=null;window.__hooks=[];window.__hookIdx=0;window.__effects=[];
window.__seqStack=[];
function __hook(init){var i=window.__hookIdx++;if(!(i in window.__hooks))window.__hooks[i]=init();return window.__hooks[i];}
var React={
  createElement:function(t,p){return h(t,p,[].slice.call(arguments,2));},
  Fragment:'__fragment',
  useRef:function(init){return __hook(function(){return{current:init===undefined?null:init};});},
  useState:function(init){var s=__hook(function(){return{v:typeof init==='function'?init():init};});
    return [s.v,function(nv){s.v=typeof nv==='function'?nv(s.v):nv;}];},
  useMemo:function(fn){return fn();},
  useCallback:function(fn){return fn;},
  useEffect:function(fn){window.__effects.push(fn);},
  useLayoutEffect:function(fn){window.__effects.push(fn);},
  useContext:function(ctx){return ctx&&ctx._current!==undefined?ctx._current:null;},
  createContext:function(def){var c={_current:def,Provider:function(p){c._current=p.value;return p.children;}};return c;},
  memo:function(fn){return fn;},
  forwardRef:function(fn){return function(p){return fn(p,p&&p.ref);};},
  Children:{map:function(c,fn){return (Array.isArray(c)?c:[c]).map(fn);},toArray:function(c){return Array.isArray(c)?c:[c];}}
};
React.default=React;
function __applyStyle(el,style){if(!style)return;for(var k in style){var v=style[k];
  if(typeof v==='number'&&!/opacity|zIndex|fontWeight|flex|order|lineHeight/.test(k))v=v+'px';
  el.style[k]=v;}}
function h(tag,props,children){
  props=props||{};
  var kids=[];
  (function flat(c){if(c===null||c===undefined||c===false||c===true)return;
    if(Array.isArray(c)){c.forEach(flat);}else kids.push(c);})(children);
  if(tag==='__fragment')return kids;
  if(typeof tag==='function'){
    var p={};for(var k in props)p[k]=props[k];
    p.children=kids.length===1?kids[0]:kids;
    return tag(p);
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
  kids.forEach(function(c){
    if(typeof c==='string'||typeof c==='number')el.appendChild(document.createTextNode(String(c)));
    else if(c&&c.nodeType)el.appendChild(c);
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
function interpolate(input,inputRange,outputRange,opts){
  opts=opts||{};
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
  return from+(to-from)*v;
}
function __seqOffset(){var s=0;window.__seqStack.forEach(function(v){s+=v;});return s;}
var Remotion={
  registerRoot:function(root){window.__root=root;},
  Composition:function(props){return{__composition:props};},
  AbsoluteFill:function(props){
    var p={};for(var k in props)p[k]=props[k];
    var style={position:'absolute',top:0,left:0,right:0,bottom:0,width:'100%',height:'100%'};
    if(props.style)for(var s in props.style)style[s]=props.style[s];
    p.style=style;
    return h('div',p,[props.children]);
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
  Audio:function(props){if(props.src)window.__audioSrc=props.src;return null;},
  Video:function(props){if(props.src)window.__audioSrc=props.src;return null;},
  Img:function(props){return h('img',props,[]);},
  IFrame:function(props){return h('iframe',props,[]);},
  staticFile:function(p){return p;},
  useCurrentFrame:function(){return window.__frame-__seqOffset();},
  useVideoConfig:function(){return window.__config||{width:1080,height:1920,fps:30,durationInFrames:1,id:'Episode'};},
  interpolate:interpolate,
  spring:spring,
  Easing:Easing,
  random:function(seed){
    var s=0,str=String(seed);
    for(var i=0;i<str.length;i++)s=(s*31+str.charCodeAt(i))>>>0;
    s=(s*16807)%2147483647;return s/2147483647;
  },
  delayRender:function(){return 1;},
  continueRender:function(){},
  cancelRender:function(err){throw err;},
  getInputProps:function(){return {};},
  Loop:function(props){return props.children;},
  Freeze:function(props){return props.children;},
  Series:function(props){return props.children;},
  useRemotionEnvironment:function(){return{isRendering:true,isStudio:false,isPlayer:false};},
  measureSpring:function(){return 30;}
};
Remotion.Series.Sequence=Remotion.Sequence;
var __modules={},__cache={};
function __require(id){
  if(id==='remotion')return Remotion;
  if(id==='react')return React;
  if(id==='react-dom'||id==='react-dom/client')return{createRoot:function(){return{render:function(){}};},render:function(){}};
  if(__cache[id])return __cache[id].exports;
  var fn=__modules[id];
  if(!fn)throw new Error('Modul tidak ditemukan: '+id);
  var module={exports:{}};
  __cache[id]=module;
  fn(module,module.exports,__require);
  return module.exports;
}
window.__getConfig=function(){
  try{
    if(!window.__root)return 'ERR:no-root';
    var el=window.__root();
    var props=el&&el.__composition;
    if(!props)return 'ERR:no-composition';
    window.__comp=props;
    window.__config={id:props.id||'Episode',width:props.width,height:props.height,
      fps:props.fps,durationInFrames:props.durationInFrames};
    return JSON.stringify(window.__config);
  }catch(e){return 'ERR:js:'+(e&&e.message||e);}
};
window.__setFrame=function(f){
  window.__frame=f;window.__hookIdx=0;window.__effects=[];window.__seqStack=[];
  if(!window.__comp)throw new Error('Komposisi belum dimuat');
  var el=window.__comp.component(window.__comp.defaultProps||{});
  var root=document.getElementById('root');
  while(root.firstChild)root.removeChild(root.firstChild);
  (function mount(c){
    if(c===null||c===undefined||c===false)return;
    if(Array.isArray(c)){c.forEach(mount);return;}
    if(typeof c==='string'||typeof c==='number'){root.appendChild(document.createTextNode(String(c)));return;}
    if(c.nodeType)root.appendChild(c);
  })(el);
  var effects=window.__effects;window.__effects=[];
  effects.forEach(function(fn){var cleanup=fn();});
};
window.__capture=function(f){
  try{
    window.__setFrame(f);
    var canvas=document.getElementById('c2v-canvas')||document.querySelector('canvas');
    if(!canvas)return 'ERR:no-canvas';
    return canvas.toDataURL('image/png');
  }catch(e){return 'ERR:js:'+(e&&e.message||e);}
};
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
    chars: Vec<char>,
    pos: usize,
}

impl Scanner {
    fn new(s: &str) -> Self {
        Scanner { chars: s.chars().collect(), pos: 0 }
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

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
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
    let mut mod_counter = 0usize;

    // Kita proses dalam dua tahap: pertama pisahkan pernyataan import/export
    // dengan scanner tingkat atas, sisanya ditransform di tahap kedua.
    // Untuk kesederhanaan, tahap ini memindai seluruh sumber dan mencatat
    // rentang import yang harus dibuang.
    let mut stripped = String::new();
    let mut prev_sig: Option<char> = None;
    while sc.pos < sc.chars.len() {
        let c = sc.peek().unwrap();
        // String / template / komentar: salin apa adanya
        if c == '"' || c == '\'' || c == '`' {
            let start = sc.pos;
            copy_string_like(&mut sc);
            stripped.extend(&sc.chars[start..sc.pos]);
            prev_sig = Some(c);
            continue;
        }
        if c == '/' && (sc.peek_at(1) == Some('/') || sc.peek_at(1) == Some('*')) {
            let start = sc.pos;
            sc.skip_ws_comments();
            stripped.extend(&sc.chars[start..sc.pos]);
            continue;
        }
        if is_ident_start(c) {
            let start = sc.pos;
            let ident = sc.read_ident();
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
                // import type ...
                let save = sc.pos;
                if sc.peek().map(is_ident_start).unwrap_or(false) {
                    let w = sc.read_ident();
                    if w != "type" {
                        sc.pos = save;
                    }
                }
                sc.skip_ws_comments();
                let mut named: Vec<(String, String)> = Vec::new();
                let mut default_local: Option<String> = None;
                let mut ns_local: Option<String> = None;
                if sc.peek() == Some('{') {
                    sc.bump();
                    loop {
                        sc.skip_ws_comments();
                        if sc.peek() == Some('}') {
                            sc.bump();
                            break;
                        }
                        if sc.peek() == Some(',') {
                            sc.bump();
                            continue;
                        }
                        let first = sc.read_ident();
                        sc.skip_ws_comments();
                        let local = if sc.starts_with("as")
                            && !sc
                                .peek_at(2)
                                .map(|c| c.is_alphanumeric() || c == '_' || c == '$')
                                .unwrap_or(false)
                        {
                            sc.pos += 2;
                            sc.skip_ws_comments();
                            sc.read_ident()
                        } else {
                            first.clone()
                        };
                        if first == "type" && local == "type" {
                            // `type` sebagai nama impor biasa; abaikan
                        } else if !first.is_empty() {
                            named.push((first, local));
                        }
                    }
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
                            sc.bump();
                            loop {
                                sc.skip_ws_comments();
                                if sc.peek() == Some('}') {
                                    sc.bump();
                                    break;
                                }
                                if sc.peek() == Some(',') {
                                    sc.bump();
                                    continue;
                                }
                                let first = sc.read_ident();
                                sc.skip_ws_comments();
                                let local = if sc.starts_with("as") {
                                    sc.pos += 2;
                                    sc.skip_ws_comments();
                                    sc.read_ident()
                                } else {
                                    first.clone()
                                };
                                if !first.is_empty() {
                                    named.push((first, local));
                                }
                            }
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
                if sc.peek() == Some(';') {
                    sc.bump();
                }
                if !spec.is_empty() {
                    imports.push((spec, named, default_local, ns_local));
                }
                prev_sig = Some(';');
                continue;
            }
            if ident == "export" && prev_sig != Some('.') {
                sc.skip_ws_comments();
                // export type/interface ... -> buang
                let save = sc.pos;
                let w = if sc.peek().map(is_ident_start).unwrap_or(false) {
                    sc.read_ident()
                } else {
                    String::new()
                };
                match w.as_str() {
                    "type" | "interface" => {
                        skip_type_decl(&mut sc);
                        prev_sig = Some(';');
                        continue;
                    }
                    "default" => {
                        stripped.push_str("exports.default=");
                        prev_sig = Some('=');
                        continue;
                    }
                    "const" | "let" | "var" | "function" | "class" | "async" => {
                        stripped.push_str(&w);
                        stripped.push(' ');
                        // nama berikutnya dicatat untuk exports di akhir,
                        // kecuali let/var yang butuh live binding.
                        let save2 = sc.pos;
                        sc.skip_ws_comments();
                        if w == "async" {
                            let _ = sc.read_ident(); // function
                            stripped.push_str("function ");
                        }
                        sc.skip_ws_comments();
                        let name = sc.read_ident();
                        sc.pos = save2;
                        if !name.is_empty() {
                            if w == "let" || w == "var" {
                                export_assigns.push(format!(
                                    "Object.defineProperty(exports,'{name}',{{get:()=>{name},set:v=>{{ {name}=v; }}}});"
                                ));
                            } else {
                                export_assigns.push(format!("exports.{name}={name};"));
                            }
                        }
                        prev_sig = Some(' ');
                        continue;
                    }
                    "" => {
                        // export {a, b as c}
                        sc.pos = save;
                        sc.skip_ws_comments();
                        if sc.peek() == Some('{') {
                            sc.bump();
                            loop {
                                sc.skip_ws_comments();
                                if sc.peek() == Some('}') {
                                    sc.bump();
                                    break;
                                }
                                if sc.peek() == Some(',') {
                                    sc.bump();
                                    continue;
                                }
                                let first = sc.read_ident();
                                sc.skip_ws_comments();
                                let exported = if sc.starts_with("as") {
                                    sc.pos += 2;
                                    sc.skip_ws_comments();
                                    sc.read_ident()
                                } else {
                                    first.clone()
                                };
                                if !first.is_empty() {
                                    export_assigns
                                        .push(format!("exports.{exported}={first};"));
                                }
                            }
                            sc.skip_ws_comments();
                            if sc.peek() == Some(';') {
                                sc.bump();
                            }
                            prev_sig = Some(';');
                            continue;
                        }
                        stripped.push_str("export");
                        prev_sig = Some('t');
                        continue;
                    }
                    _ => {
                        sc.pos = save;
                        stripped.push_str("export ");
                        prev_sig = Some(' ');
                        continue;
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
            continue;
        }
        stripped.push(c);
        if !c.is_whitespace() {
            prev_sig = Some(c);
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

    let transformed = transform_code(&stripped, is_tsx, &import_map)?;
    body.push_str(&prelude);
    body.push_str(&transformed);
    body.push('\n');
    for a in &export_assigns {
        body.push_str(a);
        body.push('\n');
    }
    Ok(body)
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
    let mut sc = Scanner::new(src);
    let mut out = String::new();
    transform_into(&mut sc, is_tsx, import_map, &mut out, false)?;
    Ok(out)
}

/// Proses sampai akhir atau (bila stop_at_brace) '}' penutup kedalaman 0
/// (tidak dikonsumsi). Mengembalikan prev_sig terakhir.
fn transform_into(
    sc: &mut Scanner,
    is_tsx: bool,
    import_map: &HashMap<String, String>,
    out: &mut String,
    stop_at_brace: bool,
) -> Result<Option<char>, String> {
    let mut prev_sig: Option<char> = None;
    let mut prev_ident = String::new();
    let mut depth_brace = 0i32;
    let mut brace_is_object: Vec<bool> = Vec::new();
    while let Some(c) = sc.peek() {
        if stop_at_brace && c == '}' && depth_brace == 0 {
            break;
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
                            transform_into(sc, is_tsx, import_map, out, true)?;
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
            '<' if is_tsx
                && (sc.peek_at(1).map(is_ident_start).unwrap_or(false)
                    || sc.peek_at(1) == Some('>'))
                && jsx_allowed(prev_sig, &prev_ident) =>
            {
                let el = parse_jsx(sc, import_map)?;
                out.push_str(&el);
                prev_sig = Some(')');
                prev_ident.clear();
            }
            '(' => {
                // Mungkin daftar parameter: cek apakah diikuti => atau {
                // dan mengandung anotasi ':' tingkat atas -> strip anotasi.
                if let Some(params) = try_strip_params(sc, is_tsx, import_map)? {
                    out.push_str(&params);
                    prev_sig = Some(')');
                    prev_ident.clear();
                } else {
                    out.push('(');
                    sc.bump();
                    prev_sig = Some('(');
                    prev_ident.clear();
                }
            }
            ':' if prev_sig == Some(')') => {
                // Anotasi return type: ): Type { atau ): Type =>
                let save = sc.pos;
                sc.bump();
                sc.skip_ws_comments();
                if sc.peek().map(is_ident_start).unwrap_or(false)
                    || sc.peek() == Some('{')
                    || sc.peek() == Some('[')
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
                brace_is_object.push(matches!(
                    prev_sig,
                    Some('=') | Some(':') | Some(',') | Some('(') | Some('[') | Some('?')
                ) || prev_ident == "return");
                out.push('{');
                sc.bump();
                prev_sig = Some('{');
                prev_ident.clear();
            }
            '}' => {
                depth_brace -= 1;
                brace_is_object.pop();
                out.push('}');
                sc.bump();
                prev_sig = Some('}');
                prev_ident.clear();
            }
            _ if is_ident_start(c) => {
                let ident = sc.read_ident();
                // `as Type` cast
                if ident == "as"
                    && prev_sig != Some('.')
                    && !matches!(prev_sig, Some('{') | Some(','))
                {
                    let save = sc.pos;
                    sc.skip_ws_comments();
                    if sc.peek().map(is_ident_start).unwrap_or(false) {
                        skip_type_expr(sc);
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
                        if sc.peek() == Some('(') {
                            // generik dibuang
                        } else {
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
                    if sc.peek() == Some(':') {
                        sc.bump();
                        skip_type_expr(sc);
                    } else {
                        sc.pos = save;
                    }
                }
                if let Some(repl) = import_map.get(&ident) {
                    if prev_sig == Some('.') {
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
                prev_sig = ident.chars().last();
                prev_ident = ident;
            }
            _ => {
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
            ';' | '\n' if depth > 0 => return false,
            _ => {}
        }
        sc.bump();
    }
    false
}

/// Lewati ekspresi tipe: Ident(.Ident)*(<...>)?([])*( | ...)* dst.
fn skip_type_expr(sc: &mut Scanner) {
    sc.skip_ws_comments();
    loop {
        match sc.peek() {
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
) -> Result<Option<String>, String> {
    // Cari ')' pasangan
    let start = sc.pos;
    let mut depth = 0i32;
    let mut i = start;
    let chars = &sc.chars;
    let mut has_colon = false;
    let mut has_question = false;
    while i < chars.len() {
        match chars[i] {
            '"' | '\'' | '`' => {
                let mut tmp = Scanner { chars: chars.clone(), pos: i };
                copy_string_like(&mut tmp);
                i = tmp.pos;
                continue;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            ':' if depth == 1 => has_colon = true,
            '?' if depth == 1 => has_question = true,
            _ => {}
        }
        i += 1;
    }
    // '?' di kedalaman 1 = ternary, bukan daftar parameter.
    if i >= chars.len() || !has_colon || has_question {
        return Ok(None);
    }
    // Setelah ')' harus => atau { atau : (return type)
    let mut j = i + 1;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    let after_ok = (j + 1 < chars.len() && chars[j] == '=' && chars[j + 1] == '>')
        || chars.get(j) == Some(&'{')
        || chars.get(j) == Some(&':');
    if !after_ok {
        return Ok(None);
    }
    // Transform isi parameter, buang ": type" di kedalaman 1.
    let inner: String = chars[start + 1..i].iter().collect();
    let mut psc = Scanner::new(&inner);
    let mut out = String::from("(");
    let mut d = 0i32;
    while let Some(c) = psc.peek() {
        match c {
            '"' | '\'' | '`' => {
                let s = psc.pos;
                copy_string_like(&mut psc);
                out.extend(&psc.chars[s..psc.pos]);
            }
            '(' | '[' | '{' => {
                d += 1;
                out.push(c);
                psc.bump();
            }
            ')' | ']' | '}' => {
                d -= 1;
                out.push(c);
                psc.bump();
            }
            ':' if d == 0 => {
                // Anotasi parameter (bukan default value / ternary):
                // buang sampai ',' atau akhir di kedalaman 0, tapi
                // berhenti bila ketemu '=' (default) di kedalaman 0.
                psc.bump();
                // lewati tipe: sampai , = ) di kedalaman 0
                let mut td = 0i32;
                while let Some(tc) = psc.peek() {
                    match tc {
                        '(' | '[' | '{' | '<' => td += 1,
                        ')' | ']' | '}' | '>' => {
                            if td == 0 {
                                break;
                            }
                            td -= 1;
                        }
                        ',' | '=' if td == 0 => break,
                        '"' | '\'' | '`' => {
                            copy_string_like(&mut psc);
                            continue;
                        }
                        _ => {}
                    }
                    psc.bump();
                }
            }
            _ if is_ident_start(c) => {
                let ident = psc.read_ident();
                if let Some(repl) = import_map.get(&ident) {
                    out.push_str(repl);
                } else {
                    out.push_str(&ident);
                }
            }
            _ => {
                out.push(c);
                psc.bump();
            }
        }
    }
    let _ = is_tsx;
    out.push(')');
    sc.pos = i + 1;
    Ok(Some(out))
}

/// Parse elemen JSX di posisi '<', kembalikan panggilan h(...).
fn parse_jsx(sc: &mut Scanner, import_map: &HashMap<String, String>) -> Result<String, String> {
    sc.bump(); // <
    // Fragment <>
    if sc.peek() == Some('>') {
        sc.bump();
        let children = parse_jsx_children(sc, "", import_map)?;
        return Ok(format!("h('__fragment',null,[{}])", children.join(",")));
    }
    let mut tag = String::new();
    while let Some(c) = sc.peek() {
        if c.is_alphanumeric() || c == '_' || c == '$' || c == '.' || c == '-' {
            tag.push(c);
            sc.bump();
        } else {
            break;
        }
    }
    if tag.is_empty() {
        return Err("JSX tidak valid".into());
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
                    transform_into(sc, true, import_map, &mut expr, true)?;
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
                            let v = sc.read_string();
                            format!("'{}'", json_escape(&v).replace('\'', "\\'"))
                        }
                        Some('{') => {
                            sc.bump();
                            let mut expr = String::new();
                            transform_into(sc, true, import_map, &mut expr, true)?;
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
        parse_jsx_children(sc, &tag, import_map)?
    };
    let tag_expr = if tag.chars().next().map(|c| c.is_lowercase()).unwrap_or(false)
        && !tag.contains('.')
    {
        format!("'{tag}'")
    } else if let Some(repl) = import_map.get(&tag) {
        repl.clone()
    } else {
        tag.clone()
    };
    Ok(format!(
        "h({tag_expr},{{{}}},[{}])",
        attrs.join(","),
        children.join(",")
    ))
}

fn parse_jsx_children(
    sc: &mut Scanner,
    tag: &str,
    import_map: &HashMap<String, String>,
) -> Result<Vec<String>, String> {
    let mut children = Vec::new();
    let mut text = String::new();
    let flush_text = |text: &mut String, children: &mut Vec<String>| {
        let t = text.trim();
        if !t.is_empty() {
            children.push(format!("'{}'", json_escape(t).replace('\'', "\\'")));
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
                children.push(parse_jsx(sc, import_map)?);
            }
            Some('{') => {
                flush_text(&mut text, &mut children);
                sc.bump();
                let mut expr = String::new();
                transform_into(sc, true, import_map, &mut expr, true)?;
                if sc.peek() == Some('}') {
                    sc.bump();
                }
                let e = expr.trim();
                // Komentar JSX {/* ... */} menghasilkan kosong
                if !e.is_empty() {
                    children.push(format!("({e})"));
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
    let candidates = [
        base.clone(),
        format!("{base}.ts"),
        format!("{base}.tsx"),
        format!("{base}.js"),
        format!("{base}.jsx"),
        format!("{base}.json"),
        format!("{base}/index.ts"),
        format!("{base}/index.tsx"),
    ];
    for c in &candidates {
        if files.contains_key(c) {
            return Ok(c.clone());
        }
    }
    Err(format!("Modul lokal tidak ditemukan: {spec} (dari {from})"))
}

const UNSUPPORTED: &[&str] = &[
    "three",
    "@react-three/fiber",
    "@react-three/drei",
    "@remotion/three",
    "@remotion/media-utils",
    "@remotion/skia",
    "@remotion/lottie",
    "@remotion/gif",
];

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
            k.ends_with("src/index.ts")
                || k.ends_with("src/index.tsx")
                || *k == "index.ts"
                || *k == "index.tsx"
        })
        .min_by_key(|k| k.len())
        .cloned()
        .ok_or("src/index.ts tidak ditemukan di ZIP")?;

    let mut order: Vec<String> = Vec::new();
    let mut bodies: HashMap<String, String> = HashMap::new();
    let mut stack = vec![entry.clone()];
    while let Some(path) = stack.pop() {
        if bodies.contains_key(&path) {
            continue;
        }
        let src = files.get(&path).cloned().unwrap_or_default();
        if path.ends_with(".json") {
            bodies.insert(
                path.clone(),
                format!("module.exports.default={};", src.trim()),
            );
            order.push(path);
            continue;
        }
        // Kumpulkan dependensi lokal dulu lewat resolve closure yang
        // mencatat ke stack.
        let deps = std::cell::RefCell::new(Vec::new());
        let resolve = |spec: &str| -> Result<String, String> {
            if spec.starts_with('.') {
                let id = resolve_local(&files, &path, spec)?;
                deps.borrow_mut().push(id.clone());
                Ok(id)
            } else if spec == "remotion" || spec == "react" || spec == "react-dom"
                || spec == "react-dom/client"
            {
                Ok(spec.to_string())
            } else if UNSUPPORTED.iter().any(|u| spec == *u || spec.starts_with(&format!("{u}/"))) {
                Err(format!(
                    "Proyek ini memakai '{spec}' (three.js/WebGL) yang belum didukung render di HP. \
                     Code2Video saat ini hanya mendukung proyek Remotion canvas 2D."
                ))
            } else {
                Err(format!(
                    "Paket '{spec}' belum didukung di HP (hanya remotion, react, dan modul lokal)."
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
    out.push_str(RUNTIME);
    out.push('\n');
    for path in &order {
        out.push_str(&format!(
            "__modules['{}']=function(module,exports,__require){{\n{}\n}};\n",
            json_escape(path),
            bodies[path]
        ));
    }
    out.push_str(&format!("__require('{}');\n", json_escape(&entry)));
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
        assert!(js.contains("h(AbsoluteFill,{style:({background:'#000'})}"), "{js}");
        assert!(js.contains("h('canvas',{ref:(ref),width:(W)},[])"), "{js}");
        assert!(js.contains("h(Audio,{src:(staticFile('a.mp3'))},[])"), "{js}");
    }

    #[test]
    fn jsx_children_and_fragment() {
        let js = transform_code(
            "return (<><div className=\"x\">Halo {name}!</div>{items.map(i=><span key={i}>{i}</span>)}</>);",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("h('__fragment',null,["), "{js}");
        assert!(js.contains("h('div',{className:'x'},['Halo',(name),'!'])"), "{js}");
        assert!(js.contains("h('span',{key:(i)},[(i)])"), "{js}");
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
    fn comparisons_not_jsx() {
        let js = transform_code(
            "if(a<b && c>d){x=a<b?1:2;} const y=arr.filter(v=>v<3);",
            true,
            &HashMap::new(),
        )
        .unwrap();
        assert!(js.contains("a<b"), "{js}");
        assert!(!js.contains("h("), "{js}");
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
    fn three_rejected() {
        let m = manifest(&[
            ("src/index.ts", "import {registerRoot} from 'remotion';import {Root} from './Root';registerRoot(Root);"),
            ("src/Root.tsx", "import {ThreeCanvas} from '@remotion/three';export const Root=()=><ThreeCanvas/>;"),
        ]);
        let js = bundle_project(&m);
        assert!(js.starts_with("ERR:") && js.contains("three"), "{js}");
    }
}
