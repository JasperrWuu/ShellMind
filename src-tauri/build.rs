fn main() {
    println!("cargo:rerun-if-changed=native/window.cpp");
    cc::Build::new()
        .cpp(true)
        .file("native/window.cpp")
        .flag("/std:c++17")
        .flag("/EHsc")
        .compile("window_host");
    for lib in ["user32", "comctl32", "dwmapi", "gdi32"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    tauri_build::build()
}
