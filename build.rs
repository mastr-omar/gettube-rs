fn main() {
    #[cfg(windows)]
    {
        if std::path::Path::new("icon.ico").is_file() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("icon.ico");
            if let Err(e) = res.compile() {
                println!("cargo:warning=Could not embed Windows icon: {e}");
            }
        }
    }
    println!("cargo:rerun-if-changed=icon.ico");
}
