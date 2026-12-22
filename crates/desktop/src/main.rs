#![forbid(unsafe_code)]

fn main() {
    session::install_panic_hook();
    rune::run(app::desktop_spec());
}
