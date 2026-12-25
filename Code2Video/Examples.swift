import Foundation

struct CodeExample: Identifiable {
    let id: String
    let name: String
    let code: String
}

/// Contoh bawaan tinggal di core Rust (rust/examples/*.html) dan
/// diambil lewat C FFI; file ini hanya wrapper Swift-nya.
enum Examples {
    static let all: [CodeExample] = {
        (0..<c2v_example_count()).compactMap { index in
            guard let id = c2v_example_id(index),
                  let name = c2v_example_name(index),
                  let html = c2v_example_html(index) else {
                return nil
            }
            return CodeExample(
                id: String(cString: id),
                name: String(cString: name),
                code: String(cString: html)
            )
        }
    }()
}
