use rune::{Color, El, TextStyle, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Kit};
use session::{TabState, tab_is_pinned};

use crate::State;

const FONT_UI: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
const FONT_UI_SEMIBOLD: TextStyle = TextStyle::new(12.0, 600.0).lh(16.0);
pub const TABBAR_H: f32 = 50.0;

pub fn tab_bar(k: &Kit, s: &State) -> El {
    let mut bar = row()
        .key("tabbar")
        .w_full()
        .h(TABBAR_H)
        .px(8.0)
        .gap(4.0)
        .center_y()
        .fill(k.c.bg_deep);

    for (i, tab) in s.tabs.iter().enumerate() {
        bar = bar.child(tab_chip(k, tab, i, s.active_tab == i, s));
    }

    bar = bar.child(spacer());
    for (i, qc) in s.settings.terminal.quick_commands.iter().enumerate() {
        if qc.label.trim().is_empty() {
            continue;
        }
        let idx = i;
        bar = bar.child(
            Button::new(qc.label.clone())
                .variant(ButtonVariant::Ghost)
                .on_press(move |st: &mut State| {
                    st.ensure_shells();
                    st.run_quick_command(idx);
                })
                .build(k)
                .key(format!("quick-cmd-{i}"))
                .label(qc.command.clone()),
        );
    }
    let agent_label = s.active_agent_label();
    bar = bar
        .child(
            Button::new("+")
                .on_press(|st: &mut State| {
                    st.ensure_shells();
                    st.new_tab();
                })
                .build(k)
                .key("new-tab")
                .label("New tab"),
        )
        .child(
            Button::new(agent_label)
                .on_press(|st: &mut State| {
                    st.ensure_shells();
                    st.launch_agent(None);
                })
                .build(k)
                .key("oc-launch")
                .label("Open agent"),
        )
        .child(
            Button::new("⌘P")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.open_palette())
                .build(k)
                .key("palette-open")
                .label("Command palette"),
        )
        .child(
            Button::new("⌘F")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.open_find())
                .build(k)
                .key("find-open")
                .label("Find in terminal"),
        )
        .child(
            Button::new("⚙")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut State| st.open_settings())
                .build(k)
                .key("settings-open")
                .label("Settings"),
        );

    bar
}

fn tab_chip(k: &Kit, tab: &TabState, index: usize, selected: bool, s: &State) -> El {
    let bg = if selected {
        k.c.layer_01
    } else {
        k.c.bg_base.alpha(0.0)
    };
    let title = tab_title(s, index, tab, selected);
    let bell = s.tab_has_bell(index);
    let pinned = tab_is_pinned(tab);
    let close_idx = index;
    let rename_idx = index;
    let mut label = format!("Tab {title}");
    if pinned {
        label.push_str(", pinned");
    }
    if bell {
        label.push_str(", bell");
    }
    let mut chip = row()
        .key(format!("tab-{index}"))
        .h(32.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .fill(bg)
        .label(label)
        .on_press(move |st: &mut State| {
            st.active_tab = index;
            if let Some(id) = st
                .tabs
                .get(index)
                .map(|t| session::first_leaf_id(&t.root).to_string())
            {
                st.focus_pane(id);
            }
        })
        .on_secondary_press_local(move |st: &mut State, _p, _tx| {
            st.open_rename_tab(rename_idx);
        });
    if pinned {
        chip = chip.child(
            text("◆")
                .font(FONT_UI)
                .color(k.c.text_accent)
                .label("Pinned"),
        );
    }
    if bell {
        chip = chip.child(text("●").font(FONT_UI).color(k.c.text_accent).label("Bell"));
    }
    chip = chip.child(
        text(title)
            .font(if selected { FONT_UI_SEMIBOLD } else { FONT_UI })
            .color(if selected {
                k.c.text_base
            } else {
                k.c.text_muted
            }),
    );
    if !pinned {
        chip = chip.child(
            text("×")
                .font(FONT_UI)
                .color(k.c.text_muted)
                .label("Close tab")
                .on_press(move |st: &mut State| st.close_tab(close_idx)),
        );
    }
    chip
}

fn tab_title(s: &State, index: usize, tab: &TabState, selected: bool) -> String {
    let base = s.tab_display_title(index);
    if selected
        && s.settings.agent.show_pane_labels
        && let Some(label) = s.status.oc_tab_title.as_deref()
    {
        if tab.custom_title.as_deref().is_some_and(|t| !t.is_empty()) {
            return format!("{base} · {label}");
        }
        return format!("OC · {label}");
    }
    base
}

pub fn hairline(c: Color) -> El {
    rune::el().w_full().h(1.0).fill(c)
}
