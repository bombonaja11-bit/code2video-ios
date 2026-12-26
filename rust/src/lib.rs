//! Core logic Code2Video, ditulis dalam Rust.
//!
//! App iOS-nya sendiri adalah shell SwiftUI tipis (UI, WKWebView, dan
//! AVAssetWriter memang hanya ada di sisi Apple), tapi semua logika inti
//! tinggal di sini dan dipanggil Swift lewat C FFI:
//!
//! - contoh bawaan (jedag beat, partikel bintang, lirikcode typing),
//! - matematika rencana render (jumlah frame, waktu frame, bitrate,
//!   validasi parameter),
//! - builder script JS capture per frame (canvas#c + renderFrame +
//!   toDataURL, dengan error terstruktur `ERR:...`).
//!
//! Kontrak memori FFI:
//! - `c2v_example_*` mengembalikan pointer ke string statis ber-NUL;
//!   pemanggil TIDAK boleh membebaskannya, berlaku selamanya.
//! - `c2v_capture_js` mengembalikan pointer ke buffer thread-local;
//!   isinya hanya valid sampai panggilan `c2v_capture_js` berikutnya
//!   di thread yang sama. Swift menyalinnya jadi `String` seketika.

use std::cell::RefCell;
use std::ffi::CString;
use std::os::raw::{c_char, c_double, c_int, c_longlong, c_uint};

// ---------------------------------------------------------------------
// Contoh bawaan
// ---------------------------------------------------------------------

struct Example {
    id: &'static [u8],   // ber-NUL
    name: &'static [u8], // ber-NUL
    html: &'static [u8], // ber-NUL
}

const EXAMPLES: &[Example] = &[
    Example {
        id: b"jedag\0",
        name: b"Jedag Beat\0",
        html: concat!(include_str!("../examples/jedag.html"), "\0").as_bytes(),
    },
    Example {
        id: b"partikel\0",
        name: b"Partikel Bintang\0",
        html: concat!(include_str!("../examples/partikel.html"), "\0").as_bytes(),
    },
    Example {
        id: b"lirikcode\0",
        name: b"Lirikcode Typing\0",
        html: concat!(include_str!("../examples/lirikcode.html"), "\0").as_bytes(),
    },
];

fn example_at(index: c_uint) -> Option<&'static Example> {
    EXAMPLES.get(index as usize)
}

/// Jumlah contoh bawaan.
#[no_mangle]
pub extern "C" fn c2v_example_count() -> c_uint {
    EXAMPLES.len() as c_uint
}

/// ID stabil contoh ke-`index` (mis. "jedag"), atau NULL bila di luar rentang.
#[no_mangle]
pub extern "C" fn c2v_example_id(index: c_uint) -> *const c_char {
    match example_at(index) {
        Some(e) => e.id.as_ptr() as *const c_char,
        None => std::ptr::null(),
    }
}

/// Nama tampilan contoh ke-`index`, atau NULL bila di luar rentang.
#[no_mangle]
pub extern "C" fn c2v_example_name(index: c_uint) -> *const c_char {
    match example_at(index) {
        Some(e) => e.name.as_ptr() as *const c_char,
        None => std::ptr::null(),
    }
}

/// HTML lengkap contoh ke-`index`, atau NULL bila di luar rentang.
#[no_mangle]
pub extern "C" fn c2v_example_html(index: c_uint) -> *const c_char {
    match example_at(index) {
        Some(e) => e.html.as_ptr() as *const c_char,
        None => std::ptr::null(),
    }
}

// ---------------------------------------------------------------------
// Rencana render
// ---------------------------------------------------------------------

/// Kode hasil `c2v_validate`.
pub const C2V_OK: c_int = 0;
pub const C2V_ERR_WIDTH: c_int = 1;
pub const C2V_ERR_HEIGHT: c_int = 2;
pub const C2V_ERR_FPS: c_int = 3;
pub const C2V_ERR_DURATION: c_int = 4;

/// Validasi parameter render. Batas mengikuti kemampuan app:
/// sisi 16..=4096 piksel, fps 1..=120, durasi (0, 600] detik.
#[no_mangle]
pub extern "C" fn c2v_validate(
    width: c_uint,
    height: c_uint,
    fps: c_uint,
    duration_secs: c_double,
) -> c_int {
    if !(16..=4096).contains(&width) {
        return C2V_ERR_WIDTH;
    }
    if !(16..=4096).contains(&height) {
        return C2V_ERR_HEIGHT;
    }
    if !(1..=120).contains(&fps) {
        return C2V_ERR_FPS;
    }
    if !duration_secs.is_finite() || duration_secs <= 0.0 || duration_secs > 600.0 {
        return C2V_ERR_DURATION;
    }
    C2V_OK
}

/// Jumlah frame total: durasi * fps dibulatkan, minimum 1.
#[no_mangle]
pub extern "C" fn c2v_frame_count(duration_secs: c_double, fps: c_uint) -> c_uint {
    if !duration_secs.is_finite() || duration_secs <= 0.0 || fps == 0 {
        return 1;
    }
    let frames = (duration_secs * fps as f64).round();
    if frames < 1.0 {
        1
    } else if frames > u32::MAX as f64 {
        u32::MAX
    } else {
        frames as c_uint
    }
}

/// Waktu (detik) frame ke-`frame` pada `fps` tertentu.
#[no_mangle]
pub extern "C" fn c2v_frame_time(frame: c_uint, fps: c_uint) -> c_double {
    if fps == 0 {
        return 0.0;
    }
    frame as f64 / fps as f64
}

/// Bitrate H.264 (bit/detik): ~12 Mbps di 1080x1920@30, diskalakan
/// menurut jumlah piksel dan akar fps, di-clamp 2..=20 Mbps.
#[no_mangle]
pub extern "C" fn c2v_bitrate(width: c_uint, height: c_uint, fps: c_uint) -> c_longlong {
    let pixels = width as f64 * height as f64;
    let reference = 1080.0 * 1920.0;
    let fps_factor = if fps == 0 {
        1.0
    } else {
        (fps as f64 / 30.0).sqrt()
    };
    let bitrate = pixels / reference * 12_000_000.0 * fps_factor;
    bitrate.clamp(2_000_000.0, 20_000_000.0) as c_longlong
}

// ---------------------------------------------------------------------
// Builder JS capture
// ---------------------------------------------------------------------

thread_local! {
    /// Buffer hasil `c2v_capture_js` terakhir di thread ini.
    static CAPTURE_JS: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// Bangun script JS yang dievaluasi WKWebView untuk satu frame:
/// validasi `canvas#c` + `renderFrame`, paksa ukuran canvas ke resolusi
/// output, panggil `renderFrame(t, frame, fps)`, lalu kembalikan
/// `toDataURL('image/png')`. Kegagalan dikembalikan sebagai string
/// `ERR:no-canvas`, `ERR:no-renderFrame`, atau `ERR:js:<pesan>`.
///
/// Pointer hasil hanya valid sampai panggilan berikutnya di thread
/// yang sama; pemanggil harus menyalinnya segera.
#[no_mangle]
pub extern "C" fn c2v_capture_js(
    width: c_uint,
    height: c_uint,
    t: c_double,
    frame: c_uint,
    fps: c_uint,
) -> *const c_char {
    // t diformat tetap 6 desimal: cukup presisi untuk 120 fps dan
    // tidak pernah menghasilkan notasi eksponensial/NaN di JS.
    let t = if t.is_finite() && t > 0.0 { t } else { 0.0 };
    let js = format!(
        "(function(){{\
var c=document.getElementById('c');\
if(!c)return 'ERR:no-canvas';\
if(typeof renderFrame!=='function')return 'ERR:no-renderFrame';\
if(c.width!=={width}||c.height!=={height}){{c.width={width};c.height={height};}}\
try{{renderFrame({t:.6},{frame},{fps});}}\
catch(e){{return 'ERR:js:'+(e&&e.stack?String(e.stack).split('\\n').slice(0,4).join(' | '):String(e));}}\
return c.toDataURL('image/png');\
}})()"
    );
    CAPTURE_JS.with(|slot| {
        let mut slot = slot.borrow_mut();
        // Script di atas tidak mengandung NUL, jadi unwrap aman; tetap
        // sediakan fallback kosong daripada panic melintasi FFI.
        *slot = CString::new(js).ok();
        match slot.as_ref() {
            Some(s) => s.as_ptr(),
            None => c"".as_ptr(),
        }
    })
}

pub mod bundle;
pub mod mesin;
pub mod zip;

// Jembatan JNI Android (com.xel.code2video.RustBridge); hanya ada
// dengan feature "android", build iOS tidak berubah.
#[cfg(feature = "android")]
pub mod android;

// ---------------------------------------------------------------------
// Proyek ZIP Remotion: parse ZIP + bundle jadi JS
// ---------------------------------------------------------------------

thread_local! {
    static ZIP_JSON: RefCell<Option<CString>> = const { RefCell::new(None) };
    static BUNDLE_JS: RefCell<Option<CString>> = const { RefCell::new(None) };
    static PROJECT_JS: RefCell<Option<CString>> = const { RefCell::new(None) };
}

fn store(slot: &'static std::thread::LocalKey<RefCell<Option<CString>>>, s: String) -> *const c_char {
    slot.with(|cell| {
        let mut cell = cell.borrow_mut();
        *cell = CString::new(s).ok();
        match cell.as_ref() {
            Some(v) => v.as_ptr(),
            None => c"ERR:string tidak valid".as_ptr(),
        }
    })
}

/// Daftar entry ZIP sebagai JSON (lihat zip.rs) atau "ERR:<pesan>".
/// Pointer valid sampai panggilan berikutnya di thread yang sama.
#[no_mangle]
pub extern "C" fn c2v_zip_entries(data: *const u8, len: usize) -> *const c_char {
    if data.is_null() {
        return store(&ZIP_JSON, "ERR:data kosong".into());
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    store(&ZIP_JSON, zip::zip_entries_json(bytes))
}

/// Bundle manifest proyek {"path":"teks"} jadi JS siap WKWebView,
/// atau "ERR:<pesan>" (mis. proyek three.js).
#[no_mangle]
pub extern "C" fn c2v_bundle_project(manifest: *const c_char) -> *const c_char {
    if manifest.is_null() {
        return store(&BUNDLE_JS, "ERR:manifest kosong".into());
    }
    let text = unsafe { std::ffi::CStr::from_ptr(manifest) }.to_string_lossy();
    store(&BUNDLE_JS, bundle::bundle_project(&text))
}

/// JS untuk membaca config komposisi: JSON atau "ERR:...".
#[no_mangle]
pub extern "C" fn c2v_project_config_js() -> *const c_char {
    store(&PROJECT_JS, "window.__getConfig()".into())
}

/// JS capture satu frame proyek: dataURL JPEG (composite) atau "ERR:...".
#[no_mangle]
pub extern "C" fn c2v_project_capture_js(frame: c_uint) -> *const c_char {
    store(&PROJECT_JS, format!("window.__capture({frame})"))
}

/// Shim JS format mesin (video.json + scripts/mesin.js): membungkus
/// siapkan/gambar jadi __getConfig/__capture/__setFrame + sintesis
/// musik/SFX. Pointer statis ber-NUL, jangan dibebaskan.
#[no_mangle]
pub extern "C" fn c2v_mesin_shim_js() -> *const c_char {
    mesin::SHIM_JS.as_ptr() as *const c_char
}

/// Config JSON format mesin dari isi video.json + durasi VO detik
/// (0 bila tidak ada), atau "ERR:<pesan>".
#[no_mangle]
pub extern "C" fn c2v_mesin_config(spec: *const c_char, vo_duration: c_double) -> *const c_char {
    if spec.is_null() {
        return store(&PROJECT_JS, "ERR:video.json kosong".into());
    }
    let text = unsafe { std::ffi::CStr::from_ptr(spec) }.to_string_lossy();
    match mesin::config_json(&text, vo_duration) {
        Ok(cfg) => store(&PROJECT_JS, cfg),
        Err(e) => store(&PROJECT_JS, format!("ERR:{e}")),
    }
}

/// JS preview satu frame proyek (tanpa capture).
#[no_mangle]
pub extern "C" fn c2v_project_preview_js(frame: c_uint) -> *const c_char {
    store(
        &PROJECT_JS,
        format!("(function(){{try{{if(window.__bundleError)return 'ERR:js:'+window.__bundleError;window.__setFrame({frame});return 'OK';}}catch(e){{return 'ERR:js:'+__errText(e);}}}})()"),
    )
}

// ---------------------------------------------------------------------
// Tes
// ---------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    unsafe fn cstr(ptr: *const c_char) -> String {
        assert!(!ptr.is_null());
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    }

    #[test]
    fn examples_complete() {
        assert_eq!(c2v_example_count(), 3);
        let ids: Vec<String> = (0..3).map(|i| unsafe { cstr(c2v_example_id(i)) }).collect();
        assert_eq!(ids, ["jedag", "partikel", "lirikcode"]);
        for i in 0..3 {
            let name = unsafe { cstr(c2v_example_name(i)) };
            assert!(!name.is_empty());
            let html = unsafe { cstr(c2v_example_html(i)) };
            assert!(html.contains("<canvas id=\"c\">"), "contoh {i} tanpa canvas#c");
            assert!(html.contains("function renderFrame"), "contoh {i} tanpa renderFrame");
        }
        assert!(c2v_example_html(3).is_null());
        assert!(c2v_example_name(99).is_null());
    }

    #[test]
    fn frame_math() {
        assert_eq!(c2v_frame_count(5.0, 30), 150);
        assert_eq!(c2v_frame_count(0.01, 30), 1);
        assert_eq!(c2v_frame_count(0.0, 30), 1);
        assert_eq!(c2v_frame_count(10.0, 0), 1);
        assert!((c2v_frame_time(45, 30) - 1.5).abs() < 1e-9);
        assert_eq!(c2v_frame_time(10, 0), 0.0);
    }

    #[test]
    fn bitrate_scaling() {
        assert_eq!(c2v_bitrate(1080, 1920, 30), 12_000_000);
        assert_eq!(c2v_bitrate(720, 1280, 30), 5_333_333);
        assert_eq!(c2v_bitrate(320, 240, 30), 2_000_000); // clamp bawah
        assert_eq!(c2v_bitrate(3840, 2160, 60), 20_000_000); // clamp atas
        assert!(c2v_bitrate(1080, 1920, 60) > c2v_bitrate(1080, 1920, 30));
    }

    #[test]
    fn validate_codes() {
        assert_eq!(c2v_validate(1080, 1920, 30, 5.0), C2V_OK);
        assert_eq!(c2v_validate(0, 1920, 30, 5.0), C2V_ERR_WIDTH);
        assert_eq!(c2v_validate(1080, 9999, 30, 5.0), C2V_ERR_HEIGHT);
        assert_eq!(c2v_validate(1080, 1920, 0, 5.0), C2V_ERR_FPS);
        assert_eq!(c2v_validate(1080, 1920, 30, 0.0), C2V_ERR_DURATION);
        assert_eq!(c2v_validate(1080, 1920, 30, f64::NAN), C2V_ERR_DURATION);
    }

    #[test]
    fn capture_js_shape() {
        let js = unsafe { cstr(c2v_capture_js(1080, 1920, 1.5, 45, 30)) };
        assert!(js.contains("document.getElementById('c')"));
        assert!(js.contains("c.width=1080"));
        assert!(js.contains("c.height=1920"));
        assert!(js.contains("renderFrame(1.500000,45,30)"));
        assert!(js.contains("ERR:no-canvas"));
        assert!(js.contains("ERR:no-renderFrame"));
        assert!(js.contains("toDataURL('image/png')"));
        // t negatif/NaN tidak bocor ke JS.
        let js = unsafe { cstr(c2v_capture_js(720, 1280, f64::NAN, 0, 24)) };
        assert!(js.contains("renderFrame(0.000000,0,24)"));
    }
}
