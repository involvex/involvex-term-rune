#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    session::install_panic_hook();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let _instance = match session::start_desktop_instance(&args) {
        session::InstanceStart::Secondary => return,
        session::InstanceStart::Primary(guard) => guard,
    };
    rune::set_app_id("Involvex.Term");
    let _ = rune::set_app_icon(include_bytes!("../resources/icon.png").as_slice());
    rune::run(app::desktop_spec());
}
