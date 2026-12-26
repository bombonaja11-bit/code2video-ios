//! Jembatan JNI Android untuk core Code2Video.
//!
//! Hanya dikompilasi dengan feature `android` (lihat Cargo.toml);
//! build iOS tidak menarik crate `jni` sama sekali.
//!
//! Kontrak dengan Kotlin (`com.xel.code2video.RustBridge`):
//! - Semua string melintasi JNI sebagai `ByteArray` UTF-8, BUKAN
//!   `jstring`: `NewStringUTF` memakai modified UTF-8 yang merusak
//!   emoji/karakter di luar BMP pada JS bundle dan HTML contoh.
//! - Fungsi yang di sisi C mengembalikan `"ERR:<pesan>"` tetap
//!   mengembalikan byte `ERR:...` yang sama di sini. Kegagalan JNI
//!   (argumen null, array tidak terbaca) juga diubah jadi byte
//!   `ERR:...`, bukan panic — profile release memakai
//!   `panic = "abort"`, jadi panic di sini akan membunuh proses.
//! - Satu-satunya pengecualian: bila alokasi `ByteArray` hasil
//!   sendiri gagal (OOM), fungsi mengembalikan null dengan exception
//!   `OutOfMemoryError` yang masih pending, sehingga exception itu
//!   yang terlempar ke Kotlin.
//! - Pointer hasil `c2v_*` hanya valid sampai panggilan berikutnya
//!   di thread yang sama (buffer thread-local, lihat lib.rs), jadi
//!   byte-nya disalin seketika sebelum fungsi JNI lain dipanggil.

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_uint};

use jni::objects::{JByteArray, JClass};
use jni::sys::{jbyteArray, jdouble, jint, jlong};
use jni::JNIEnv;

/// Salin byte Rust ke `ByteArray` Java baru.
///
/// Mengembalikan null hanya bila alokasi gagal; dalam kasus itu
/// exception JVM (OOM) masih pending dan akan terlempar ke Kotlin.
fn to_jbyte_array(env: &mut JNIEnv, bytes: &[u8]) -> jbyteArray {
    match env.byte_array_from_slice(bytes) {
        Ok(array) => array.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Salin string C hasil `c2v_*` ke `ByteArray` Java.
///
/// Penyalinan dilakukan seketika karena pointer-nya menunjuk buffer
/// thread-local yang ditimpa panggilan `c2v_*` berikutnya. Bila
/// pointer null, `null_bytes` yang dikembalikan (kosong untuk contoh
/// di luar rentang, `ERR:...` untuk fungsi lain).
fn cstr_to_jbyte_array(env: &mut JNIEnv, ptr: *const c_char, null_bytes: &[u8]) -> jbyteArray {
    if ptr.is_null() {
        return to_jbyte_array(env, null_bytes);
    }
    // SAFETY: semua `c2v_*` mengembalikan string ber-NUL yang valid
    // (statis atau thread-local) selama belum ada panggilan berikutnya
    // di thread ini; byte-nya langsung disalin ke Vec di bawah.
    let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes().to_vec();
    to_jbyte_array(env, &bytes)
}

/// Baca `ByteArray` argumen jadi byte Rust.
///
/// Argumen null / tidak terbaca menghasilkan byte `ERR:...` (sebagai
/// `Err`), dan exception JVM yang mungkin pending dibersihkan dulu
/// supaya pembuatan array hasil tidak melanggar aturan JNI.
fn read_input(
    env: &mut JNIEnv,
    data: &JByteArray,
    err_message: &[u8],
) -> Result<Vec<u8>, jbyteArray> {
    match env.convert_byte_array(data) {
        Ok(bytes) => Ok(bytes),
        Err(_) => {
            let _ = env.exception_clear();
            Err(to_jbyte_array(env, err_message))
        }
    }
}

/// `jint` dari Kotlin ke `c_uint` parameter `c2v_*`; nilai negatif
/// di-clamp ke 0 (yang kemudian ditolak validasi `c2v_*` sendiri,
/// mis. `c2v_validate` mengembalikan kode error lebar/tinggi/fps).
fn u32_of(value: jint) -> c_uint {
    value.max(0) as c_uint
}

// ---------------------------------------------------------------------
// Proyek ZIP Remotion
// ---------------------------------------------------------------------

/// Daftar entry ZIP sebagai JSON, atau `ERR:<pesan>`.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeZipEntries<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    data: JByteArray<'local>,
) -> jbyteArray {
    let bytes = match read_input(&mut env, &data, b"ERR:data ZIP tidak terbaca") {
        Ok(bytes) => bytes,
        Err(err_array) => return err_array,
    };
    // Vec kosong pun as_ptr()-nya non-null; c2v_zip_entries menangani
    // len 0 sebagai ZIP tidak valid dan mengembalikan ERR.
    let ptr = crate::c2v_zip_entries(bytes.as_ptr(), bytes.len());
    cstr_to_jbyte_array(&mut env, ptr, b"ERR:hasil ZIP kosong")
}

/// Bundle manifest proyek `{"path":"teks"}` (UTF-8) jadi JS, atau
/// `ERR:<pesan>`.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeBundleProject<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    manifest: JByteArray<'local>,
) -> jbyteArray {
    let bytes = match read_input(&mut env, &manifest, b"ERR:manifest tidak terbaca") {
        Ok(bytes) => bytes,
        Err(err_array) => return err_array,
    };
    // c2v_bundle_project menerima C string; manifest JSON tidak boleh
    // mengandung NUL di tengah. UTF-8 tidak valid ditangani lossy di
    // sisi c2v_*, sama seperti jalur iOS.
    let manifest_c = match CString::new(bytes) {
        Ok(text) => text,
        Err(_) => return to_jbyte_array(&mut env, b"ERR:manifest mengandung NUL"),
    };
    let ptr = crate::c2v_bundle_project(manifest_c.as_ptr());
    cstr_to_jbyte_array(&mut env, ptr, b"ERR:hasil bundle kosong")
}

/// JS untuk membaca config komposisi proyek.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeProjectConfigJs<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jbyteArray {
    let ptr = crate::c2v_project_config_js();
    cstr_to_jbyte_array(&mut env, ptr, b"ERR:hasil config kosong")
}

/// JS capture satu frame proyek.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeProjectCaptureJs<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    frame: jint,
) -> jbyteArray {
    let ptr = crate::c2v_project_capture_js(u32_of(frame));
    cstr_to_jbyte_array(&mut env, ptr, b"ERR:hasil capture kosong")
}

/// Shim JS format mesin (video.json + scripts/mesin.js).
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeMesinShimJs<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jbyteArray {
    let ptr = crate::c2v_mesin_shim_js();
    cstr_to_jbyte_array(&mut env, ptr, b"ERR:shim mesin kosong")
}

/// Config JSON format mesin dari video.json + durasi VO, atau ERR.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeMesinConfig<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    spec: JByteArray<'local>,
    vo_duration: jdouble,
) -> jbyteArray {
    let bytes = match read_input(&mut env, &spec, b"ERR:video.json tidak terbaca") {
        Ok(bytes) => bytes,
        Err(err_array) => return err_array,
    };
    let spec_c = match CString::new(bytes) {
        Ok(text) => text,
        Err(_) => return to_jbyte_array(&mut env, b"ERR:video.json mengandung NUL"),
    };
    let ptr = crate::c2v_mesin_config(spec_c.as_ptr(), vo_duration);
    cstr_to_jbyte_array(&mut env, ptr, b"ERR:config mesin kosong")
}

/// JS preview satu frame proyek (tanpa capture).
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeProjectPreviewJs<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    frame: jint,
) -> jbyteArray {
    let ptr = crate::c2v_project_preview_js(u32_of(frame));
    cstr_to_jbyte_array(&mut env, ptr, b"ERR:hasil preview kosong")
}

// ---------------------------------------------------------------------
// Builder JS capture (contoh bawaan)
// ---------------------------------------------------------------------

/// Script JS capture satu frame canvas contoh bawaan.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeCaptureJs<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    width: jint,
    height: jint,
    t: jdouble,
    frame: jint,
    fps: jint,
) -> jbyteArray {
    let ptr = crate::c2v_capture_js(u32_of(width), u32_of(height), t, u32_of(frame), u32_of(fps));
    cstr_to_jbyte_array(&mut env, ptr, b"ERR:hasil capture kosong")
}

// ---------------------------------------------------------------------
// Contoh bawaan
// ---------------------------------------------------------------------

/// Jumlah contoh bawaan.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeExampleCount<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    crate::c2v_example_count().min(jint::MAX as c_uint) as jint
}

/// ID stabil contoh ke-`index`; array kosong bila di luar rentang.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeExampleId<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    index: jint,
) -> jbyteArray {
    if index < 0 {
        return to_jbyte_array(&mut env, b"");
    }
    let ptr = crate::c2v_example_id(u32_of(index));
    cstr_to_jbyte_array(&mut env, ptr, b"")
}

/// Nama tampilan contoh ke-`index`; array kosong bila di luar rentang.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeExampleName<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    index: jint,
) -> jbyteArray {
    if index < 0 {
        return to_jbyte_array(&mut env, b"");
    }
    let ptr = crate::c2v_example_name(u32_of(index));
    cstr_to_jbyte_array(&mut env, ptr, b"")
}

/// HTML lengkap contoh ke-`index`; array kosong bila di luar rentang.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeExampleHtml<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    index: jint,
) -> jbyteArray {
    if index < 0 {
        return to_jbyte_array(&mut env, b"");
    }
    let ptr = crate::c2v_example_html(u32_of(index));
    cstr_to_jbyte_array(&mut env, ptr, b"")
}

// ---------------------------------------------------------------------
// Rencana render
// ---------------------------------------------------------------------

/// Bitrate H.264 (bit/detik) untuk resolusi dan fps tertentu.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeBitrate<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    width: jint,
    height: jint,
    fps: jint,
) -> jlong {
    crate::c2v_bitrate(u32_of(width), u32_of(height), u32_of(fps))
}

/// Jumlah frame total untuk durasi (detik) dan fps tertentu.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeFrameCount<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    duration: jdouble,
    fps: jint,
) -> jint {
    crate::c2v_frame_count(duration, u32_of(fps)).min(jint::MAX as c_uint) as jint
}

/// Validasi parameter render; 0 = OK, selain itu kode `C2V_ERR_*`.
#[no_mangle]
pub extern "system" fn Java_com_xel_code2video_RustBridge_nativeValidate<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    width: jint,
    height: jint,
    fps: jint,
    duration: jdouble,
) -> jint {
    crate::c2v_validate(u32_of(width), u32_of(height), u32_of(fps), duration)
}
