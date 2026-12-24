fn main() {
    println!("cargo:rerun-if-changed=app.ico");
    if cfg!(target_env = "msvc") {
        winresource::WindowsResource::new()
            .set_icon("app.ico")
            .compile()
            .unwrap();
    }
}
