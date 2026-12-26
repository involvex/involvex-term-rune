fn main() {
    println!("cargo:rerun-if-changed=resources/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("resources/icon.ico");
        res.set("FileDescription", "Involvex Term");
        res.set("ProductName", "Involvex Term");
        res.set("InternalName", "involvex-term");
        res.set("OriginalFilename", "involvex-term.exe");
        if let Err(err) = res.compile() {
            println!("cargo:warning=failed to embed Windows icon: {err}");
        }
    }
}
