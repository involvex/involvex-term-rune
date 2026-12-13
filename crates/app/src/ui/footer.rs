use rune::{El, TextStyle, row, spacer, text};
use rune_kit::{Button, Kit};

use crate::State;

const FONT_UI: TextStyle = TextStyle::new(11.0, 440.0).lh(14.0);
pub const FOOTER_H: f32 = 28.0;

pub fn footer(k: &Kit, s: &State) -> El {
    let cwd = if s.status.cwd.is_empty() {
        s.focused_pane_id()
            .and_then(|id| s.hub.get(&id))
            .map(|p| p.cwd().display().to_string())
            .unwrap_or_else(|| "~".into())
    } else {
        s.status.cwd.clone()
    };

    let git = if s.settings.footer.show_git {
        s.status.git_line.clone()
    } else {
        String::new()
    };

    let oc = if s.settings.footer.show_opencode {
        s.status.oc_line.clone()
    } else {
        String::new()
    };

    let mut bar = row()
        .key("footer")
        .w_full()
        .h(FOOTER_H)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .fill(k.c.bg_deep);

    if s.settings.footer.show_cwd {
        bar = bar.child(text(shorten_cwd(&cwd)).font(FONT_UI).color(k.c.text_muted));
    }
    if !git.is_empty() {
        bar = bar.child(text(git).font(FONT_UI).color(k.c.text_base));
    }
    bar = bar.child(spacer());
    if !oc.is_empty() {
        bar = bar.child(
            Button::new(oc)
                .on_press(|st: &mut State| {
                    let id = st.status.oc_session_id.clone();
                    st.launch_opencode(id.as_deref());
                })
                .build(k)
                .key("footer-oc")
                .label("Open OpenCode session"),
        );
    }
    bar
}

fn shorten_cwd(cwd: &str) -> String {
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = home.to_string_lossy();
        if let Some(rest) = cwd.strip_prefix(home.as_ref()) {
            return format!("~{rest}");
        }
    }
    cwd.to_string()
}
