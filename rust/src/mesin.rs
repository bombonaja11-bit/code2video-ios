//! Dukungan format proyek "mesin" (bukan Remotion):
//! `video.json` + `scripts/mesin.js` (+ `assets/three.min.js`,
//! `assets/font.ttf`, `vo.mp3`).
//!
//! API mesin: `window.siapkan(spec)` lalu `window.gambar(t)`
//! mengembalikan JPEG (dataURL atau base64 polos). Shim di sini
//! membungkusnya jadi kontrak yang sama dengan proyek Remotion
//! (`__getConfig`/`__capture`/`__setFrame`), memuat font, men-decode
//! VO untuk `spec.durasi` + `spec.keras` (energi per frame), dan
//! mensintesis musik gamelan + SFX dari spec (cerminan scripts/audio.py
//! format ini) jadi WAV base64 di `window.__mixWavB64` untuk diambil
//! native dan di-mux menggantikan VO polos. Tanpa loudnorm ffmpeg:
//! hanya normalisasi puncak.

/// Prefix folder proyek mesin dari daftar nama entry ZIP, atau None.
/// Proyek = folder yang mengandung `video.json` DAN `scripts/mesin.js`.
pub fn detect_prefix(names: &[String]) -> Option<String> {
    let mut best: Option<String> = None;
    for name in names {
        if name.contains("__MACOSX") {
            continue;
        }
        if let Some(prefix) = name.strip_suffix("video.json") {
            if prefix.is_empty() || prefix.ends_with('/') {
                let mesin = format!("{prefix}scripts/mesin.js");
                if names.iter().any(|n| n == &mesin)
                    && best.as_ref().map_or(true, |b| prefix.len() < b.len())
                {
                    best = Some(prefix.to_string());
                }
            }
        }
    }
    best
}

/// JSON mini terstruktur: durasi/ukuran/fps hanya dibaca dari path
/// yang dikenal (subtitle[].akhir, sfx[].t, dst), bukan semua kunci
/// "t"/"akhir" bersarang di objek lain (false-positive durasi).
enum Json {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

struct JsonParser {
    chars: Vec<char>,
    pos: usize,
}

impl JsonParser {
    fn ws(&mut self) {
        while self.pos < self.chars.len() && self.chars[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }
    fn value(&mut self) -> Option<Json> {
        self.ws();
        match self.chars.get(self.pos)? {
            '{' => {
                self.pos += 1;
                let mut obj = Vec::new();
                loop {
                    self.ws();
                    if self.chars.get(self.pos) == Some(&'}') {
                        self.pos += 1;
                        break;
                    }
                    let key = match self.value()? {
                        Json::Str(s) => s,
                        _ => return None,
                    };
                    self.ws();
                    if self.chars.get(self.pos) != Some(&':') {
                        return None;
                    }
                    self.pos += 1;
                    let val = self.value()?;
                    obj.push((key, val));
                    self.ws();
                    if self.chars.get(self.pos) == Some(&',') {
                        self.pos += 1;
                    }
                }
                Some(Json::Obj(obj))
            }
            '[' => {
                self.pos += 1;
                let mut arr = Vec::new();
                loop {
                    self.ws();
                    if self.chars.get(self.pos) == Some(&']') {
                        self.pos += 1;
                        break;
                    }
                    arr.push(self.value()?);
                    self.ws();
                    if self.chars.get(self.pos) == Some(&',') {
                        self.pos += 1;
                    }
                }
                Some(Json::Arr(arr))
            }
            '"' => {
                self.pos += 1;
                let mut out = String::new();
                while let Some(&c) = self.chars.get(self.pos) {
                    self.pos += 1;
                    match c {
                        '"' => return Some(Json::Str(out)),
                        '\\' => {
                            let e = *self.chars.get(self.pos)?;
                            self.pos += 1;
                            match e {
                                'n' => out.push('\n'),
                                't' => out.push('\t'),
                                'r' => out.push('\r'),
                                'b' => out.push('\u{0008}'),
                                'f' => out.push('\u{000c}'),
                                'u' => {
                                    let hex: String = self.chars
                                        .iter().skip(self.pos).take(4).collect();
                                    self.pos += 4;
                                    let code = u32::from_str_radix(&hex, 16)
                                        .unwrap_or(0xfffd);
                                    out.push(char::from_u32(code)
                                        .unwrap_or('\u{fffd}'));
                                }
                                other => out.push(other),
                            }
                        }
                        _ => out.push(c),
                    }
                }
                None
            }
            't' | 'f' | 'n' => {
                let is_null = self.chars[self.pos] == 'n';
                while self.pos < self.chars.len()
                    && self.chars[self.pos].is_alphabetic()
                {
                    self.pos += 1;
                }
                Some(if is_null { Json::Null } else { Json::Bool })
            }
            _ => {
                let start = self.pos;
                while self.pos < self.chars.len()
                    && (self.chars[self.pos].is_ascii_digit()
                        || matches!(self.chars[self.pos], '-' | '+' | '.' | 'e' | 'E'))
                {
                    self.pos += 1;
                }
                if start == self.pos {
                    return None;
                }
                let text: String = self.chars[start..self.pos].iter().collect();
                text.parse::<f64>().ok().map(Json::Num)
            }
        }
    }
}

fn parse_spec(spec: &str) -> Option<Json> {
    JsonParser { chars: spec.chars().collect(), pos: 0 }.value()
}

fn json_get<'a>(v: &'a Json, key: &str) -> Option<&'a Json> {
    match v {
        Json::Obj(pairs) => pairs.iter().rev()
            .find(|(k, _)| k == key).map(|(_, val)| val),
        _ => None,
    }
}

fn json_num(v: &Json, key: &str) -> Option<f64> {
    match json_get(v, key) {
        Some(Json::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

/// Ukuran [lebar, tinggi] dari `"ukuran": [w, h]` tingkat atas.
pub fn ukuran(spec: &str) -> Option<(u32, u32)> {
    let root = parse_spec(spec)?;
    match json_get(&root, "ukuran") {
        Some(Json::Arr(items)) if items.len() >= 2 => {
            let num = |v: &Json| match v {
                Json::Num(n) => Some(n.round() as u32),
                _ => None,
            };
            let (w, h) = (num(&items[0])?, num(&items[1])?);
            if (16..=4096).contains(&w) && (16..=4096).contains(&h) {
                Some((w, h))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Akhir timeline menurut spec (detik), hanya dari path dikenal:
/// durasi eksplisit, subtitle terakhir, penutup (+0,4 dtk tampil),
/// hook, sfx terakhir (+1), adegan terakhir.
pub fn spec_end(spec: &str) -> f64 {
    let Some(root) = parse_spec(spec) else { return 0.0 };
    let mut end = 0.0f64;
    if let Some(d) = json_num(&root, "durasi") {
        end = end.max(d);
    }
    if let Some(Json::Arr(items)) = json_get(&root, "subtitle") {
        for item in items {
            if let Some(v) = json_num(item, "akhir") {
                end = end.max(v);
            }
            if let Some(v) = json_num(item, "mulai") {
                end = end.max(v);
            }
        }
    }
    if let Some(penutup) = json_get(&root, "penutup") {
        if let Some(v) = json_num(penutup, "mulai") {
            end = end.max(v + 0.4);
        }
    }
    if let Some(hook) = json_get(&root, "hook") {
        if let Some(v) = json_num(hook, "sampai") {
            end = end.max(v);
        }
    }
    if let Some(Json::Arr(items)) = json_get(&root, "sfx") {
        for item in items {
            if let Some(v) = json_num(item, "t") {
                end = end.max(v + 1.0);
            }
        }
    }
    if let Some(Json::Arr(items)) = json_get(&root, "adegan") {
        for item in items {
            if let Some(v) = json_num(item, "mulai") {
                end = end.max(v);
            }
            if let Some(v) = json_num(item, "akhir") {
                end = end.max(v);
            }
            if let Some(v) = json_num(item, "sampai") {
                end = end.max(v);
            }
        }
    }
    end
}

/// Config komposisi JSON dari spec + durasi VO (0 bila tidak ada),
/// atau pesan error. fps dari `"fps"` spec, default 30.
pub fn config_json(spec: &str, vo_duration: f64) -> Result<String, String> {
    let (w, h) = ukuran(spec)
        .ok_or("video.json: \"ukuran\": [lebar, tinggi] tidak valid (16..4096)")?;
    let fps = parse_spec(spec)
        .and_then(|root| json_num(&root, "fps"))
        .map(|v| v.round() as u32)
        .filter(|f| (1..=120).contains(f))
        .unwrap_or(30);
    let durasi = spec_end(spec).max(if vo_duration.is_finite() {
        vo_duration
    } else {
        0.0
    });
    if durasi <= 0.0 {
        return Err(
            "video.json: durasi tidak terbaca (subtitle/penutup kosong dan tidak ada vo.mp3)"
                .into(),
        );
    }
    let frames = (durasi * fps as f64).ceil() as u64;
    Ok(format!(
        "{{\"id\":\"Mesin\",\"width\":{w},\"height\":{h},\"fps\":{fps},\"durationInFrames\":{frames}}}"
    ))
}

/// Shim JS format mesin. Native menyisipkan sebelum shim ini:
/// `window.__mesinSpec`, `window.__mesinVoB64` (atau null),
/// `window.__mesinFontB64` (atau null), lalu three.min.js + mesin.js.
pub const SHIM_JS: &str = concat!(r#"
(function(){
window.__c2vReady=false;window.__mixWavB64=null;
var spec=window.__mesinSpec||{};
// Tanpa assets/three.min.js, vendor app memasang window.__THREE;
// mesin.js memakai global THREE.
if(window.__THREE&&!window.THREE)window.THREE=window.__THREE;
if(window.THREE&&!window.__THREE)window.__THREE=window.THREE;
var fps=spec.fps||30;
var W=(spec.ukuran||[720,1280])[0],H=(spec.ukuran||[720,1280])[1];
function specEnd(){var e=spec.durasi||0;(spec.subtitle||[]).forEach(function(s){e=Math.max(e,s.akhir||0,s.mulai||0)});
 if(spec.penutup)e=Math.max(e,(spec.penutup.mulai||0)+.4);
 if(spec.hook)e=Math.max(e,spec.hook.sampai||0);
 (spec.sfx||[]).forEach(function(s){e=Math.max(e,(s.t||0)+1)});
 (spec.adegan||[]).forEach(function(a){e=Math.max(e,a.mulai||0,a.akhir||0,a.sampai||0)});return e}
var durasi=specEnd();
window.__getConfig=function(){
 if(window.__bundleError)return 'ERR:js:'+window.__bundleError;
 if(!(durasi>0))return 'ERR:video.json: durasi tidak terbaca (subtitle/penutup kosong dan tidak ada vo.mp3)';
 return JSON.stringify({id:'Mesin',width:W,height:H,fps:fps,
  durationInFrames:Math.max(1,Math.ceil(durasi*fps))})};
function errText(e){return String(e&&e.stack?String(e.stack).split('\n').slice(0,4).join(' | '):e)}
function frameAt(t){var r=window.gambar(t);
 if(typeof r!=='string'||!r)throw new Error('gambar(t) tidak mengembalikan JPEG');
 return r.indexOf('data:')===0?r:'data:image/jpeg;base64,'+r}
window.__capture=function(f){try{
 if(!window.__c2vReady)return 'ERR:mesin belum siap';
 return frameAt(f/fps)}catch(e){return 'ERR:js:'+errText(e)}};
window.__setFrame=function(f){if(!window.__c2vReady)return;
 try{var img=document.getElementById('__mesinPreview');
  if(!img){img=document.createElement('img');img.id='__mesinPreview';
   img.style.cssText='position:absolute;inset:0;width:100%;height:100%;object-fit:contain;background:#000;z-index:9';
   document.body.appendChild(img)}
  img.src=frameAt(f/fps)}catch(e){window.__lastFrameError=errText(e)}};
function b64buf(b64){var bin=atob(b64),buf=new ArrayBuffer(bin.length),u=new Uint8Array(buf);
 for(var i=0;i<bin.length;i++)u[i]=bin.charCodeAt(i);return buf}
// ---- Sintesis musik + SFX (cerminan scripts/audio.py format ini) ----
var SR=44100,nadaCache={};
function nada(f,d,decay,parsial){
 parsial=parsial||[[1,1],[2.76,.35],[5.4,.12]];
 var key=f+'/'+d+'/'+decay+'/'+parsial.length;
 if(nadaCache[key])return nadaCache[key];
 var n=Math.floor(d*SR),y=new Float32Array(n);
 for(var i=0;i<parsial.length;i++){var r=parsial[i][0],a=parsial[i][1],dec=decay*(1+i*.8);
  for(var j=0;j<n;j++){var t=j/SR;y[j]+=a*Math.sin(2*Math.PI*f*r*t)*Math.exp(-t*dec)}}
 for(var k=0;k<Math.min(200,n);k++)y[k]*=k/200;
 nadaCache[key]=y;return y}
function tempel(buf,y,t,g){var i=Math.floor(t*SR);if(i<0||i>=buf.length)return;
 var n=Math.min(y.length,buf.length-i);
 for(var j=0;j<n;j++)buf[i+j]+=y[j]*g}
var seed=1;function acak(){seed=(seed*1103515245+12345)%2147483648;return seed/2147483648*2-1}
function sfxBuf(jenis){
 if(jenis==='gong')return nada(82,4,.9,[[1,1],[1.49,.6],[2.02,.4],[2.74,.25]]);
 if(jenis==='tok')return nada(420,.25,22);
 if(jenis==='ting')return nada(1568,1.2,4);
 if(jenis==='dentum')return nada(48,1.5,3,[[1,1],[2,.3]]);
 if(jenis==='desis'){var n=Math.floor(.6*SR),y=new Float32Array(n);
  for(var i=0;i<n;i++){var s=Math.sin(Math.PI*i/n);y[i]=acak()*s*s*.35}return y}
 if(jenis==='langkah'){var m=Math.floor(.12*SR),z=new Float32Array(m),acc=0;
  for(var q=0;q<m;q++){acc+=(acak()-acc)/15;z[q]=acc*3*Math.exp(-q/(SR*.025))}return z}
 return null}
function rms(a){var s=0,c=0;for(var i=0;i<a.length;i++){var v=a[i];
 if(Math.abs(v)>1e-3){s+=v*v;c++}}return c?Math.sqrt(s/c):1}
function buatMix(vo){
 var N=Math.max(vo.length,Math.ceil(durasi*SR));
 var v=new Float32Array(N);v.set(vo.subarray(0,Math.min(vo.length,N)));
 var musik=new Float32Array(N),efek=new Float32Array(N);
 var gaya=spec.musik||'gamelan';
 if(gaya!=='tanpa'){
  var skala=[293.7,311.1,349.2,440.0,466.2],pola=[0,2,1,3,2,4,3,1];
  var ketuk=gaya==='gamelan'?.42:.7;
  for(var k=0,t=0;t<N/SR;k++,t+=ketuk){
   tempel(musik,nada(skala[pola[k%8]],1.6,3.2),t,.5);
   if(k%8===0)tempel(musik,nada(73.4,3.5,1.0),t,.8)}
  var g=rms(v)/rms(musik)*Math.pow(10,(spec.musik_db!=null?spec.musik_db:-19)/20);
  // Ducking: musik turun saat VO aktif (jendela 0,25 dtk, prefix sum).
  var w=Math.floor(.25*SR),pre=new Float64Array(N+1);
  for(var i=0;i<N;i++)pre[i+1]=pre[i]+(Math.abs(v[i])>.02?1:0);
  var fade=Math.min(Math.floor(.8*SR),N);
  for(var j=0;j<N;j++){
   var a=Math.max(0,j-(w>>1)),b=Math.min(N,j+(w>>1));
   var aktif=(pre[b]-pre[a])/Math.max(1,b-a);
   var duck=1-.45*Math.min(1,aktif*2);
   var tail=j>=N-fade?(N-j)/fade:1;
   musik[j]*=g*duck*tail}}
 (spec.sfx||[]).forEach(function(s){var b=sfxBuf(s.jenis);
  if(b)tempel(efek,b,s.t||0,s.kuat!=null?s.kuat:.5)});
 var puncak=0;for(var p=0;p<N;p++)puncak=Math.max(puncak,Math.abs(v[p]));
 var eg=Math.max(puncak,.3)*.6,mix=new Float32Array(N),mp=0;
 for(var q=0;q<N;q++){mix[q]=v[q]+musik[q]+efek[q]*eg;mp=Math.max(mp,Math.abs(mix[q]))}
 if(mp>1)for(var r=0;r<N;r++)mix[r]/=mp;
 // WAV 16-bit mono -> base64 per potong.
 var bytes=new Uint8Array(44+N*2),dv=new DataView(bytes.buffer);
 function tulisStr(o,s){for(var i=0;i<s.length;i++)bytes[o+i]=s.charCodeAt(i)}
 tulisStr(0,'RIFF');dv.setUint32(4,36+N*2,true);tulisStr(8,'WAVEfmt ');
 dv.setUint32(16,16,true);dv.setUint16(20,1,true);dv.setUint16(22,1,true);
 dv.setUint32(24,SR,true);dv.setUint32(28,SR*2,true);dv.setUint16(32,2,true);
 dv.setUint16(34,16,true);tulisStr(36,'data');dv.setUint32(40,N*2,true);
 for(var s2=0;s2<N;s2++)dv.setInt16(44+s2*2,
  Math.max(-32768,Math.min(32767,Math.round(mix[s2]*32767))),true);
 var out='';
 for(var c=0;c<bytes.length;c+=32766) // kelipatan 3: btoa per potong tanpa padding tengah
  out+=btoa(String.fromCharCode.apply(null,bytes.subarray(c,c+32766)));
 return out}
function energi(vo){
 var per=Math.floor(SR/fps),n=Math.ceil(durasi*fps),out=[],maks=0;
 for(var i=0;i<n;i++){var s=0,c=0;
  for(var j=i*per;j<Math.min(vo.length,(i+1)*per);j++){s+=vo[j]*vo[j];c++}
  var e=c?Math.sqrt(s/c):0;out.push(e);if(e>maks)maks=e}
 if(maks>0)out=out.map(function(e){return Math.round(e/maks*1000)/1000});
 return out}
(async function(){
 try{
  if(window.__mesinFontB64&&window.FontFace){
   try{var ff=new FontFace(spec.font||'Cerita',b64buf(window.__mesinFontB64));
    await Promise.race([ff.load(),new Promise(function(r){setTimeout(r,3000)})]);
    document.fonts.add(ff)}catch(e){}}
  var vo=new Float32Array(0);
  if(window.__mesinVoB64){
   var ctx=new (window.OfflineAudioContext||window.webkitOfflineAudioContext)(1,1,SR);
   var buf=await ctx.decodeAudioData(b64buf(window.__mesinVoB64));
   vo=buf.getChannelData(0);
   durasi=Math.max(durasi,buf.duration)}
  if(!(durasi>0))throw new Error('video.json: durasi tidak terbaca (subtitle/penutup kosong dan tidak ada vo.mp3)');
  spec.durasi=durasi;spec.keras=energi(vo);
  if(typeof window.siapkan!=='function')
   throw new Error('scripts/mesin.js tidak mendefinisikan window.siapkan(spec)');
  // siapkan() bisa async dan memuat FontFace url(font.ttf) relatif:
  // di halaman app (about:blank) URL itu gagal, promise reject, dan
  // renderer tidak pernah dibuat -> preview hitam. Alihkan FontFace
  // url(...) ke font tertanam, lalu TUNGGU siapkan selesai.
  if(window.__mesinFontB64&&window.FontFace&&!window.__c2vFontPatched){
   window.__c2vFontPatched=true;var OrigFF=window.FontFace,fontBuf=b64buf(window.__mesinFontB64);
   window.FontFace=function(family,source,desc){
    if(typeof source==='string'&&/url\(/.test(source)&&source.indexOf('data:')<0)
     return new OrigFF(family,fontBuf,desc);
    return new OrigFF(family,source,desc)};
   window.FontFace.prototype=OrigFF.prototype}
  await Promise.race([Promise.resolve(window.siapkan(spec)),
   new Promise(function(_,rej){setTimeout(function(){
    rej(new Error('siapkan(spec) tidak selesai dalam 20 detik'))},20000)})]);
  try{window.__mixWavB64=buatMix(vo)}catch(e){window.__mixWavB64=null}
 }catch(e){window.__bundleError=errText(e)}
 window.__c2vReady=true;
})();
})();
"#, "\0");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_mesin_root_and_nested() {
        let root: Vec<String> = ["video.json", "scripts/mesin.js", "vo.mp3"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(detect_prefix(&root).as_deref(), Some(""));
        let nested: Vec<String> = [
            "POV/video.json", "POV/scripts/mesin.js", "POV/assets/three.min.js",
        ].iter().map(|s| s.to_string()).collect();
        assert_eq!(detect_prefix(&nested).as_deref(), Some("POV/"));
        // video.json tanpa mesin.js bukan format mesin.
        let no: Vec<String> = ["video.json", "src/index.ts"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(detect_prefix(&no), None);
        // mesin.js di folder lain tidak dihitung.
        let split: Vec<String> = ["a/video.json", "b/scripts/mesin.js"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(detect_prefix(&split), None);
    }

    #[test]
    fn config_from_sample_spec() {
        // Nilai contoh POV_Lantai12_Part1: 720x1280, subtitle akhir
        // 50.0, penutup mulai 49.6, vo 50.364 dtk -> ceil(50.364*30).
        let spec = r#"{"ukuran":[720,1280],"musik":"pelan",
            "hook":{"sampai":3},
            "adegan":[{"mulai":0},{"mulai":45.08}],
            "subtitle":[{"mulai":0,"akhir":1.45},{"mulai":48,"akhir":50.0}],
            "sfx":[{"t":45.08,"jenis":"dentum"}],
            "penutup":{"mulai":49.6}}"#;
        assert_eq!(ukuran(spec), Some((720, 1280)));
        assert!((spec_end(spec) - 50.0).abs() < 1e-9); // subtitle akhir
        let cfg = config_json(spec, 50.364).unwrap();
        assert!(cfg.contains("\"width\":720"), "{cfg}");
        assert!(cfg.contains("\"height\":1280"), "{cfg}");
        assert!(cfg.contains("\"fps\":30"), "{cfg}");
        // durasi = max(spec_end 50.0, vo 50.364) -> ceil(1511) frame.
        assert!(cfg.contains("\"durationInFrames\":1511"), "{cfg}");
        assert!(config_json("{}", 0.0).is_err());
        assert!(config_json(r#"{"ukuran":[720,1280]}"#, 0.0).is_err());
    }

    #[test]
    fn shim_contract() {
        for needle in [
            "__getConfig", "__capture", "__setFrame", "__c2vReady",
            "siapkan", "gambar", "__mixWavB64", "spec.durasi", "spec.keras",
            "window.THREE=window.__THREE", "durasi tidak terbaca",
        ] {
            assert!(SHIM_JS.contains(needle), "shim tanpa {needle}");
        }
    }
    #[test]
    fn nested_keys_not_duration_false_positive() {
        // Kunci t/akhir/mulai/sampai bersarang di objek lain bukan
        // timeline: durasi hanya dari path yang dikenal.
        let spec = r#"{"ukuran":[720,1280],"fps":24,
            "kamera":{"t":999,"akhir":888},
            "adegan":[{"mulai":0,"objek":[{"t":777,"akhir":666}]}],
            "subtitle":[{"mulai":0,"akhir":5,"kata":[{"akhir":555}]}],
            "sfx":[{"t":4,"jenis":"tok"}],
            "penutup":{"mulai":4.6}}"#;
        assert!((spec_end(spec) - 5.0).abs() < 1e-9, "{}", spec_end(spec));
        let cfg = config_json(spec, 0.0).unwrap();
        assert!(cfg.contains("\"fps\":24"), "{cfg}");
        assert!(cfg.contains("\"durationInFrames\":120"), "{cfg}");
        // fps bersarang tidak mengalahkan fps tingkat atas / default.
        let spec2 = r#"{"ukuran":[720,1280],"kamera":{"fps":120},
            "subtitle":[{"mulai":0,"akhir":2}]}"#;
        let cfg2 = config_json(spec2, 0.0).unwrap();
        assert!(cfg2.contains("\"fps\":30"), "{cfg2}");
        // durasi eksplisit tingkat atas dihormati.
        let spec3 = r#"{"ukuran":[720,1280],"durasi":7.5}"#;
        assert!((spec_end(spec3) - 7.5).abs() < 1e-9);
        // Tanpa timeline & tanpa VO: error jelas, bukan default 10 dtk.
        assert!(config_json(r#"{"ukuran":[720,1280]}"#, 0.0).is_err());
        assert!(!SHIM_JS.contains("specEnd()||10"), "default 10dtk diam-diam");
    }

}
