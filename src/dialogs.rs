use crate::models::{
    AppSettings, AppearanceSettings, CustomCommand, PromptLocation, export_commands_xml,
    import_commands_xml, save_commands, save_config,
};
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use std::collections::HashSet;

const ICON_NEW: &[u8] = include_bytes!("../assets/plus.svg");
const ICON_EDIT: &[u8] = include_bytes!("../assets/edit.svg");
const ICON_DELETE: &[u8] = include_bytes!("../assets/trash.svg");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionsTab {
    General,
    PreloadedCommands,
    FileSearch,
    Appearance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTarget {
    Background,
    Text,
    Border,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseTarget {
    File,
    Folder,
    ImportXml,
    ExportXml,
    FileSearchRoot,
}

pub type ColorPickerSlot = Option<ColorTarget>;
pub type DialogKeySet = HashSet<&'static str>;
pub type OptionalPath = Option<std::path::PathBuf>;
pub type BrowseReceiver = Option<std::sync::mpsc::Receiver<(BrowseTarget, OptionalPath)>>;
pub type HotkeySlot = Option<usize>;
pub type OptionalText = Option<String>;
pub type CommandVec = Vec<CustomCommand>;

pub struct DialogState {
    pub show_command_list: bool,
    pub show_command_editor: bool,
    pub show_options: bool,
    pub options_tab: OptionsTab,
    pub active_color_picker: ColorPickerSlot,
    pub selected_row: Option<usize>,
    pub editing_index: Option<usize>,
    pub draft_cmd: CustomCommand,
    pub editor_error: OptionalText,
    pub list_status: OptionalText,
    pub options_error: OptionalText,
    pub original_hotkeys: (String, String),
    pub recording_hotkey: HotkeySlot,
    pub recording_cmd_hotkey: bool,
    pub initialized_dialogs: DialogKeySet,
    pub fitted_dialogs: DialogKeySet,
    pub browse_rx: BrowseReceiver,
    pub new_exclude_buf: String,
    pub update_checking: bool,
    pub update_installing: bool,
    pub available_update: Option<crate::updater::ReleaseInfo>,
    pub update_status: OptionalText,
}

impl Default for DialogState {
    fn default() -> Self {
        Self {
            show_command_list: false,
            show_command_editor: false,
            show_options: false,
            options_tab: OptionsTab::General,
            active_color_picker: None,
            selected_row: None,
            editing_index: None,
            draft_cmd: CustomCommand::default(),
            editor_error: None,
            list_status: None,
            options_error: None,
            original_hotkeys: (String::new(), String::new()),
            recording_hotkey: None,
            recording_cmd_hotkey: false,
            initialized_dialogs: HashSet::new(),
            fitted_dialogs: HashSet::new(),
            browse_rx: None,
            new_exclude_buf: String::new(),
            update_checking: false,
            update_installing: false,
            available_update: None,
            update_status: None,
        }
    }
}

impl DialogState {
    pub fn open_new_editor(&mut self) {
        self.editing_index = None;
        self.editor_error = None;
        self.browse_rx = None;
        self.recording_cmd_hotkey = false;
        self.initialized_dialogs.remove("command_editor");
        self.fitted_dialogs.remove("command_editor");
        self.draft_cmd = CustomCommand::default();
        self.show_command_editor = true;
    }

    pub fn open_edit_editor(&mut self, index: usize, cmd: &CustomCommand) {
        self.editing_index = Some(index);
        self.editor_error = None;
        self.browse_rx = None;
        self.recording_cmd_hotkey = false;
        self.initialized_dialogs.remove("command_editor");
        self.fitted_dialogs.remove("command_editor");
        self.draft_cmd = cmd.clone();
        self.show_command_editor = true;
    }
}
fn icon_button(
    ui: &mut egui::Ui,
    enabled: bool,
    uri: &'static str,
    bytes: &'static [u8],
    label: &str,
) -> egui::Response {
    let tint = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let img = egui::Image::from_bytes(uri, bytes)
        .fit_to_exact_size(egui::vec2(14.0, 14.0))
        .tint(tint);
    ui.add_enabled(enabled, egui::Button::image_and_text(img, label))
}

pub fn render_standard_dialog<T>(
    ui: &mut egui::Ui,
    dialog_key: &'static str,
    fitted: &mut DialogKeySet,
    state: &mut T,
    body: impl FnOnce(&mut egui::Ui, &mut T),
    buttons: impl FnOnce(&mut egui::Ui, &mut T),
) {
    let footer_resp = egui::Panel::bottom(format!("{dialog_key}_footer"))
        .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(12, 8)))
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                buttons(ui, state);
            });
        });

    let body_resp = egui::CentralPanel::default()
        .frame(egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::same(12)))
        .show(ui, |ui| {
            ui.vertical(|ui| body(ui, state)).response.rect.size()
        });

    if !fitted.contains(dialog_key) {
        let needed_w = (body_resp.inner.x + 28.0).ceil();
        let needed_h = (body_resp.inner.y + footer_resp.response.rect.height() + 28.0).ceil();
        if let Some(cur) = ui
            .ctx()
            .input(|i| i.viewport().inner_rect.map(|r| r.size()))
        {
            if needed_h > 40.0 {
                let target_w = cur.x.max(needed_w);
                if (cur.x - target_w).abs() > 2.0 || (cur.y - needed_h).abs() > 2.0 {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                            target_w, needed_h,
                        )));
                }
                fitted.insert(dialog_key);
            }
        }
    }
}

pub fn render_command_list_ui(
    ui: &mut egui::Ui,
    commands: &mut CommandVec,
    dialogs: &mut DialogState,
    needs_reindex: &mut bool,
    needs_hotkey_reload: &mut bool,
) {
    if let Some(rx) = &dialogs.browse_rx {
        if let Ok((target, picked)) = rx.try_recv() {
            match (target, picked) {
                (BrowseTarget::ImportXml, Some(path)) => match std::fs::read_to_string(&path) {
                    Ok(xml) => match import_commands_xml(&xml) {
                        Ok(imported) => {
                            let count = imported.len();
                            for item in imported {
                                if let Some(existing) = commands
                                    .iter_mut()
                                    .find(|c| c.short_name.eq_ignore_ascii_case(&item.short_name))
                                {
                                    *existing = item;
                                } else {
                                    commands.push(item);
                                }
                            }
                            save_commands(commands);
                            *needs_reindex = true;
                            *needs_hotkey_reload = true;
                            dialogs.list_status = Some(format!("Imported {count} commands."));
                        }
                        Err(e) => dialogs.list_status = Some(format!("Import failed: {e}")),
                    },
                    Err(e) => dialogs.list_status = Some(format!("Failed to read file: {e}")),
                },
                (BrowseTarget::ExportXml, Some(path)) => {
                    let xml = export_commands_xml(commands);
                    match std::fs::write(&path, xml) {
                        Ok(()) => {
                            dialogs.list_status =
                                Some(format!("Exported {} commands.", commands.len()));
                        }
                        Err(e) => dialogs.list_status = Some(format!("Export failed: {e}")),
                    }
                }
                _ => {}
            }
            dialogs.browse_rx = None;
        }
    }
    egui::Panel::top("cmd_list_toolbar")
        .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(10, 6)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if icon_button(ui, true, "bytes://plus.svg", ICON_NEW, "New").clicked() {
                    dialogs.list_status = None;
                    dialogs.open_new_editor();
                }
                let has_sel = dialogs.selected_row.is_some();
                if icon_button(ui, has_sel, "bytes://edit.svg", ICON_EDIT, "Edit").clicked() {
                    if let Some(idx) = dialogs.selected_row {
                        if let Some(cmd) = commands.get(idx) {
                            dialogs.list_status = None;
                            dialogs.open_edit_editor(idx, cmd);
                        }
                    }
                }
                if icon_button(ui, has_sel, "bytes://trash.svg", ICON_DELETE, "Delete").clicked() {
                    if let Some(idx) = dialogs.selected_row {
                        if idx < commands.len() {
                            commands.remove(idx);
                            save_commands(commands);
                            dialogs.selected_row = None;
                            dialogs.list_status = None;
                            *needs_reindex = true;
                            *needs_hotkey_reload = true;
                        }
                    }
                }

                ui.separator();

                if ui.button("Import...").clicked() && dialogs.browse_rx.is_none() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    dialogs.browse_rx = Some(rx);
                    std::thread::spawn(move || {
                        let picked = rfd::FileDialog::new()
                            .add_filter("XML Files", &["xml"])
                            .pick_file();
                        let _ = tx.send((BrowseTarget::ImportXml, picked));
                    });
                }

                if ui.button("Export...").clicked() && dialogs.browse_rx.is_none() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    dialogs.browse_rx = Some(rx);
                    std::thread::spawn(move || {
                        let picked = rfd::FileDialog::new()
                            .set_file_name("CustomCommands.xml")
                            .add_filter("XML Files", &["xml"])
                            .save_file();
                        let _ = tx.send((BrowseTarget::ExportXml, picked));
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(status) = &dialogs.list_status {
                        ui.weak(status);
                    } else {
                        ui.weak(format!("{} commands", commands.len()));
                    }
                });
            });
        });

    egui::CentralPanel::default().show(ui, |ui| {
        let pad = ui.spacing().item_spacing.x * 2.5;
        let measure = |ui: &mut egui::Ui, text: &str, bold: bool| -> f32 {
            let rich = if bold {
                egui::RichText::new(text).strong()
            } else {
                egui::RichText::new(text)
            };
            egui::WidgetText::from(rich)
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Body,
                )
                .size()
                .x
                + pad
        };

        let mut w_short = measure(ui, "Short Name", true);
        let mut w_target = measure(ui, "Target / URL", true);
        let mut w_args = measure(ui, "Arguments", true);
        let mut w_hk = measure(ui, "Hotkey", true);
        let mut w_runs = measure(ui, "Runs", true);

        for cmd in commands.iter() {
            w_short = w_short.max(measure(ui, &cmd.short_name, false));
            let sample_target: String = cmd.full_name.chars().take(60).collect();
            w_target = w_target.max(measure(ui, &sample_target, false));
            w_args = w_args.max(measure(ui, cmd.arguments.as_deref().unwrap_or(""), false));
            w_hk = w_hk.max(measure(ui, cmd.hotkey.as_deref().unwrap_or(""), false));
            w_runs = w_runs.max(measure(ui, &cmd.run_count.to_string(), false));
        }

        let fixed_sum = w_short + w_args + w_hk + w_runs;
        let fill_target = (ui.available_width() - fixed_sum).max(w_target);
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let row_h = ui.spacing().interact_size.y;
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::initial(w_short).clip(true))
                    .column(Column::initial(fill_target).clip(true))
                    .column(Column::initial(w_args).clip(true))
                    .column(Column::initial(w_hk).clip(true))
                    .column(Column::initial(w_runs).clip(true))
                    .header(row_h, |mut header| {
                        header.col(|ui| {
                            ui.strong("Short Name");
                        });
                        header.col(|ui| {
                            ui.strong("Target / URL");
                        });
                        header.col(|ui| {
                            ui.strong("Arguments");
                        });
                        header.col(|ui| {
                            ui.strong("Hotkey");
                        });
                        header.col(|ui| {
                            ui.strong("Runs");
                        });
                    })
                    .body(|mut body| {
                        for (idx, cmd) in commands.iter().enumerate() {
                            let is_selected = dialogs.selected_row == Some(idx);
                            body.row(row_h, |mut row| {
                                row.set_selected(is_selected);
                                row.col(|ui| {
                                    if ui.selectable_label(is_selected, &cmd.short_name).clicked() {
                                        dialogs.selected_row = Some(idx);
                                    }
                                });
                                row.col(|ui| {
                                    if ui.selectable_label(is_selected, &cmd.full_name).clicked() {
                                        dialogs.selected_row = Some(idx);
                                    }
                                });
                                row.col(|ui| {
                                    let args = cmd.arguments.as_deref().unwrap_or("");
                                    if ui.selectable_label(is_selected, args).clicked() {
                                        dialogs.selected_row = Some(idx);
                                    }
                                });
                                row.col(|ui| {
                                    let hk = cmd.hotkey.as_deref().unwrap_or("");
                                    if ui.selectable_label(is_selected, hk).clicked() {
                                        dialogs.selected_row = Some(idx);
                                    }
                                });
                                row.col(|ui| {
                                    ui.label(cmd.run_count.to_string());
                                });
                            });
                        }
                    });
            });
    });
}

pub fn render_command_editor_ui(
    ui: &mut egui::Ui,
    commands: &mut CommandVec,
    dialogs: &mut DialogState,
    needs_reindex: &mut bool,
    needs_hotkey_reload: &mut bool,
) {
    if let Some(rx) = &dialogs.browse_rx {
        if let Ok((target, picked)) = rx.try_recv() {
            if let Some(path) = picked {
                let text = path.to_string_lossy().into_owned();
                match target {
                    BrowseTarget::File => dialogs.draft_cmd.full_name = text,
                    BrowseTarget::Folder => dialogs.draft_cmd.working_directory = Some(text),
                    _ => {}
                }
            }
            dialogs.browse_rx = None;
        }
    }
    if dialogs.recording_cmd_hotkey {
        if let Some(captured) = capture_hotkey_press(ui) {
            dialogs.draft_cmd.hotkey = Some(captured);
            dialogs.recording_cmd_hotkey = false;
            dialogs.editor_error = None;
        }
    }
    let mut fitted = std::mem::take(&mut dialogs.fitted_dialogs);
    render_standard_dialog(
        ui,
        "command_editor",
        &mut fitted,
        dialogs,
        |ui, dialogs| {
            egui::Grid::new("editor_grid")
                .num_columns(2)
                .spacing(egui::vec2(10.0, 10.0))
                .show(ui, |ui| {
                    ui.label("Short Name:");
                    pasteable_singleline(ui, &mut dialogs.draft_cmd.short_name, "e.g. np or code");
                    ui.end_row();
                    ui.label("File or URL:");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Browse...").clicked() && dialogs.browse_rx.is_none() {
                            let (tx, rx) = std::sync::mpsc::channel();
                            dialogs.browse_rx = Some(rx);
                            std::thread::spawn(move || {
                                let _ = tx
                                    .send((BrowseTarget::File, rfd::FileDialog::new().pick_file()));
                            });
                        }
                        pasteable_singleline(
                            ui,
                            &mut dialogs.draft_cmd.full_name,
                            r"C:\path\to\app.exe or https://...",
                        );
                    });
                    ui.end_row();
                    ui.label("Arguments:");
                    let mut args_buf = dialogs.draft_cmd.arguments.clone().unwrap_or_default();
                    let args_resp =
                        pasteable_singleline(ui, &mut args_buf, "Optional args, e.g. {*} or /all");
                    if args_resp.changed() {
                        dialogs.draft_cmd.arguments = if args_buf.is_empty() {
                            None
                        } else {
                            Some(args_buf)
                        };
                    }
                    ui.end_row();
                    ui.label("Working Dir:");
                    let mut dir_buf = dialogs
                        .draft_cmd
                        .working_directory
                        .clone()
                        .unwrap_or_default();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Folder...").clicked() && dialogs.browse_rx.is_none() {
                            let (tx, rx) = std::sync::mpsc::channel();
                            dialogs.browse_rx = Some(rx);
                            std::thread::spawn(move || {
                                let _ = tx.send((
                                    BrowseTarget::Folder,
                                    rfd::FileDialog::new().pick_folder(),
                                ));
                            });
                        }
                        let dir_resp =
                            pasteable_singleline(ui, &mut dir_buf, "Optional startup folder");
                        if dir_resp.changed() {
                            dialogs.draft_cmd.working_directory = if dir_buf.is_empty() {
                                None
                            } else {
                                Some(dir_buf)
                            };
                        }
                    });
                    ui.end_row();
                    ui.label("Hotkey:");
                    ui.horizontal(|ui| {
                        let is_rec = dialogs.recording_cmd_hotkey;
                        let badge_text = if is_rec {
                            "Press shortcut..."
                        } else {
                            dialogs.draft_cmd.hotkey.as_deref().unwrap_or("None")
                        };
                        let stroke_color = if is_rec {
                            ui.visuals().selection.stroke.color
                        } else {
                            ui.visuals().widgets.noninteractive.bg_stroke.color
                        };
                        egui::Frame::NONE
                            .fill(ui.visuals().extreme_bg_color)
                            .stroke(egui::Stroke::new(1.0, stroke_color))
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.set_min_width(120.0);
                                ui.monospace(badge_text);
                            });
                        let rec_label = if is_rec { "Cancel" } else { "Record..." };
                        if ui.button(rec_label).clicked() {
                            dialogs.recording_cmd_hotkey = !is_rec;
                        }
                        if ui
                            .add_enabled(
                                dialogs.draft_cmd.hotkey.is_some(),
                                egui::Button::new("Clear"),
                            )
                            .clicked()
                        {
                            dialogs.draft_cmd.hotkey = None;
                            dialogs.recording_cmd_hotkey = false;
                        }
                    });
                    ui.end_row();
                });
            if let Some(err) = &dialogs.editor_error {
                ui.add_space(8.0);
                ui.colored_label(egui::Color32::RED, err);
            }
        },
        |ui, dialogs| {
            if ui.button("Cancel").clicked() {
                dialogs.browse_rx = None;
                dialogs.recording_cmd_hotkey = false;
                dialogs.initialized_dialogs.remove("command_editor");
                dialogs.show_command_editor = false;
            }
            if ui.button("Save").clicked() {
                let short = dialogs.draft_cmd.short_name.trim();
                let full = dialogs.draft_cmd.full_name.trim();
                if short.is_empty() || full.is_empty() {
                    dialogs.editor_error = Some("Short Name and File/URL cannot be empty.".into());
                    return;
                }
                if let Some(hk) = &dialogs.draft_cmd.hotkey {
                    if let Err(msg) = crate::models::test_register_hotkey(hk) {
                        dialogs.editor_error = Some(msg);
                        return;
                    }
                    let dup_cmd = commands.iter().enumerate().any(|(i, c)| {
                        Some(i) != dialogs.editing_index
                            && c.hotkey
                                .as_deref()
                                .is_some_and(|other| other.eq_ignore_ascii_case(hk))
                    });
                    if dup_cmd {
                        dialogs.editor_error =
                            Some(format!("'{hk}' is already assigned to another command."));
                        return;
                    }
                }
                let duplicate = commands.iter().enumerate().any(|(i, c)| {
                    Some(i) != dialogs.editing_index && c.short_name.eq_ignore_ascii_case(short)
                });
                if duplicate {
                    dialogs.editor_error =
                        Some("A command with this Short Name already exists.".into());
                    return;
                }
                dialogs.draft_cmd.short_name = short.to_string();
                dialogs.draft_cmd.full_name = full.to_string();
                if let Some(idx) = dialogs.editing_index {
                    if idx < commands.len() {
                        commands[idx] = dialogs.draft_cmd.clone();
                    }
                } else {
                    commands.push(dialogs.draft_cmd.clone());
                }
                save_commands(commands);
                *needs_reindex = true;
                *needs_hotkey_reload = true;
                dialogs.browse_rx = None;
                dialogs.recording_cmd_hotkey = false;
                dialogs.initialized_dialogs.remove("command_editor");
                dialogs.show_command_editor = false;
            }
        },
    );
    dialogs.fitted_dialogs = fitted;
}
#[cfg(windows)]
fn is_win_key_down() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetAsyncKeyState(vkey: i32) -> i16;
    }
    unsafe {
        (GetAsyncKeyState(0x5B) as u16 & 0x8000 != 0)
            || (GetAsyncKeyState(0x5C) as u16 & 0x8000 != 0)
    }
}

#[cfg(not(windows))]
fn is_win_key_down() -> bool {
    false
}

fn capture_hotkey_press(ui: &egui::Ui) -> OptionalText {
    ui.input(|i| {
        for event in &i.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            {
                let mut parts = Vec::new();
                if modifiers.ctrl || i.modifiers.ctrl {
                    parts.push("Ctrl".to_string());
                }
                if modifiers.alt || i.modifiers.alt {
                    parts.push("Alt".to_string());
                }
                if modifiers.shift || i.modifiers.shift {
                    parts.push("Shift".to_string());
                }
                if modifiers.mac_cmd || is_win_key_down() {
                    parts.push("Win".to_string());
                }
                let key_name = match key {
                    egui::Key::Space => Some("Space".to_string()),
                    egui::Key::Enter => Some("Enter".to_string()),
                    egui::Key::Tab => Some("Tab".to_string()),
                    egui::Key::Escape => Some("Escape".to_string()),
                    egui::Key::Backspace => Some("Backspace".to_string()),
                    egui::Key::Insert => Some("Insert".to_string()),
                    egui::Key::Delete => Some("Delete".to_string()),
                    egui::Key::Home => Some("Home".to_string()),
                    egui::Key::End => Some("End".to_string()),
                    egui::Key::PageUp => Some("PageUp".to_string()),
                    egui::Key::PageDown => Some("PageDown".to_string()),
                    egui::Key::ArrowUp => Some("Up".to_string()),
                    egui::Key::ArrowDown => Some("Down".to_string()),
                    egui::Key::ArrowLeft => Some("Left".to_string()),
                    egui::Key::ArrowRight => Some("Right".to_string()),
                    egui::Key::F1 => Some("F1".to_string()),
                    egui::Key::F2 => Some("F2".to_string()),
                    egui::Key::F3 => Some("F3".to_string()),
                    egui::Key::F4 => Some("F4".to_string()),
                    egui::Key::F5 => Some("F5".to_string()),
                    egui::Key::F6 => Some("F6".to_string()),
                    egui::Key::F7 => Some("F7".to_string()),
                    egui::Key::F8 => Some("F8".to_string()),
                    egui::Key::F9 => Some("F9".to_string()),
                    egui::Key::F10 => Some("F10".to_string()),
                    egui::Key::F11 => Some("F11".to_string()),
                    egui::Key::F12 => Some("F12".to_string()),
                    k => {
                        let name = format!("{k:?}");
                        if name.len() == 1 {
                            Some(name)
                        } else if let Some(digit) = name.strip_prefix("Num") {
                            Some(digit.to_string())
                        } else {
                            None
                        }
                    }
                };
                if let Some(kname) = key_name {
                    parts.push(kname);
                    return Some(parts.join(" + "));
                }
            }
        }
        None
    })
}

fn color_row(
    ui: &mut egui::Ui,
    label: &str,
    rgb: &[u8; 3],
    target: ColorTarget,
    active_picker: &mut ColorPickerSlot,
    initialized: &mut DialogKeySet,
    fitted: &mut DialogKeySet,
) {
    let [r, g, b] = *rgb;
    ui.label(label);
    let color = egui::Color32::from_rgb(r, g, b);
    let btn = egui::Button::new("")
        .fill(color)
        .stroke(egui::Stroke::new(1.0, egui::Color32::GRAY))
        .min_size(egui::vec2(44.0, 20.0));
    if ui.add(btn).on_hover_text("Click to pick color").clicked() {
        initialized.remove("color_picker");
        fitted.remove("color_picker");
        *active_picker = Some(target);
    }
    ui.weak(format!("#{r:02X}{g:02X}{b:02X}"));
    ui.end_row();
}

#[allow(clippy::too_many_arguments)]
pub fn render_options_ui(
    ui: &mut egui::Ui,
    settings: &mut AppSettings,
    appearance: &mut AppearanceSettings,
    dialogs: &mut DialogState,
    needs_reposition: &mut bool,
    needs_hotkey_reload: &mut bool,
    needs_reindex: &mut bool,
    needs_file_reindex: &mut bool,
    trigger_update_check: &mut bool,
    trigger_update_install: &mut bool,
    indexed_file_count: usize,
    is_file_indexing: bool,
) {
    if let Some(rx) = &dialogs.browse_rx {
        if let Ok((target, picked)) = rx.try_recv() {
            if target == BrowseTarget::FileSearchRoot {
                if let Some(path) = picked {
                    let s = path.to_string_lossy().into_owned();
                    if !settings
                        .file_search
                        .custom_roots
                        .iter()
                        .any(|r| r.eq_ignore_ascii_case(&s))
                    {
                        settings.file_search.custom_roots.push(s);
                        dialogs.fitted_dialogs.remove("options");
                    }
                }
            }
            dialogs.browse_rx = None;
        }
    }

    let mut fitted = std::mem::take(&mut dialogs.fitted_dialogs);
    let mut tab_changed = false;
    if let Some(slot) = dialogs.recording_hotkey {
        if let Some(captured) = capture_hotkey_press(ui) {
            if slot == 0 {
                settings.show_hotkey = captured;
            } else {
                settings.exit_hotkey = captured;
            }
            dialogs.recording_hotkey = None;
            dialogs.options_error = None;
        }
    }
    render_standard_dialog(
        ui,
        "options",
        &mut fitted,
        &mut (
            &mut *dialogs,
            settings,
            appearance,
            needs_reposition,
            needs_hotkey_reload,
            needs_reindex,
            needs_file_reindex,
            &mut tab_changed,
        ),
        |ui,
         (
            dialogs,
            settings,
            appearance,
            _needs_reposition,
            _needs_hotkey_reload,
            _needs_reindex,
            needs_file_reindex,
            tab_changed,
        )| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_value(&mut dialogs.options_tab, OptionsTab::General, "General")
                    .clicked()
                {
                    dialogs.recording_hotkey = None;
                    **tab_changed = true;
                }
                if ui
                    .selectable_value(
                        &mut dialogs.options_tab,
                        OptionsTab::PreloadedCommands,
                        "Preloaded Commands",
                    )
                    .clicked()
                {
                    dialogs.recording_hotkey = None;
                    **tab_changed = true;
                }
                if ui
                    .selectable_value(
                        &mut dialogs.options_tab,
                        OptionsTab::FileSearch,
                        "File Search",
                    )
                    .clicked()
                {
                    dialogs.recording_hotkey = None;
                    **tab_changed = true;
                }
                if ui
                    .selectable_value(
                        &mut dialogs.options_tab,
                        OptionsTab::Appearance,
                        "Appearance",
                    )
                    .clicked()
                {
                    dialogs.recording_hotkey = None;
                    **tab_changed = true;
                }
            });
            ui.separator();
            ui.add_space(4.0);
            match dialogs.options_tab {
                OptionsTab::General => {
                    ui.checkbox(
                        &mut settings.enable_suggestion_list,
                        "Display suggestion list as you type",
                    );
                    ui.checkbox(
                        &mut settings.enable_auto_append,
                        "Auto-complete with Tab key",
                    );
                    ui.checkbox(
                        &mut settings.open_web_in_new_window,
                        "Open web addresses in default browser",
                    );
                    ui.checkbox(
                        &mut settings.pause_console_apps,
                        r#"Keep console window open after execution"#,
                    );
                    #[cfg(windows)]
                    ui.checkbox(
                        &mut settings.start_with_windows,
                        r#"Start Run++ automatically when Windows starts"#,
                    );
                    ui.checkbox(
                        &mut settings.auto_check_updates,
                        r#"Automatically check for updates on startup"#,
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let busy = dialogs.update_checking || dialogs.update_installing;
                        if ui
                            .add_enabled(!busy, egui::Button::new(r#"Check for Updates"#))
                            .clicked()
                        {
                            *trigger_update_check = true;
                        }
                        if let Some(ref rel) = dialogs.available_update {
                            let label = format!(r#"Install {} & Restart"#, rel.tag_name);
                            if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                                *trigger_update_install = true;
                            }
                        }
                        if dialogs.update_checking {
                            ui.weak(r#"Checking..."#);
                        } else if dialogs.update_installing {
                            ui.weak(r#"Downloading update..."#);
                        } else if let Some(ref status) = dialogs.update_status {
                            ui.weak(status);
                        } else {
                            ui.weak(format!(r#"v{}"#, crate::updater::CURRENT_VERSION));
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Max suggestions:");
                        ui.add(egui::Slider::new(&mut settings.suggestion_limit, 3..=25));
                    });
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.strong("Global Shortcuts");
                    ui.weak("System-wide hotkeys that work from any application:");
                    ui.add_space(6.0);
                    let rows = [
                        (
                            0usize,
                            "Show Run++:",
                            &mut settings.show_hotkey,
                            "Alt + Space",
                        ),
                        (
                            1usize,
                            "Quit Run++:",
                            &mut settings.exit_hotkey,
                            "Alt + Shift + X",
                        ),
                    ];
                    egui::Grid::new("hotkeys_grid")
                        .num_columns(4)
                        .spacing(egui::vec2(8.0, 8.0))
                        .show(ui, |ui| {
                            for (slot, label, value, default_hk) in rows {
                                ui.label(label);
                                let is_rec = dialogs.recording_hotkey == Some(slot);
                                let badge_text = if is_rec {
                                    "Press shortcut..."
                                } else {
                                    value.as_str()
                                };
                                let stroke_color = if is_rec {
                                    ui.visuals().selection.stroke.color
                                } else {
                                    ui.visuals().widgets.noninteractive.bg_stroke.color
                                };
                                egui::Frame::NONE
                                    .fill(ui.visuals().extreme_bg_color)
                                    .stroke(egui::Stroke::new(1.0, stroke_color))
                                    .corner_radius(4.0)
                                    .inner_margin(egui::Margin::symmetric(10, 4))
                                    .show(ui, |ui| {
                                        ui.set_min_width(120.0);
                                        ui.monospace(badge_text);
                                    });
                                let rec_label = if is_rec { "Cancel" } else { "Change..." };
                                if ui.button(rec_label).clicked() {
                                    dialogs.recording_hotkey =
                                        if is_rec { None } else { Some(slot) };
                                }
                                if ui
                                    .add_enabled(
                                        value.as_str() != default_hk,
                                        egui::Button::new("Reset"),
                                    )
                                    .on_hover_text(format!("Reset to {default_hk}"))
                                    .clicked()
                                {
                                    *value = default_hk.to_string();
                                    dialogs.recording_hotkey = None;
                                    dialogs.options_error = None;
                                }
                                ui.end_row();
                            }
                        });
                    if let Some(err) = &dialogs.options_error {
                        ui.add_space(4.0);
                        ui.colored_label(egui::Color32::RED, err);
                    }
                }
                OptionsTab::PreloadedCommands => {
                    ui.label("Check the item types you wish to have pre-loaded as commands:");
                    ui.add_space(6.0);
                    let pre = &mut settings.preload;
                    ui.checkbox(&mut pre.start_menu, "Start Menu Shortcuts");
                    ui.checkbox(
                        &mut pre.all_users_start_menu,
                        "All User Start Menu Shortcuts",
                    );
                    ui.checkbox(&mut pre.recent_documents, "Recently Opened Documents");
                    ui.checkbox(&mut pre.my_documents, "My Documents");
                    ui.checkbox(&mut pre.registry_app_paths, "App Paths from the Registry");
                    ui.checkbox(&mut pre.path_executables, "All Executables in the Path");
                    ui.checkbox(
                        &mut pre.common_windows_dirs,
                        "Common Windows Directories / Items",
                    );
                    ui.checkbox(&mut pre.control_panel_applets, "Control Panel Applets");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Select All").clicked() {
                            *pre = crate::models::PreloadSettings {
                                start_menu: true,
                                all_users_start_menu: true,
                                recent_documents: true,
                                my_documents: true,
                                registry_app_paths: true,
                                path_executables: true,
                                common_windows_dirs: true,
                                control_panel_applets: true,
                            };
                        }
                        if ui.button("Clear All").clicked() {
                            *pre = crate::models::PreloadSettings {
                                start_menu: false,
                                all_users_start_menu: false,
                                recent_documents: false,
                                my_documents: false,
                                registry_app_paths: false,
                                path_executables: false,
                                common_windows_dirs: false,
                                control_panel_applets: false,
                            };
                        }
                    });
                }
                OptionsTab::FileSearch => {
                    let fs_cfg = &mut settings.file_search;
                    ui.checkbox(
                        &mut fs_cfg.enabled,
                        "Enable local disk file indexing (f prefix or Ctrl+F)",
                    );
                    ui.add_space(4.0);
                    ui.add_enabled_ui(fs_cfg.enabled, |ui| {
                        if ui
                            .checkbox(
                                &mut fs_cfg.index_all_local_drives,
                                "Index all local fixed drives",
                            )
                            .clicked()
                        {
                            **tab_changed = true;
                        }
                        if !fs_cfg.index_all_local_drives {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.strong("Custom Indexed Folders:");
                                if ui.button("Add Folder...").clicked()
                                    && dialogs.browse_rx.is_none()
                                {
                                    let (tx, rx) = std::sync::mpsc::channel();
                                    dialogs.browse_rx = Some(rx);
                                    std::thread::spawn(move || {
                                        let _ = tx.send((
                                            BrowseTarget::FileSearchRoot,
                                            rfd::FileDialog::new().pick_folder(),
                                        ));
                                    });
                                }
                            });
                            let mut remove_idx = None;
                            for (i, root) in fs_cfg.custom_roots.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.monospace(root);
                                    if ui.small_button("Remove").clicked() {
                                        remove_idx = Some(i);
                                    }
                                });
                            }
                            if let Some(i) = remove_idx {
                                fs_cfg.custom_roots.remove(i);
                                **tab_changed = true;
                            }
                        }
                        ui.add_space(6.0);
                        ui.strong("Excluded Folder Names:");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut dialogs.new_exclude_buf)
                                    .desired_width(160.0)
                                    .hint_text("e.g. target or node_modules"),
                            );
                            if ui.button("Add").clicked() {
                                let trimmed = dialogs.new_exclude_buf.trim().to_string();
                                if !trimmed.is_empty()
                                    && !fs_cfg
                                        .excluded_dirs
                                        .iter()
                                        .any(|d| d.eq_ignore_ascii_case(&trimmed))
                                {
                                    fs_cfg.excluded_dirs.push(trimmed);
                                    dialogs.new_exclude_buf.clear();
                                    **tab_changed = true;
                                }
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            let mut rm_ex = None;
                            for (i, dir) in fs_cfg.excluded_dirs.iter().enumerate() {
                                if ui
                                    .small_button(format!("{dir} [x]"))
                                    .on_hover_text("Click to remove exclusion")
                                    .clicked()
                                {
                                    rm_ex = Some(i);
                                }
                            }
                            if let Some(i) = rm_ex {
                                fs_cfg.excluded_dirs.remove(i);
                                **tab_changed = true;
                            }
                        });
                        ui.add_space(8.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            let status = if is_file_indexing {
                                format!("Indexing... ({indexed_file_count} items)")
                            } else {
                                format!("Indexed items: {indexed_file_count}")
                            };
                            ui.weak(status);
                            if ui
                                .add_enabled(
                                    !is_file_indexing,
                                    egui::Button::new("Rebuild Index Now"),
                                )
                                .clicked()
                            {
                                **needs_file_reindex = true;
                            }
                        });
                    });
                }
                OptionsTab::Appearance => {
                    let mut dummy_fitted = HashSet::new();
                    egui::Grid::new("appearance_grid")
                        .num_columns(3)
                        .spacing(egui::vec2(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.label("Font face:");
                            egui::ComboBox::from_id_salt("prompt_font_combo")
                                .selected_text(&appearance.font_family)
                                .show_ui(ui, |ui| {
                                    for font_name in crate::models::available_font_choices() {
                                        ui.selectable_value(
                                            &mut appearance.font_family,
                                            font_name.clone(),
                                            font_name,
                                        );
                                    }
                                });
                            ui.label("");
                            ui.end_row();

                            ui.label("Font size:");
                            ui.add(
                                egui::Slider::new(&mut appearance.font_size, 12.0..=36.0)
                                    .suffix(" px"),
                            );
                            ui.label("");
                            ui.end_row();
                            ui.label("Screen position:");
                            egui::ComboBox::from_id_salt("prompt_location_combo")
                                .selected_text(appearance.location.label())
                                .show_ui(ui, |ui| {
                                    for loc in PromptLocation::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut appearance.location,
                                                loc,
                                                loc.label(),
                                            )
                                            .clicked()
                                        {
                                            **tab_changed = true;
                                        }
                                    }
                                });
                            ui.label("");
                            ui.end_row();
                            if appearance.location == PromptLocation::Custom {
                                let [mut cx, mut cy] =
                                    appearance.custom_pos.unwrap_or([100.0, 100.0]);
                                ui.label("Custom X / Y:");
                                ui.horizontal(|ui| {
                                    let rx = ui.add(
                                        egui::DragValue::new(&mut cx).speed(1.0).prefix("X: "),
                                    );
                                    let ry = ui.add(
                                        egui::DragValue::new(&mut cy).speed(1.0).prefix("Y: "),
                                    );
                                    if rx.changed() || ry.changed() {
                                        appearance.custom_pos = Some([cx, cy]);
                                    }
                                });
                                ui.label("");
                                ui.end_row();
                            }
                            ui.label("Prompt width:");
                            ui.add(egui::Slider::new(&mut appearance.width, 250.0..=900.0));
                            ui.label("");
                            ui.end_row();
                            ui.label("Opacity:");
                            ui.add(egui::Slider::new(&mut appearance.opacity, 0.3..=1.0));
                            ui.label("");
                            ui.end_row();
                            color_row(
                                ui,
                                "Background color:",
                                &appearance.bg_color,
                                ColorTarget::Background,
                                &mut dialogs.active_color_picker,
                                &mut dialogs.initialized_dialogs,
                                &mut dummy_fitted,
                            );
                            color_row(
                                ui,
                                "Text color:",
                                &appearance.fg_color,
                                ColorTarget::Text,
                                &mut dialogs.active_color_picker,
                                &mut dialogs.initialized_dialogs,
                                &mut dummy_fitted,
                            );
                            color_row(
                                ui,
                                "Accent / Highlight:",
                                &appearance.border_color,
                                ColorTarget::Border,
                                &mut dialogs.active_color_picker,
                                &mut dialogs.initialized_dialogs,
                                &mut dummy_fitted,
                            );
                        });
                    ui.add_space(8.0);
                    ui.label("Live Preview:");
                    let [br, bg_g, bb] = appearance.bg_color;
                    let [fr, fg_g, fb] = appearance.fg_color;
                    let bg = egui::Color32::from_rgba_unmultiplied(
                        br,
                        bg_g,
                        bb,
                        (appearance.opacity * 255.0) as u8,
                    );
                    let fg = egui::Color32::from_rgb(fr, fg_g, fb);
                    let preview_font = crate::models::resolve_prompt_font(appearance);
                    egui::Frame::NONE
                        .fill(bg)
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.colored_label(
                                fg,
                                egui::RichText::new("notepad.exe --sample-arg").font(preview_font),
                            );
                        });
                }
            }
        },
        |ui,
         (
            dialogs,
            settings,
            appearance,
            needs_reposition,
            needs_hotkey_reload,
            needs_reindex,
            needs_file_reindex,
            _tab_changed,
        )| {
            if ui.button("Cancel").clicked() {
                let saved = crate::models::load_config();
                **settings = saved.settings;
                **appearance = saved.appearance;
                dialogs.recording_hotkey = None;
                dialogs.options_error = None;
                dialogs.active_color_picker = None;
                dialogs.initialized_dialogs.remove("options");
                dialogs.fitted_dialogs.remove("options");
                dialogs.show_options = false;
            }
            if ui.button("Save & Close").clicked() {
                if settings
                    .show_hotkey
                    .eq_ignore_ascii_case(&settings.exit_hotkey)
                {
                    dialogs.options_tab = OptionsTab::General;
                    dialogs.options_error =
                        Some("Show Run++ and Quit Run++ cannot use the same shortcut.".into());
                    return;
                }
                if !settings
                    .show_hotkey
                    .eq_ignore_ascii_case(&dialogs.original_hotkeys.0)
                {
                    if let Err(msg) = crate::models::test_register_hotkey(&settings.show_hotkey) {
                        dialogs.options_tab = OptionsTab::General;
                        dialogs.options_error = Some(format!("Show Run++: {msg}"));
                        return;
                    }
                }
                if !settings
                    .exit_hotkey
                    .eq_ignore_ascii_case(&dialogs.original_hotkeys.1)
                {
                    if let Err(msg) = crate::models::test_register_hotkey(&settings.exit_hotkey) {
                        dialogs.options_tab = OptionsTab::General;
                        dialogs.options_error = Some(format!("Quit Run++: {msg}"));
                        return;
                    }
                }
                if let Err(msg) = crate::models::set_start_with_windows(settings.start_with_windows)
                {
                    dialogs.options_tab = OptionsTab::General;
                    dialogs.options_error = Some(msg);
                    return;
                }
                save_config(settings, appearance);
                **needs_reposition = true;
                **needs_hotkey_reload = true;
                **needs_reindex = true;
                **needs_file_reindex = true;
                dialogs.recording_hotkey = None;
                dialogs.options_error = None;
                dialogs.active_color_picker = None;
                dialogs.initialized_dialogs.remove("options");
                dialogs.fitted_dialogs.remove("options");
                dialogs.show_options = false;
            }
        },
    );
    if tab_changed {
        fitted.remove("options");
    }
    dialogs.fitted_dialogs = fitted;
}
fn parse_hex_rgb(input: &str) -> Option<(u8, u8, u8)> {
    let hex = input.trim().trim_start_matches('#');
    if hex.len() == 6 {
        let r = u8::from_str_radix(hex.get(0..2)?, 16).ok()?;
        let g = u8::from_str_radix(hex.get(2..4)?, 16).ok()?;
        let b = u8::from_str_radix(hex.get(4..6)?, 16).ok()?;
        Some((r, g, b))
    } else if hex.len() == 3 {
        let r = u8::from_str_radix(hex.get(0..1)?, 16).ok()? * 17;
        let g = u8::from_str_radix(hex.get(1..2)?, 16).ok()? * 17;
        let b = u8::from_str_radix(hex.get(2..3)?, 16).ok()? * 17;
        Some((r, g, b))
    } else {
        None
    }
}

pub fn render_color_picker_ui(
    ui: &mut egui::Ui,
    appearance: &mut AppearanceSettings,
    dialogs: &mut DialogState,
) {
    let Some(target) = dialogs.active_color_picker else {
        return;
    };
    let rgb = match target {
        ColorTarget::Background => &mut appearance.bg_color,
        ColorTarget::Text => &mut appearance.fg_color,
        ColorTarget::Border => &mut appearance.border_color,
    };
    let mut fitted = std::mem::take(&mut dialogs.fitted_dialogs);
    render_standard_dialog(
        ui,
        "color_picker",
        &mut fitted,
        dialogs,
        |ui, _dialogs| {
            let [mut r, mut g, mut b] = *rgb;
            let mut hsva = egui::ecolor::Hsva::from_srgb((r, g, b).into());
            if egui::color_picker::color_picker_hsva_2d(
                ui,
                &mut hsva,
                egui::color_picker::Alpha::Opaque,
            ) {
                let [nr, ng, nb] = hsva.to_srgb();
                *rgb = (nr, ng, nb).into();
                r = nr;
                g = ng;
                b = nb;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let rr = ui.add(egui::DragValue::new(&mut r).prefix("R: "));
                let rg = ui.add(egui::DragValue::new(&mut g).prefix("G: "));
                let rb = ui.add(egui::DragValue::new(&mut b).prefix("B: "));
                if rr.changed() || rg.changed() || rb.changed() {
                    *rgb = (r, g, b).into();
                }
                let mut hex_str = format!("#{r:02X}{g:02X}{b:02X}");
                let hex_resp = ui.add(
                    egui::TextEdit::singleline(&mut hex_str)
                        .desired_width(68.0)
                        .hint_text("#RRGGBB"),
                );
                if hex_resp.changed() {
                    if let Some(parsed) = parse_hex_rgb(&hex_str) {
                        *rgb = parsed.into();
                    }
                }
            });
        },
        |ui, dialogs| {
            if ui.button("Done").clicked() {
                dialogs.initialized_dialogs.remove("color_picker");
                dialogs.fitted_dialogs.remove("color_picker");
                dialogs.active_color_picker = None;
            }
        },
    );
    dialogs.fitted_dialogs = fitted;
}

fn pasteable_singleline(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    let mut resp = ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .hint_text(hint),
    );
    let paste_triggered = resp.has_focus() && {
        #[cfg(windows)]
        {
            #[link(name = "user32")]
            unsafe extern "system" {
                fn GetAsyncKeyState(vkey: i32) -> i16;
            }
            let ctrl = unsafe { GetAsyncKeyState(0x11) < 0 };
            let v_down = unsafe { GetAsyncKeyState(0x56) < 0 };
            let prev_id = resp.id.with("ctrl_v_prev");
            let was_down: bool = ui.ctx().data(|d| d.get_temp(prev_id).unwrap_or(false));
            let now_down = ctrl && v_down;
            ui.ctx().data_mut(|d| d.insert_temp(prev_id, now_down));
            now_down && !was_down
        }
        #[cfg(not(windows))]
        {
            ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::V))
        }
    };
    if paste_triggered {
        if let Some(raw) = crate::models::read_from_clipboard() {
            let clean = raw.replace("\r\n", " ").replace(['\r', '\n'], " ");
            if !clean.is_empty() {
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                    if let Some(range) = state.cursor.char_range() {
                        let [min_c, max_c] = range.sorted_cursors();
                        let min_idx: usize = min_c.index.into();
                        let max_idx: usize = max_c.index.into();
                        let start_b = text
                            .char_indices()
                            .nth(min_idx)
                            .map(|(i, _)| i)
                            .unwrap_or(text.len());
                        let end_b = text
                            .char_indices()
                            .nth(max_idx)
                            .map(|(i, _)| i)
                            .unwrap_or(text.len());
                        text.replace_range(start_b..end_b, &clean);
                        let new_pos = min_idx + clean.chars().count();
                        let ccursor = egui::text::CCursor::new(new_pos);
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(ccursor)));
                        state.store(ui.ctx(), resp.id);
                    } else {
                        text.push_str(&clean);
                    }
                } else {
                    text.push_str(&clean);
                }
                resp.mark_changed();
            }
        }
    }
    resp
}
