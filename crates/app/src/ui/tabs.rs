use rune::{Color, Drag, El, Phase, Tx, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};
use session::{TabState, tab_is_pinned};

use super::{
    BODY, EMPHASIZED, RADIUS_ROW, ROW_PX, TAB_CHIP_H, TAB_CHIP_MAX_W, TAB_CLOSE_HIT, TAB_STRIP_GAP,
    TAB_TITLE_MAX_W, TABBAR_H, selected_fill,
};
use crate::{State, TabDrag, tab_drop_target};

pub fn tab_bar(k: &Kit, s: &State) -> El {
    let mut chips = row().gap(TAB_STRIP_GAP).center_y().h(TAB_CHIP_H);
    for (i, tab) in s.tabs.iter().enumerate() {
        chips = chips.child(tab_chip(k, tab, i, s.active_tab == i, s));
    }

    let mut bar = row()
        .key("tabbar")
        .w_full()
        .h(TABBAR_H)
        .px(ROW_PX)
        .gap(4.0)
        .center_y()
        .fill(k.c.bg_deep)
        .child(
            rune::el()
                .key("tab-strip-slot")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h(TAB_CHIP_H)
                .child(
                    chips
                        .key("tab-strip")
                        .w_full()
                        .h(TAB_CHIP_H)
                        .scroll_x()
                        .scroll_x_wheel(true)
                        .scroll_edge_fade(12.0),
                ),
        );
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
    let bg = selected_fill(k, selected, false);
    let title = tab_title(s, index, tab, selected);
    let bell = s.tab_has_bell(index);
    let pinned = tab_is_pinned(tab);
    let tab_color = tab.color.as_deref().and_then(session::parse_tab_color_hex);
    let close_idx = index;
    let rename_idx = index;
    let drag_idx = index;
    let drop_here = s
        .tab_drag
        .as_ref()
        .is_some_and(|d| d.target == index && d.from != index);
    let mut label = format!("Tab {title}");
    if pinned {
        label.push_str(", pinned");
    }
    if bell {
        label.push_str(", bell");
    }
    if let Some(raw) = tab.color.as_deref().filter(|_| tab_color.is_some()) {
        if let Some(name) = session::tab_color_name(raw) {
            label.push_str(", ");
            label.push_str(name);
        } else {
            label.push_str(", colored");
        }
    }
    let mut chip = row()
        .key(format!("tab-{index}"))
        .h(TAB_CHIP_H)
        .max_w(TAB_CHIP_MAX_W)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(RADIUS_ROW)
        .fill(bg)
        .hit()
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
        })
        .on_drag(move |st: &mut State, drag: &mut Drag, _tx: &mut Tx| {
            tab_chip_drag(st, drag_idx, pinned, drag);
        });
    if drop_here {
        chip = chip.border(1.0, k.c.text_accent);
    }
    if pinned {
        chip = chip.child(text("◆").font(BODY).color(k.c.text_accent).label("Pinned"));
    }
    if bell {
        chip = chip.child(text("●").font(BODY).color(k.c.text_accent).label("Bell"));
    }
    if let Some(hex) = tab_color {
        chip = chip.child(
            el().key(format!("tab-color-{index}"))
                .w(4.0)
                .h(18.0)
                .radius(2.0)
                .fill(Color::srgb(hex))
                .shrink(),
        );
    }
    chip = chip.child(
        text(title)
            .font(if selected { EMPHASIZED } else { BODY })
            .color(if selected {
                k.c.text_base
            } else {
                k.c.text_muted
            })
            .max_w(TAB_TITLE_MAX_W)
            .min_w(0.0)
            .shrink()
            .truncate(),
    );
    if !pinned {
        chip = chip.child(
            text("×")
                .font(BODY)
                .color(k.c.text_muted)
                .label("Close tab")
                .hit()
                .on_press(move |st: &mut State| st.close_tab(close_idx)),
        );
    }
    chip
}

fn tab_chip_drag(st: &mut State, index: usize, pinned: bool, drag: &Drag) {
    match drag.phase {
        Phase::Down => {
            if index >= st.tabs.len() {
                return;
            }
            if !pinned && drag.start_x > drag.w - TAB_CLOSE_HIT {
                return;
            }
            st.tab_drag = Some(TabDrag {
                from: index,
                dx: 0.0,
                target: index,
            });
        }
        Phase::Move | Phase::Up => {
            let Some(mut active) = st.tab_drag.clone() else {
                return;
            };
            if active.from != index {
                return;
            }
            active.dx = drag.dx;
            active.target =
                tab_drop_target(active.from, drag.dx, drag.w, st.tabs.len(), TAB_STRIP_GAP);
            if matches!(drag.phase, Phase::Move) {
                st.tab_drag = Some(active);
                return;
            }
            st.tab_drag = None;
            if drag.cancelled() || drag.escaped {
                return;
            }
            if active.target != active.from {
                st.move_tab_to(active.from, active.target);
            }
        }
    }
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
    rune::el().w_full().h(super::HAIRLINE_H).fill(c)
}
