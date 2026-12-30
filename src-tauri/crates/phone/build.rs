fn main() {
    // No command is open to the page: only Rust uses this.
    tauri_plugin::Builder::new(&[])
        .android_path("android")
        .build();
}
