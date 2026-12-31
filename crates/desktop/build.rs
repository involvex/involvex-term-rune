fn main() {
    println!("cargo:rerun-if-changed=resources/icon.ico");
    #[cfg(windows)]
    {
        copy_conpty_beside_exe();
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

#[cfg(windows)]
fn copy_conpty_beside_exe() {
    use std::env;
    use std::fs;
    use std::path::PathBuf;

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join("../../native/conpty");
    println!(
        "cargo:rerun-if-changed={}",
        src.join("conpty.dll").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        src.join("x64/OpenConsole.exe").display()
    );
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let Some(profile_dir) = out.ancestors().find(|dir| {
        matches!(
            dir.file_name().and_then(|n| n.to_str()),
            Some("debug" | "release")
        )
    }) else {
        println!("cargo:warning=could not resolve target dir for ConPTY copy");
        return;
    };
    let dll = src.join("conpty.dll");
    let host = src.join("x64/OpenConsole.exe");
    if !dll.is_file() || !host.is_file() {
        println!("cargo:warning=native/conpty is missing conpty.dll or x64/OpenConsole.exe");
        return;
    }
    let dest_host_dir = profile_dir.join("x64");
    let _ = fs::create_dir_all(&dest_host_dir);
    if let Err(err) = fs::copy(&dll, profile_dir.join("conpty.dll")) {
        println!("cargo:warning=failed to copy conpty.dll: {err}");
    }
    if let Err(err) = fs::copy(&host, dest_host_dir.join("OpenConsole.exe")) {
        println!("cargo:warning=failed to copy OpenConsole.exe: {err}");
    }
}
