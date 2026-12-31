fn main() {
    println!("cargo:rerun-if-changed=native/rdp.cpp");
    println!("cargo:rerun-if-changed=native/rdp_keys.h");
    println!("cargo:rerun-if-changed=native/rdp_keys_test.h");
    println!("cargo:rerun-if-changed=native/window.cpp");
    cc::Build::new()
        .cpp(true)
        .file("native/rdp.cpp")
        .file("native/window.cpp")
        .flag("/std:c++17")
        .flag("/EHsc")
        .compile("rdp_host");
    for lib in [
        "ole32", "oleaut32", "user32", "comctl32", "dwmapi", "gdi32", "uuid",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
    tauri_build::build()
}
