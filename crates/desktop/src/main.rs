#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    session::install_panic_hook();
    rune::set_app_id("Involvex.Term");
    let _ = rune::set_app_icon(include_bytes!("../resources/icon.png").as_slice());
    rune::run(app::desktop_spec());
}
