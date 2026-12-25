//! CLI kecil untuk tes lokal: baca manifest JSON dari file argumen,
//! cetak JS bundle (atau ERR:...) ke stdout.
//! cargo run --example bundle_cli -- manifest.json > bundle.js
use std::io::Read;

fn main() {
    let path = std::env::args().nth(1).expect("pakai: bundle_cli <manifest.json>");
    let mut text = String::new();
    if path == "-" {
        std::io::stdin().read_to_string(&mut text).unwrap();
    } else {
        text = std::fs::read_to_string(&path).unwrap();
    }
    print!("{}", code2video_core::bundle::bundle_project(&text));
}
