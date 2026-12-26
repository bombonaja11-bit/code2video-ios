// code2video.h — antarmuka C ke core Rust Code2Video (rust/src/lib.rs).
//
// Kontrak memori:
// - c2v_example_* : pointer string statis ber-NUL, jangan dibebaskan.
// - c2v_capture_js: pointer buffer thread-local, hanya valid sampai
//   panggilan c2v_capture_js berikutnya di thread yang sama; salin segera.

#ifndef CODE2VIDEO_H
#define CODE2VIDEO_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

// Contoh bawaan (jedag beat, partikel bintang, lirikcode typing).
uint32_t c2v_example_count(void);
const char *c2v_example_id(uint32_t index);    // NULL bila di luar rentang
const char *c2v_example_name(uint32_t index);  // NULL bila di luar rentang
const char *c2v_example_html(uint32_t index);  // NULL bila di luar rentang

// Kode hasil c2v_validate.
enum {
    C2V_OK = 0,
    C2V_ERR_WIDTH = 1,
    C2V_ERR_HEIGHT = 2,
    C2V_ERR_FPS = 3,
    C2V_ERR_DURATION = 4
};

// Rencana render.
int32_t c2v_validate(uint32_t width, uint32_t height, uint32_t fps,
                     double duration_secs);
uint32_t c2v_frame_count(double duration_secs, uint32_t fps);
double c2v_frame_time(uint32_t frame, uint32_t fps);
int64_t c2v_bitrate(uint32_t width, uint32_t height, uint32_t fps);

// Script JS capture satu frame (canvas#c + renderFrame + toDataURL,
// error sebagai "ERR:no-canvas" / "ERR:no-renderFrame" / "ERR:js:<pesan>").
const char *c2v_capture_js(uint32_t width, uint32_t height, double t,
                           uint32_t frame, uint32_t fps);

// Proyek ZIP Remotion (canvas 2D). Semua pointer valid sampai panggilan
// fungsi yang sama berikutnya di thread yang sama; salin segera.
// c2v_zip_entries: JSON array entry atau "ERR:<pesan>".
const char *c2v_zip_entries(const uint8_t *data, size_t len);
// c2v_bundle_project: manifest JSON {"path":"teks"} -> JS bundle
// siap WKWebView, atau "ERR:<pesan>" (mis. proyek three.js/WebGL).
const char *c2v_bundle_project(const char *manifest_json);
const char *c2v_project_config_js(void);            // __getConfig()
const char *c2v_project_capture_js(uint32_t frame); // __capture(frame)
const char *c2v_project_preview_js(uint32_t frame); // __setFrame(frame)

// Format mesin (video.json + scripts/mesin.js, bukan Remotion).
const char *c2v_mesin_shim_js(void); // shim statis, jangan dibebaskan
const char *c2v_mesin_config(const char *spec_json, double vo_duration);

#ifdef __cplusplus
}
#endif

#endif // CODE2VIDEO_H
