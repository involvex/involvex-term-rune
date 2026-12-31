use rune::{El, row, spacer, text};
use rune_kit::{Button, Kit};

use super::{CAPTION, FOOTER_H as FOOTER_HEIGHT, ROW_PX};
use crate::State;

pub const FOOTER_H: f32 = FOOTER_HEIGHT;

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

    let mut sys = String::new();
    if s.settings.footer.show_sys {
        let mut parts = Vec::new();
        if s.settings.footer.show_cpu {
            parts.push(format!("CPU {:.0}%", s.status.cpu_percent));
        }
        if s.settings.footer.show_mem {
            parts.push(format!(
                "MEM {:.1}/{:.1} GB",
                s.status.mem_used_gb, s.status.mem_total_gb
            ));
        }
        sys = parts.join(" · ");
    }

    let order = if s.settings.footer.modules_order.is_empty() {
        vec![
            "git".to_string(),
            "opencode".to_string(),
            "sys".to_string(),
            "cwd".to_string(),
        ]
    } else {
        s.settings.footer.modules_order.clone()
    };

    let mut left = row().gap(12.0).center_y().grow(1.0).shrink().min_w(0.0);
    let mut right = row().gap(12.0).center_y();
    let mut oc_on_right = false;

    for id in &order {
        match id.as_str() {
            "cwd" if s.settings.footer.show_cwd => {
                left = left.child(
                    text(shorten_cwd(&cwd))
                        .font(CAPTION)
                        .color(k.c.text_muted)
                        .min_w(0.0)
                        .shrink()
                        .truncate_middle(),
                );
            }
            "git" if !git.is_empty() => {
                left = left.child(
                    text(git.clone())
                        .font(CAPTION)
                        .color(k.c.text_base)
                        .min_w(0.0)
                        .shrink()
                        .truncate(),
                );
            }
            "sys" if !sys.is_empty() => {
                left = left.child(
                    text(sys.clone())
                        .font(CAPTION)
                        .color(k.c.text_muted)
                        .min_w(0.0)
                        .shrink()
                        .truncate(),
                );
            }
            "opencode" if !oc.is_empty() => {
                oc_on_right = true;
            }
            _ => {}
        }
    }

    if oc_on_right {
        right = right.child(
            Button::new(oc)
                .on_press(|st: &mut State| {
                    let id = st.status.oc_session_id.clone();
                    st.launch_agent(id.as_deref());
                })
                .build(k)
                .key("footer-oc")
                .label("Open agent session"),
        );
    }

    row()
        .key("footer")
        .w_full()
        .h(FOOTER_H)
        .px(ROW_PX + 2.0)
        .gap(12.0)
        .center_y()
        .fill(k.c.bg_deep)
        .child(left)
        .child(spacer())
        .child(right)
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
