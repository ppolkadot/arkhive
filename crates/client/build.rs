fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-env-changed=RC_PATH");
    #[cfg(windows)]
    if let Err(error) = winresource::WindowsResource::new()
        .set_icon("../../assets/icon.ico")
        .compile_for("arkhive-client")
    {
        println!("cargo:warning=Windows executable icon skipped: {error}");
    }
}
