use crate::model::{tr, Language};
use crate::ui::{TerminalDrawerState, UiAction, UiContextSnapshot};
use egui::{Align, CornerRadius, Id, Key, Margin, RichText, ScrollArea, Stroke};
use std::path::Path;

fn l10n(lang: Language, en: &'static str, tr_text: &'static str) -> &'static str {
    match lang {
        Language::En => en,
        Language::Tr => tr_text,
    }
}

/// Renders the collapsible Quick PowerShell bottom drawer.
pub fn render_terminal_drawer(
    ui: &mut egui::Ui,
    cwd: &Path,
    state: &mut TerminalDrawerState,
    snap: &UiContextSnapshot<'_>,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let palette = snap.palette;
    let lang = snap.lang;
    let mono_size = snap.density.mono_font_size();

    let cursor_id = Id::new("velofm_terminal_history_cursor");
    let mut hist_cursor = ui.ctx().data(|d| d.get_temp::<Option<usize>>(cursor_id)).flatten();

    ui.vertical(|ui| {
        // Header Bar: Title, CWD badge, Preset chips, Copy/Clear/Close
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr(lang, "terminal.title"))
                    .strong()
                    .color(palette.accent),
            );

            egui::Frame::new()
                .fill(palette.bg_secondary)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("PS {}", cwd.display()))
                            .small()
                            .monospace()
                            .color(palette.text_secondary),
                    );
                });

            ui.separator();

            for preset in ["git status", "dir", "cargo check"] {
                if ui
                    .small_button(RichText::new(preset).monospace())
                    .clicked()
                    && !state.running
                {
                    push_history(&mut state.history, preset);
                    actions.push(UiAction::RunTerminalCommand(preset.to_string()));
                    hist_cursor = None;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .small_button("✕")
                    .on_hover_text(tr(lang, "modal.close"))
                    .clicked()
                {
                    actions.push(UiAction::ToggleTerminal);
                }
                if ui.small_button(tr(lang, "terminal.clear")).clicked() {
                    state.log.clear();
                    actions.push(UiAction::ClearTerminal);
                }
                if ui
                    .small_button(l10n(lang, "Copy Output", "Çıktıyı Kopyala"))
                    .clicked()
                {
                    let combined = state
                        .log
                        .iter()
                        .map(|(cmd, out, _)| format!("PS> {cmd}\n{out}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(combined);
                }
                if state.running {
                    ui.spinner();
                }
            });
        });

        ui.add_space(4.0);

        // Scrollable output log
        let log_height = (ui.available_height() - 34.0).max(70.0);
        egui::Frame::new()
            .fill(palette.bg_primary)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("velofm_terminal_log_scroll")
                    .max_height(log_height)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if state.log.is_empty() {
                            ui.label(
                                RichText::new(l10n(
                                    lang,
                                    "Ready. Enter a PowerShell command below or click a preset chip.",
                                    "Hazır. Aşağıya bir PowerShell komutu yazın veya hazır kısayollara tıklayın.",
                                ))
                                .small()
                                .monospace()
                                .color(palette.text_muted),
                            );
                        } else {
                            for (cmd, output, is_err) in &state.log {
                                ui.label(
                                    RichText::new(format!("PS> {cmd}"))
                                        .monospace()
                                        .size(mono_size)
                                        .strong()
                                        .color(palette.accent),
                                );
                                if !output.trim().is_empty() {
                                    ui.label(
                                        RichText::new(output.trim_end())
                                            .monospace()
                                            .size(mono_size)
                                            .color(if *is_err {
                                                palette.error
                                            } else {
                                                palette.text_primary
                                            }),
                                    );
                                }
                                ui.add_space(4.0);
                            }
                        }
                    });
            });

        ui.add_space(4.0);

        // Input row with Up/Down history recall
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("PS>")
                    .monospace()
                    .strong()
                    .color(palette.accent),
            );

            let input_id = Id::new("velofm_terminal_input");
            let input_w = (ui.available_width() - 80.0).max(160.0);
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.input)
                    .id(input_id)
                    .font(egui::FontId::monospace(mono_size))
                    .desired_width(input_w)
                    .hint_text(tr(lang, "terminal.placeholder")),
            );

            if resp.has_focus() && !state.history.is_empty() {
                let (up, down) = ui.input(|i| {
                    (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown))
                });
                if up {
                    let next = match hist_cursor {
                        None => state.history.len() - 1,
                        Some(0) => 0,
                        Some(i) => i - 1,
                    };
                    hist_cursor = Some(next);
                    state.input = state.history[next].clone();
                } else if down {
                    match hist_cursor {
                        Some(i) if i + 1 < state.history.len() => {
                            let next = i + 1;
                            hist_cursor = Some(next);
                            state.input = state.history[next].clone();
                        }
                        Some(_) => {
                            hist_cursor = None;
                            state.input.clear();
                        }
                        None => {}
                    }
                }
            }

            let enter_submit =
                resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let run_clicked = ui
                .add_enabled(!state.running, egui::Button::new(tr(lang, "terminal.run")))
                .clicked();

            if (enter_submit || run_clicked) && !state.running {
                let cmd = state.input.trim().to_string();
                if !cmd.is_empty() {
                    push_history(&mut state.history, &cmd);
                    actions.push(UiAction::RunTerminalCommand(cmd));
                    state.input.clear();
                    hist_cursor = None;
                    resp.request_focus();
                }
            }
        });
    });

    ui.ctx().data_mut(|d| d.insert_temp(cursor_id, hist_cursor));
    actions
}

fn push_history(history: &mut Vec<String>, cmd: &str) {
    if history.last().map(|s| s.as_str()) != Some(cmd) {
        history.push(cmd.to_string());
    }
}
