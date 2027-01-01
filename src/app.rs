use crate::{
    dialogs::{
        ColorTarget, DialogState, render_color_picker_ui, render_command_editor_ui,
        render_command_list_ui, render_options_ui,
    },
    file_indexer::{FileIndex, IndexProgress, build_file_index},
    indexer::{IndexedItem, build_command_index},
    models::{
        AppSettings, AppearanceSettings, CustomCommand, PromptLocation, QueryHistoryMap,
        load_commands, load_config, load_query_history, parse_hotkey, record_query_selection,
        save_commands, save_config,
    },
    runner::execute_input,
};
use eframe::egui;
use global_hotkey::{GlobalHotKeyEvent, hotkey::HotKey};
use muda::{ContextMenu, Menu, MenuEvent, MenuId};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver, Sender},
};

const ROW_HEIGHT: f32 = 29.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchMode {
    #[default]
    Commands,
    Files,
}

pub type AppIcon = Arc<egui::IconData>;
pub type IndexReceiver = Option<Receiver<Vec<IndexedItem>>>;
pub type FileIndexArc = Arc<FileIndex>;
pub type FileIndexReceiver = Option<Receiver<FileIndex>>;
pub type FileSearchReq = (u64, FileIndexArc, String);
pub type FileSearchRes = (u64, IndexedVec);
pub type FileSearchTx = Sender<FileSearchReq>;
pub type FileSearchRx = Receiver<FileSearchRes>;
pub type HotkeyReceiver = Receiver<GlobalHotKeyEvent>;
pub type MenuReceiver = Receiver<MenuEvent>;
pub type TraySlot = Option<tray_icon::TrayIcon>;
pub type ParentVpSlot = Option<egui::ViewportId>;
pub type CommandVec = Vec<CustomCommand>;
pub type IndexedVec = Vec<IndexedItem>;
pub type CommandHotkeyList = Vec<(HotKey, String)>;
pub type ScoredItemVec = Vec<(i64, IndexedItem)>;
pub type CharVec = Vec<char>;
pub type SearchCacheKey = Option<(SearchMode, String)>;
pub type UpdateEventRx = Receiver<crate::updater::UpdateEvent>;
pub type UpdateEventTx = Sender<crate::updater::UpdateEvent>;

pub struct RunppApp {
    pub input_text: String,
    pub search_mode: SearchMode,
    pub commands: CommandVec,
    pub command_index: IndexedVec,
    pub file_index: FileIndexArc,
    pub file_search_gen: Arc<AtomicU64>,
    pub file_search_tx: FileSearchTx,
    pub file_search_rx: FileSearchRx,
    pub async_file_matches: IndexedVec,
    pub last_dispatched_file_q: Option<String>,
    pub file_index_rx: FileIndexReceiver,
    pub file_index_progress: Arc<IndexProgress>,
    pub needs_file_reindex: bool,
    pub index_rx: IndexReceiver,
    pub hotkey_rx: HotkeyReceiver,
    pub menu_rx: MenuReceiver,
    pub needs_reindex: bool,
    pub needs_reposition: bool,
    pub needs_hotkey_reload: bool,
    pub hotkeys_paused: bool,
    pub selected_idx: Option<usize>,
    pub settings: AppSettings,
    pub appearance: AppearanceSettings,
    pub query_history: QueryHistoryMap,
    pub dialogs: DialogState,
    pub show_hotkey_id: u32,
    pub exit_hotkey_id: u32,
    pub registered_cmd_hotkeys: CommandHotkeyList,
    pub context_menu: Menu,
    pub menu_show_id: MenuId,
    pub menu_new_cmd_id: MenuId,
    pub menu_edit_cmds_id: MenuId,
    pub menu_options_id: MenuId,
    pub menu_exit_id: MenuId,
    pub menu_update_id: MenuId,
    pub update_tx: UpdateEventTx,
    pub update_rx: UpdateEventRx,
    pub silent_update_check: bool,
    pub prompt_visible: bool,
    pub root_visible: bool,
    pub needs_focus: bool,
    pub last_size: (f32, f32),
    pub last_pos: Option<egui::Pos2>,
    pub status_error: Option<String>,
    pub app_icon: AppIcon,
    pub status_info: Option<String>,
    pub cached_search_key: SearchCacheKey,
    pub cached_matches: IndexedVec,
    _hotkey_manager: global_hotkey::GlobalHotKeyManager,
    _show_hotkey: HotKey,
    _exit_hotkey: HotKey,
    _tray_icon: TraySlot,
}

impl RunppApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        hotkey_manager: global_hotkey::GlobalHotKeyManager,
        show_hotkey: HotKey,
        exit_hotkey: HotKey,
        hotkey_rx: HotkeyReceiver,
        menu_rx: MenuReceiver,
        tray_icon: tray_icon::TrayIcon,
        app_icon: AppIcon,
        context_menu: Menu,
        menu_show_id: MenuId,
        menu_new_cmd_id: MenuId,
        menu_edit_cmds_id: MenuId,
        menu_options_id: MenuId,
        menu_update_id: MenuId,
        menu_exit_id: MenuId,
    ) -> Self {
        let commands = load_commands();
        let cfg = load_config();
        let initial_index = commands
            .iter()
            .map(|c| IndexedItem {
                short_name: c.short_name.clone(),
                full_name: c.full_name.clone(),
                run_count: c.run_count,
                is_custom: true,
            })
            .collect();

        let (tx, rx) = mpsc::channel();
        let cmds_clone = commands.clone();
        let settings_clone = cfg.settings.clone();
        std::thread::spawn(move || {
            let _ = tx.send(build_command_index(&cmds_clone, &settings_clone));
        });

        let cached_files = if cfg.settings.file_search.enabled {
            FileIndex::load_from_cache().unwrap_or_default()
        } else {
            FileIndex::default()
        };
        let file_progress = Arc::new(IndexProgress::default());
        let file_rx = if cfg.settings.file_search.enabled {
            let (ftx, frx) = mpsc::channel();
            let fsettings = cfg.settings.file_search.clone();
            let fprog = file_progress.clone();
            std::thread::spawn(move || {
                if let Some(built) = build_file_index(&fsettings, &fprog) {
                    let _ = ftx.send(built);
                }
            });
            Some(frx)
        } else {
            None
        };
        let file_search_gen = Arc::new(AtomicU64::new(0));
        let (fs_req_tx, fs_req_rx) = mpsc::channel::<FileSearchReq>();
        let (fs_res_tx, fs_res_rx) = mpsc::channel::<FileSearchRes>();
        let worker_gen = file_search_gen.clone();
        std::thread::spawn(move || {
            while let Ok((mut seq, mut idx, mut query)) = fs_req_rx.recv() {
                while let Ok((newer_seq, newer_idx, newer_q)) = fs_req_rx.try_recv() {
                    seq = newer_seq;
                    idx = newer_idx;
                    query = newer_q;
                }
                if let Some(hits) = idx.search_cancellable(&query, 50, &worker_gen, seq) {
                    let mapped = hits
                        .into_iter()
                        .map(|h| IndexedItem {
                            short_name: h.name,
                            full_name: h.full_path,
                            run_count: 0,
                            is_custom: h.is_dir,
                        })
                        .collect();
                    let _ = fs_res_tx.send((seq, mapped));
                }
            }
        });

        let (update_tx, update_rx) = mpsc::channel();
        let silent_update_check = cfg.settings.auto_check_updates;
        if silent_update_check {
            crate::updater::spawn_update_check(update_tx.clone());
        }

        Self {
            input_text: String::new(),
            search_mode: SearchMode::Commands,
            commands,
            command_index: initial_index,
            file_index: Arc::new(cached_files),
            file_search_gen,
            file_search_tx: fs_req_tx,
            file_search_rx: fs_res_rx,
            async_file_matches: Vec::new(),
            last_dispatched_file_q: None,
            file_index_rx: file_rx,
            file_index_progress: file_progress,
            needs_file_reindex: false,
            index_rx: Some(rx),
            hotkey_rx,
            menu_rx,
            needs_reindex: false,
            needs_reposition: true,
            needs_hotkey_reload: true,
            hotkeys_paused: false,
            selected_idx: None,
            settings: cfg.settings,
            appearance: cfg.appearance,
            query_history: load_query_history(),
            dialogs: DialogState::default(),
            show_hotkey_id: show_hotkey.id(),
            exit_hotkey_id: exit_hotkey.id(),
            registered_cmd_hotkeys: Vec::new(),
            context_menu,
            menu_show_id,
            menu_new_cmd_id,
            menu_edit_cmds_id,
            menu_options_id,
            menu_update_id,
            update_tx,
            update_rx,
            silent_update_check,
            menu_exit_id,
            prompt_visible: true,
            root_visible: true,
            needs_focus: true,
            last_size: (0.0, 0.0),
            last_pos: None,
            status_error: None,
            app_icon,
            status_info: None,
            cached_search_key: None,
            cached_matches: Vec::new(),
            _hotkey_manager: hotkey_manager,
            _show_hotkey: show_hotkey,
            _exit_hotkey: exit_hotkey,
            _tray_icon: Some(tray_icon),
        }
    }

    fn quit_app(&mut self) -> ! {
        save_commands(&self.commands);
        save_config(&self.settings, &self.appearance);
        self._tray_icon.take();
        std::process::exit(0);
    }

    fn reload_hotkeys(&mut self) {
        self.needs_hotkey_reload = false;
        let _ = self._hotkey_manager.unregister(self._show_hotkey);
        let _ = self._hotkey_manager.unregister(self._exit_hotkey);
        for (hk, _) in self.registered_cmd_hotkeys.drain(..) {
            let _ = self._hotkey_manager.unregister(hk);
        }

        if let Some(hk) = parse_hotkey(&self.settings.show_hotkey) {
            if self._hotkey_manager.register(hk).is_ok() {
                self._show_hotkey = hk;
                self.show_hotkey_id = hk.id();
            } else {
                let _ = self._hotkey_manager.register(self._show_hotkey);
            }
        }

        if let Some(hk) = parse_hotkey(&self.settings.exit_hotkey) {
            if self._hotkey_manager.register(hk).is_ok() {
                self._exit_hotkey = hk;
                self.exit_hotkey_id = hk.id();
            } else {
                let _ = self._hotkey_manager.register(self._exit_hotkey);
            }
        }

        let mut failed_hotkeys = Vec::new();
        for cmd in &self.commands {
            if let Some(hk_str) = &cmd.hotkey {
                if let Some(hk) = parse_hotkey(hk_str) {
                    if self._hotkey_manager.register(hk).is_ok() {
                        self.registered_cmd_hotkeys
                            .push((hk, cmd.short_name.clone()));
                    } else {
                        failed_hotkeys.push(format!("{} ({hk_str})", cmd.short_name));
                    }
                }
            }
        }
        if !failed_hotkeys.is_empty() {
            self.dialogs.list_status =
                Some(format!("Reserved by OS: {}", failed_hotkeys.join(", ")));
        }
    }

    fn trigger_reindex(&mut self) {
        let (tx, rx) = mpsc::channel();
        let cmds_clone = self.commands.clone();
        let settings_clone = self.settings.clone();
        std::thread::spawn(move || {
            let _ = tx.send(build_command_index(&cmds_clone, &settings_clone));
        });
        self.index_rx = Some(rx);
        self.needs_reindex = false;
    }

    fn trigger_file_reindex(&mut self) {
        self.needs_file_reindex = false;
        self.file_index_progress
            .cancel
            .store(true, Ordering::Relaxed);
        if !self.settings.file_search.enabled {
            self.file_index = Arc::new(FileIndex::default());
            self.async_file_matches.clear();
            self.last_dispatched_file_q = None;
            self.file_index_rx = None;
            return;
        }
        let next_progress = Arc::new(IndexProgress::default());
        self.file_index_progress = next_progress.clone();
        let (tx, rx) = mpsc::channel();
        let fsettings = self.settings.file_search.clone();
        std::thread::spawn(move || {
            if let Some(built) = build_file_index(&fsettings, &next_progress) {
                let _ = tx.send(built);
            }
        });
        self.file_index_rx = Some(rx);
    }
    fn show_prompt(&mut self, ctx: &egui::Context) {
        self.prompt_visible = true;
        self.search_mode = SearchMode::Commands;
        self.needs_focus = true;
        self.needs_reposition = true;
        self.status_error = None;
        self.status_info = None;
        self.sync_root_visibility(ctx, true);
        ctx.request_repaint();
    }

    fn prompt_bar_height(&self) -> f32 {
        (self.appearance.font_size * 1.65 + 14.0).ceil().max(40.0)
    }

    fn hide_prompt(&mut self, ctx: &egui::Context) {
        self.prompt_visible = false;
        self.selected_idx = None;
        self.update_window_size(ctx, self.appearance.width, self.prompt_bar_height());
        self.sync_root_visibility(ctx, false);
        self.status_info = None;
    }

    fn any_dialog_open(&self) -> bool {
        self.dialogs.show_command_list
            || self.dialogs.show_command_editor
            || self.dialogs.show_options
    }

    fn sync_root_visibility(&mut self, ctx: &egui::Context, focus_root: bool) {
        let should_be_visible = self.prompt_visible || self.any_dialog_open();
        if should_be_visible != self.root_visible {
            self.root_visible = should_be_visible;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(should_be_visible));
        }
        if focus_root && should_be_visible {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn update_window_size(&mut self, ctx: &egui::Context, width: f32, height: f32) {
        if (self.last_size.0 - width).abs() > 0.5 || (self.last_size.1 - height).abs() > 0.5 {
            self.last_size = (width, height);
            self.needs_reposition = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(width, height)));
        }
    }

    fn apply_prompt_position(&mut self, ctx: &egui::Context, win_size: egui::Vec2) {
        if !self.needs_reposition {
            return;
        }

        let margin = 16.0;
        let taskbar_margin = 48.0;
        let bar_h = self.prompt_bar_height();

        let target = if self.appearance.location == PromptLocation::Custom {
            self.appearance.custom_pos.map(|[x, y]| egui::pos2(x, y))
        } else if let Some(monitor) = ctx.input(|i| i.viewport().monitor_size) {
            use PromptLocation::*;
            let x = match self.appearance.location {
                TopLeft | CenterLeft | BottomLeft => margin,
                TopMiddle | CenterMiddle | BottomMiddle => {
                    ((monitor.x - win_size.x) * 0.5).max(0.0)
                }
                TopRight | CenterRight | BottomRight => (monitor.x - win_size.x - margin).max(0.0),
                Custom => margin,
            };
            let raw_y = match self.appearance.location {
                TopLeft | TopMiddle | TopRight => margin,
                CenterLeft | CenterMiddle | CenterRight => ((monitor.y - bar_h) * 0.42).max(0.0),
                BottomLeft | BottomMiddle | BottomRight => {
                    (monitor.y - win_size.y - taskbar_margin).max(0.0)
                }
                Custom => margin,
            };
            let max_y = (monitor.y - win_size.y - taskbar_margin).max(margin);
            let y = raw_y.min(max_y);
            Some(egui::pos2(x, y))
        } else {
            None
        };

        if let Some(pos) = target {
            self.needs_reposition = false;
            let needs_move = self.last_pos.map_or(true, |prev| {
                (prev.x - pos.x).abs() > 1.0 || (prev.y - pos.y).abs() > 1.0
            });
            if needs_move {
                self.last_pos = Some(pos);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            }
        }
    }

    fn dialog_viewport_builder(
        &mut self,
        ctx: &egui::Context,
        key: &'static str,
        title: &str,
        parent_id: ParentVpSlot,
        initial_size: egui::Vec2,
        min_size: egui::Vec2,
        allow_maximize: bool,
    ) -> egui::ViewportBuilder {
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_icon(self.app_icon.clone())
            .with_min_inner_size(min_size)
            .with_maximize_button(allow_maximize)
            .with_minimize_button(allow_maximize);
        if !self.dialogs.initialized_dialogs.contains(key) {
            self.dialogs.initialized_dialogs.insert(key);
            builder = builder.with_inner_size(initial_size);
            let parent_rect = parent_id
                .and_then(|id| ctx.input(|i| i.raw.viewports.get(&id).and_then(|v| v.outer_rect)))
                .or_else(|| ctx.input(|i| i.viewport().outer_rect));
            if let (Some(monitor), Some(parent)) =
                (ctx.input(|i| i.viewport().monitor_size), parent_rect)
            {
                let pad = 12.0;
                let x = (parent.center().x - initial_size.x * 0.5)
                    .clamp(pad, (monitor.x - initial_size.x - pad).max(pad));
                let y = (parent.center().y - initial_size.y * 0.5)
                    .clamp(pad, (monitor.y - initial_size.y - 48.0).max(pad));
                builder = builder.with_position(egui::pos2(x, y));
            }
        }
        builder
    }

    fn effective_file_query<'a>(&self, raw: &'a str) -> Option<&'a str> {
        let trimmed = raw.trim_start();
        if self.search_mode == SearchMode::Files {
            Some(trimmed)
        } else if let Some(rest) = trimmed
            .strip_prefix("f ")
            .or_else(|| trimmed.strip_prefix("F "))
        {
            Some(rest)
        } else {
            None
        }
    }

    fn filtered_matches(&mut self) -> IndexedVec {
        if let Some(file_q) = self
            .effective_file_query(&self.input_text)
            .map(str::to_owned)
        {
            if !self.settings.file_search.enabled || !self.settings.enable_suggestion_list {
                return Vec::new();
            }
            if file_q.trim().is_empty() {
                self.last_dispatched_file_q = Some(file_q);
                self.async_file_matches.clear();
                return Vec::new();
            }
            if self.last_dispatched_file_q.as_deref() != Some(file_q.as_str()) {
                self.last_dispatched_file_q = Some(file_q.clone());
                let next_gen = self.file_search_gen.fetch_add(1, Ordering::Relaxed) + 1;
                let _ = self
                    .file_search_tx
                    .send((next_gen, self.file_index.clone(), file_q));
            }
            return self.async_file_matches.clone();
        }
        self.last_dispatched_file_q = None;

        let key = (self.search_mode, self.input_text.clone());
        if self.cached_search_key.as_ref() == Some(&key) {
            return self.cached_matches.clone();
        }
        let computed = self.compute_filtered_matches();
        self.cached_search_key = Some(key);
        self.cached_matches = computed.clone();
        computed
    }

    fn compute_filtered_matches(&self) -> IndexedVec {
        let query = self.input_text.trim();
        if query.is_empty() || !self.settings.enable_suggestion_list {
            return Vec::new();
        }

        let q_lower = query.to_lowercase();
        let exact_learned = self.query_history.get(&q_lower);

        let mut scored: ScoredItemVec = self
            .command_index
            .iter()
            .filter_map(|item| {
                let target_lower = item.short_name.to_lowercase();

                let exact_hits = exact_learned
                    .and_then(|m| m.get(&target_lower))
                    .copied()
                    .unwrap_or(0);

                let prefix_hits: u32 = self
                    .query_history
                    .iter()
                    .filter(|(k, _)| k.starts_with(&q_lower) && k.as_str() != q_lower)
                    .filter_map(|(_, m)| m.get(&target_lower))
                    .sum();

                let learned_bonus = (exact_hits as i64) * 25_000 + (prefix_hits as i64) * 5_000;

                let short_score = fuzzy_score(query, &item.short_name);
                let full_score = fuzzy_score(query, &item.full_name).map(|s| s / 3);
                let base_score = match (short_score, full_score) {
                    (Some(a), Some(b)) => a.max(b),
                    (Some(a), None) => a,
                    (None, Some(b)) => b,
                    (None, None) if learned_bonus > 0 => 0,
                    (None, None) => return None,
                };

                let custom_bonus = if item.is_custom { 250 } else { 0 };
                let popularity_bonus = (item.run_count as i64) * 200;
                Some((
                    base_score + custom_bonus + popularity_bonus + learned_bonus,
                    item.clone(),
                ))
            })
            .collect();

        scored.sort_by(|(sa, a), (sb, b)| {
            sb.cmp(sa)
                .then_with(|| b.run_count.cmp(&a.run_count))
                .then_with(|| {
                    a.short_name
                        .to_lowercase()
                        .cmp(&b.short_name.to_lowercase())
                })
        });

        scored.into_iter().take(50).map(|(_, item)| item).collect()
    }

    fn run_and_close(&mut self, typed_query: &str, command_str: &str, ctx: &egui::Context) -> bool {
        match execute_input(
            command_str,
            &mut self.commands,
            &self.command_index,
            &self.settings,
        ) {
            Ok(()) => {
                record_query_selection(&mut self.query_history, typed_query, command_str);
                save_commands(&self.commands);
                self.needs_reindex = true;
                self.input_text.clear();
                self.selected_idx = None;
                self.hide_prompt(ctx);
                true
            }
            Err(e) => {
                self.status_error = Some(e.to_string());
                false
            }
        }
    }
}
impl eframe::App for RunppApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if self.needs_reindex {
            self.trigger_reindex();
        }
        if self.needs_file_reindex {
            self.trigger_file_reindex();
        }
        if let Some(rx) = &self.file_index_rx {
            if let Ok(built_files) = rx.try_recv() {
                self.file_index = Arc::new(built_files);
                self.file_index_rx = None;
                self.cached_search_key = None;
                self.last_dispatched_file_q = None;
            }
        }
        while let Ok((seq, items)) = self.file_search_rx.try_recv() {
            if seq == self.file_search_gen.load(Ordering::Relaxed) {
                self.async_file_matches = items;
                self.cached_search_key = None;
            }
        }

        while let Ok(ev) = self.update_rx.try_recv() {
            use crate::updater::UpdateEvent;
            self.dialogs.update_checking = false;
            self.dialogs.update_installing = false;
            let was_silent = std::mem::replace(&mut self.silent_update_check, false);
            match ev {
                UpdateEvent::UpToDate(ver) => {
                    self.dialogs.available_update = None;
                    self.dialogs.update_status = Some(format!(r#"Up to date (v{ver})"#));
                }
                UpdateEvent::Available(info) => {
                    let msg = format!(r#"Update available: {}"#, info.tag_name);
                    self.dialogs.update_status = Some(msg.clone());
                    self.dialogs.available_update = Some(info);
                    if was_silent {
                        self.status_info =
                            Some(format!(r#"{msg} — click here to install & restart"#));
                    }
                }
                UpdateEvent::Installed => {
                    self.quit_app();
                }
                UpdateEvent::Error(err) => {
                    if self
                        .status_info
                        .as_deref()
                        .is_some_and(|s| s.starts_with(r#"Downloading "#))
                    {
                        self.status_info = None;
                        self.status_error = Some(err.clone());
                    }
                    self.dialogs.update_status = Some(err);
                }
            }
        }

        let should_pause =
            self.dialogs.recording_hotkey.is_some() || self.dialogs.recording_cmd_hotkey;
        if should_pause && !self.hotkeys_paused {
            let _ = self._hotkey_manager.unregister(self._show_hotkey);
            let _ = self._hotkey_manager.unregister(self._exit_hotkey);
            for (hk, _) in &self.registered_cmd_hotkeys {
                let _ = self._hotkey_manager.unregister(*hk);
            }
            self.hotkeys_paused = true;
        } else if !should_pause && self.hotkeys_paused {
            let _ = self._hotkey_manager.register(self._show_hotkey);
            let _ = self._hotkey_manager.register(self._exit_hotkey);
            for (hk, _) in &self.registered_cmd_hotkeys {
                let _ = self._hotkey_manager.register(*hk);
            }
            self.hotkeys_paused = false;
        }

        if self.needs_hotkey_reload && !self.hotkeys_paused {
            self.reload_hotkeys();
        }

        if let Some(rx) = &self.index_rx {
            if let Ok(full_index) = rx.try_recv() {
                self.command_index = full_index;
                self.index_rx = None;
                self.cached_search_key = None;
            }
        }

        // 1. Poll Global Hotkeys
        while let Ok(event) = self.hotkey_rx.try_recv() {
            if event.state == global_hotkey::HotKeyState::Pressed {
                if event.id == self.show_hotkey_id {
                    self.show_prompt(&ctx);
                } else if event.id == self.exit_hotkey_id {
                    self.quit_app();
                } else if let Some((_, short_name)) = self
                    .registered_cmd_hotkeys
                    .iter()
                    .find(|(hk, _)| hk.id() == event.id)
                    .cloned()
                {
                    if execute_input(
                        &short_name,
                        &mut self.commands,
                        &self.command_index,
                        &self.settings,
                    )
                    .is_ok()
                    {
                        save_commands(&self.commands);
                        self.needs_reindex = true;
                    }
                }
            }
        }

        // 2. Poll System Tray & Context Menu Events
        while let Ok(event) = self.menu_rx.try_recv() {
            if event.id == self.menu_show_id {
                self.show_prompt(&ctx);
            } else if event.id == self.menu_new_cmd_id {
                self.dialogs.open_new_editor();
            } else if event.id == self.menu_edit_cmds_id {
                self.dialogs.initialized_dialogs.remove("command_list");
                self.dialogs.show_command_list = true;
            } else if event.id == self.menu_options_id {
                self.dialogs.initialized_dialogs.remove("options");
                self.dialogs.fitted_dialogs.remove("options");
                self.dialogs.show_options = true;
                self.dialogs.original_hotkeys = (
                    self.settings.show_hotkey.clone(),
                    self.settings.exit_hotkey.clone(),
                );
            } else if event.id == self.menu_update_id {
                self.dialogs.options_tab = crate::dialogs::OptionsTab::General;
                self.dialogs.initialized_dialogs.remove(r#"options"#);
                self.dialogs.fitted_dialogs.remove(r#"options"#);
                self.dialogs.show_options = true;
                self.dialogs.original_hotkeys = (
                    self.settings.show_hotkey.clone(),
                    self.settings.exit_hotkey.clone(),
                );
                if !self.dialogs.update_checking && !self.dialogs.update_installing {
                    self.silent_update_check = false;
                    self.dialogs.update_checking = true;
                    self.dialogs.update_status = None;
                    crate::updater::spawn_update_check(self.update_tx.clone());
                }
            } else if event.id == self.menu_exit_id {
                self.quit_app();
            }
        }

        self.sync_root_visibility(&ctx, false);
        ctx.request_repaint_after(std::time::Duration::from_millis(50));

        // 3. Render Secondary OS Viewports
        let list_vp_id = egui::ViewportId::from_hash_of("command_list_viewport");
        let editor_vp_id = egui::ViewportId::from_hash_of("command_editor_viewport");
        let options_vp_id = egui::ViewportId::from_hash_of("options_viewport");
        let color_vp_id = egui::ViewportId::from_hash_of("color_picker_viewport");

        if self.dialogs.show_command_list {
            let mut open = true;
            let [lw, lh] = self.appearance.command_list_size;
            let list_builder = self.dialog_viewport_builder(
                &ctx,
                "command_list",
                "Run++ — Custom Commands",
                None,
                egui::vec2(lw, lh),
                egui::vec2(420.0, 240.0),
                true,
            );

            ctx.show_viewport_immediate(list_vp_id, list_builder, |ui, _class| {
                let vp_ctx = ui.ctx().clone();
                if let Some(rect) = vp_ctx.input(|i| i.viewport().inner_rect) {
                    self.appearance.command_list_size = (rect.width(), rect.height()).into();
                }
                if vp_ctx.input(|i| i.viewport().close_requested()) {
                    open = false;
                }
                let child_open = self.dialogs.show_command_editor;
                ui.add_enabled_ui(!child_open, |ui| {
                    render_command_list_ui(
                        ui,
                        &mut self.commands,
                        &mut self.dialogs,
                        &mut self.needs_reindex,
                        &mut self.needs_hotkey_reload,
                    );
                });
                if child_open && vp_ctx.input(|i| i.pointer.any_click()) {
                    ctx.send_viewport_cmd_to(editor_vp_id, egui::ViewportCommand::Focus);
                }
            });
            if !open {
                save_config(&self.settings, &self.appearance);
                self.dialogs.initialized_dialogs.remove("command_list");
                self.dialogs.show_command_list = false;
            }
        }

        if self.dialogs.show_command_editor {
            let mut open = true;
            let editor_parent = self.dialogs.show_command_list.then_some(list_vp_id);
            let ed_builder = self.dialog_viewport_builder(
                &ctx,
                "command_editor",
                "Run++ — Command Editor",
                editor_parent,
                egui::vec2(480.0, 250.0),
                egui::vec2(380.0, 220.0),
                false,
            );

            ctx.show_viewport_immediate(editor_vp_id, ed_builder, |ui, _class| {
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    open = false;
                }
                let was_browsing = self.dialogs.browse_rx.is_some();
                render_command_editor_ui(
                    ui,
                    &mut self.commands,
                    &mut self.dialogs,
                    &mut self.needs_reindex,
                    &mut self.needs_hotkey_reload,
                );
                if was_browsing && self.dialogs.browse_rx.is_none() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            });
            if !open {
                self.dialogs.browse_rx = None;
                self.dialogs.recording_cmd_hotkey = false;
                self.dialogs.initialized_dialogs.remove("command_editor");
                self.dialogs.fitted_dialogs.remove("command_editor");
                self.dialogs.show_command_editor = false;
            }
        }

        if self.dialogs.show_options {
            let mut open = true;
            let opt_builder = self.dialog_viewport_builder(
                &ctx,
                "options",
                "Run++ — Options",
                None,
                egui::vec2(420.0, 340.0),
                egui::vec2(360.0, 260.0),
                false,
            );

            ctx.show_viewport_immediate(options_vp_id, opt_builder, |ui, _class| {
                let vp_ctx = ui.ctx().clone();
                if vp_ctx.input(|i| i.viewport().close_requested()) {
                    open = false;
                }
                let child_open = self.dialogs.active_color_picker.is_some();
                let is_file_indexing = self.file_index_progress.is_indexing.load(Ordering::Relaxed);
                let indexed_file_count = if is_file_indexing {
                    self.file_index_progress
                        .scanned_count
                        .load(Ordering::Relaxed)
                } else {
                    self.file_index.len()
                };
                ui.add_enabled_ui(!child_open, |ui| {
                    let mut trigger_update_check = false;
                    let mut trigger_update_install = false;
                    ui.add_enabled_ui(!child_open, |ui| {
                        render_options_ui(
                            ui,
                            &mut self.settings,
                            &mut self.appearance,
                            &mut self.dialogs,
                            &mut self.needs_reposition,
                            &mut self.needs_hotkey_reload,
                            &mut self.needs_reindex,
                            &mut self.needs_file_reindex,
                            &mut trigger_update_check,
                            &mut trigger_update_install,
                            indexed_file_count,
                            is_file_indexing,
                        );
                    });
                    if trigger_update_check
                        && !self.dialogs.update_checking
                        && !self.dialogs.update_installing
                    {
                        self.silent_update_check = false;
                        self.dialogs.update_checking = true;
                        self.dialogs.update_status = None;
                        crate::updater::spawn_update_check(self.update_tx.clone());
                    }
                    if trigger_update_install && !self.dialogs.update_installing {
                        if let Some(info) = self.dialogs.available_update.clone() {
                            self.dialogs.update_installing = true;
                            self.dialogs.update_status = None;
                            crate::updater::spawn_update_install(info, self.update_tx.clone());
                        }
                    }
                });
                if child_open && vp_ctx.input(|i| i.pointer.any_click()) {
                    ctx.send_viewport_cmd_to(color_vp_id, egui::ViewportCommand::Focus);
                }
            });
            if !open {
                let saved = load_config();
                self.settings = saved.settings;
                self.appearance = saved.appearance;
                self.dialogs.recording_hotkey = None;
                self.dialogs.options_error = None;
                self.dialogs.active_color_picker = None;
                self.dialogs.initialized_dialogs.remove("options");
                self.dialogs.fitted_dialogs.remove("options");
                self.dialogs.show_options = false;
            }
        }

        if let Some(target) = self.dialogs.active_color_picker {
            let title = match target {
                ColorTarget::Background => "Pick Background Color",
                ColorTarget::Text => "Pick Text Color",
                ColorTarget::Border => "Pick Border Color",
            };
            let mut open = true;
            let color_builder = self.dialog_viewport_builder(
                &ctx,
                "color_picker",
                title,
                Some(options_vp_id),
                egui::vec2(280.0, 340.0),
                egui::vec2(250.0, 310.0),
                false,
            );
            ctx.show_viewport_immediate(color_vp_id, color_builder, |ui, _class| {
                if ui
                    .ctx()
                    .input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))
                {
                    open = false;
                }
                render_color_picker_ui(ui, &mut self.appearance, &mut self.dialogs);
            });
            if !open {
                self.dialogs.initialized_dialogs.remove("color_picker");
                self.dialogs.fitted_dialogs.remove("color_picker");
                self.dialogs.active_color_picker = None;
            }
        }
        // 4. Handle Escape, Ctrl shortcuts, Up/Down, and Tab keys on the main prompt
        if self.prompt_visible && !self.any_dialog_open() {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if self.search_mode == SearchMode::Files {
                    self.search_mode = SearchMode::Commands;
                    self.selected_idx = None;
                    self.needs_focus = true;
                } else {
                    self.hide_prompt(&ctx);
                }
                return;
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::F)) {
                self.search_mode = match self.search_mode {
                    SearchMode::Commands => SearchMode::Files,
                    SearchMode::Files => SearchMode::Commands,
                };
                self.selected_idx = None;
                self.needs_focus = true;
            } else if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::N)) {
                self.dialogs.open_new_editor();
            } else if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::E)) {
                self.dialogs.initialized_dialogs.remove("command_list");
                self.dialogs.show_command_list = true;
            } else if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::O)) {
                self.dialogs.initialized_dialogs.remove("options");
                self.dialogs.fitted_dialogs.remove("options");
                self.dialogs.show_options = true;
                self.dialogs.original_hotkeys = (
                    self.settings.show_hotkey.clone(),
                    self.settings.exit_hotkey.clone(),
                );
            }
        }

        let matches = self.filtered_matches();
        let mut nav_changed = false;
        if self.prompt_visible && !self.any_dialog_open() && !matches.is_empty() {
            let down = ctx.input(|i| i.key_pressed(egui::Key::ArrowDown));
            let up = ctx.input(|i| i.key_pressed(egui::Key::ArrowUp));
            let tab = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
            nav_changed = down || up;
            if down {
                self.selected_idx = Some(match self.selected_idx {
                    None => 0,
                    Some(idx) => (idx + 1) % matches.len(),
                });
            } else if up {
                self.selected_idx = Some(match self.selected_idx {
                    None | Some(0) => matches.len() - 1,
                    Some(idx) => idx - 1,
                });
            } else if tab && self.settings.enable_auto_append {
                let target_idx = self.selected_idx.unwrap_or(0);
                if let Some(item) = matches.get(target_idx) {
                    self.input_text = item.short_name.clone();
                    self.selected_idx = Some(target_idx);
                    self.needs_focus = true;
                }
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::C)) {
                let target_idx = self.selected_idx.unwrap_or(0);
                if let Some(item) = matches.get(target_idx) {
                    copy_to_clipboard(&ctx, &item.full_name);
                    self.status_error = None;
                    self.status_info =
                        Some(format!("Copied: {}", truncate_middle(&item.full_name, 48)));
                }
            }
        } else {
            self.selected_idx = None;
        }

        let has_status = self.status_error.is_some() || self.status_info.is_some();
        let extra_error_height = if has_status { 34.0 } else { 0.0 };
        let visible_rows = matches.len().min(self.settings.suggestion_limit);
        let list_height = if visible_rows == 0 {
            0.0
        } else {
            (visible_rows as f32 * ROW_HEIGHT) + 14.0
        };
        let target_height = self.prompt_bar_height() + list_height + extra_error_height;
        self.update_window_size(&ctx, self.appearance.width, target_height);
        self.apply_prompt_position(&ctx, egui::vec2(self.appearance.width, target_height));

        // 5. Render the floating command bar + scrollable dropdown
        let [br, bg_g, bb] = self.appearance.bg_color;
        let [bdr, bdg, bdb] = self.appearance.border_color;
        let [fr, fg_g, fb] = self.appearance.fg_color;
        let bg = egui::Color32::from_rgba_unmultiplied(
            br,
            bg_g,
            bb,
            (self.appearance.opacity * 255.0) as u8,
        );
        let border = egui::Color32::from_rgb(bdr, bdg, bdb);
        let fg = egui::Color32::from_rgb(fr, fg_g, fb);
        let bar_frame = egui::Frame::NONE
            .fill(bg)
            .inner_margin(egui::Margin::symmetric(10, 8));
        let modal_open = self.any_dialog_open();
        let mut right_clicked = false;
        let in_file_mode = self.effective_file_query(&self.input_text).is_some();

        let panel_resp = egui::CentralPanel::default()
            .frame(bar_frame)
            .show(ui, |ui| {
                ui.add_enabled_ui(!modal_open, |ui| {
                    let input_row_h = (self.prompt_bar_height() - 22.0).max(22.0);
                    let response = ui
                        .allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), input_row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                let (grip_rect, grip) = ui.allocate_exact_size(
                                    egui::vec2(10.0, 18.0),
                                    egui::Sense::click_and_drag(),
                                );
                                let dot_color = fg.linear_multiply(0.45);
                                for col in 0..2 {
                                    for row in 0..3 {
                                        let center = egui::pos2(
                                            grip_rect.left() + 2.5 + (col as f32 * 4.5),
                                            grip_rect.top() + 3.0 + (row as f32 * 6.0),
                                        );
                                        ui.painter().circle_filled(center, 1.2, dot_color);
                                    }
                                }
                                let grip = grip
                                    .on_hover_cursor(egui::CursorIcon::Grab)
                                    .on_hover_text("Drag to move Run++");

                                if grip.drag_started() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                                }

                                if in_file_mode {
                                    let badge_bg = border.linear_multiply(0.35);
                                    egui::Frame::NONE
                                        .fill(badge_bg)
                                        .stroke(egui::Stroke::new(1.0, border))
                                        .corner_radius(4.0)
                                        .inner_margin(egui::Margin::symmetric(6, 2))
                                        .show(ui, |ui| {
                                            ui.colored_label(
                                                fg,
                                                egui::RichText::new("FILES").strong().size(11.5),
                                            );
                                        });
                                    ui.add_space(4.0);
                                }

                                let text_edit = egui::TextEdit::singleline(&mut self.input_text)
                                    .id_salt(r#"main_prompt_input"#)
                                    .desired_width(f32::INFINITY)
                                    .font(crate::models::resolve_prompt_font(&self.appearance))
                                    .text_color(fg)
                                    .frame(egui::Frame::NONE);

                                ui.add(text_edit)
                            },
                        )
                        .inner;

                    if self.search_mode == SearchMode::Commands {
                        if let Some(rest) = self
                            .input_text
                            .strip_prefix(r#"f "#)
                            .or_else(|| self.input_text.strip_prefix(r#"F "#))
                        {
                            self.search_mode = SearchMode::Files;
                            self.input_text = rest.to_string();
                            self.selected_idx = None;
                            self.needs_focus = true;
                        }
                    } else if self.input_text.is_empty()
                        && ui.input(|i| i.key_pressed(egui::Key::Backspace))
                    {
                        self.search_mode = SearchMode::Commands;
                        self.selected_idx = None;
                        self.needs_focus = true;
                    }

                    if response.secondary_clicked() {
                        right_clicked = true;
                    }
                    if self.needs_focus && !modal_open {
                        response.request_focus();
                        self.needs_focus = false;
                    }
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        if in_file_mode {
                            let target_idx = self.selected_idx.unwrap_or(0);
                            if let Some(item) = matches.get(target_idx) {
                                let reveal = ui.input(|i| i.modifiers.ctrl);
                                open_file_hit(&item.full_name, reveal);
                                self.input_text.clear();
                                self.search_mode = SearchMode::Commands;
                                self.selected_idx = None;
                                self.hide_prompt(&ctx);
                            } else {
                                response.request_focus();
                            }
                        } else {
                            let typed = self.input_text.clone();
                            let to_run = self
                                .selected_idx
                                .and_then(|idx| matches.get(idx))
                                .map(|item| item.short_name.clone())
                                .unwrap_or_else(|| typed.clone());
                            if !self.run_and_close(&typed, &to_run, &ctx) {
                                response.request_focus();
                            }
                        }
                    }
                    let hl_color = ensure_contrast(border, bg, fg);
                    let active_query = self
                        .effective_file_query(&self.input_text)
                        .unwrap_or(self.input_text.as_str())
                        .to_owned();
                    if !matches.is_empty() {
                        if response.changed() {
                            self.status_info = None;
                        }
                        ui.add_space(4.0);
                        ui.separator();
                        let max_name_chars = matches
                            .iter()
                            .map(|m| {
                                m.short_name.chars().count().min(28) + usize::from(m.is_custom) * 2
                            })
                            .max()
                            .unwrap_or(10);
                        let est_name_px = (max_name_chars as f32 * 8.2) + 24.0;
                        let left_col_w =
                            est_name_px.clamp(130.0, (ui.available_width() * 0.44).max(140.0));
                        let right_col_w = (ui.available_width() - left_col_w - 28.0).max(100.0);
                        let max_right_chars = ((right_col_w / 6.8) as usize).max(20);
                        let max_scroll_h = visible_rows as f32 * ROW_HEIGHT;
                        egui::ScrollArea::vertical()
                            .max_height(max_scroll_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (idx, item) in matches.iter().enumerate() {
                                    let is_selected = self.selected_idx == Some(idx);
                                    let row_bg = if is_selected {
                                        border.linear_multiply(0.45)
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    };
                                    let row_resp = egui::Frame::NONE
                                        .fill(row_bg)
                                        .corner_radius(4.0)
                                        .inner_margin(egui::Margin::symmetric(8, 3))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(left_col_w, 18.0),
                                                    egui::Layout::left_to_right(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.set_min_width(left_col_w);
                                                        let short_label =
                                                            truncate_middle(&item.short_name, 28);
                                                        let short_job = build_highlighted_job(
                                                            &short_label,
                                                            &active_query,
                                                            14.5,
                                                            fg,
                                                            hl_color,
                                                        );
                                                        ui.label(short_job);
                                                        if item.is_custom {
                                                            if in_file_mode {
                                                                ui.colored_label(hl_color, "/");
                                                            } else {
                                                                paint_star(ui, 12.0, hl_color);
                                                            }
                                                        }
                                                    },
                                                );
                                                ui.add_space(12.0);
                                                ui.allocate_ui_with_layout(
                                                    egui::vec2(right_col_w, 18.0),
                                                    egui::Layout::left_to_right(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.set_min_width(right_col_w);
                                                        let hint = truncate_middle(
                                                            &item.full_name,
                                                            max_right_chars,
                                                        );
                                                        let weak_fg =
                                                            ui.visuals().weak_text_color();
                                                        let hint_job = build_highlighted_job(
                                                            &hint,
                                                            &active_query,
                                                            12.5,
                                                            weak_fg,
                                                            hl_color,
                                                        );
                                                        ui.label(hint_job);
                                                    },
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click());
                                    if is_selected && nav_changed {
                                        row_resp.scroll_to_me(None);
                                    }
                                    if row_resp.clicked() {
                                        if in_file_mode {
                                            let reveal = ui.input(|i| i.modifiers.ctrl);
                                            open_file_hit(&item.full_name, reveal);
                                            self.input_text.clear();
                                            self.search_mode = SearchMode::Commands;
                                            self.selected_idx = None;
                                            self.hide_prompt(&ctx);
                                        } else {
                                            let typed = self.input_text.clone();
                                            self.run_and_close(&typed, &item.short_name, &ctx);
                                        }
                                    }
                                    row_resp.context_menu(|ui| {
                                        if ui.button("Copy Full Path / URL (Ctrl+C)").clicked() {
                                            copy_to_clipboard(&ctx, &item.full_name);
                                            self.status_error = None;
                                            self.status_info = Some(format!(
                                                "Copied: {}",
                                                truncate_middle(&item.full_name, 48)
                                            ));
                                            ui.close();
                                        }
                                        if ui.button("Copy Command / File Name").clicked() {
                                            copy_to_clipboard(&ctx, &item.short_name);
                                            self.status_error = None;
                                            self.status_info =
                                                Some(format!("Copied: {}", item.short_name));
                                            ui.close();
                                        }
                                        let path = std::path::Path::new(&item.full_name);
                                        if path.exists() {
                                            ui.separator();
                                            if ui.button("Open Containing Folder").clicked() {
                                                open_file_hit(&item.full_name, true);
                                                self.hide_prompt(&ctx);
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                            });
                    }
                    if in_file_mode
                        && self.file_index.is_empty()
                        && self.file_index_progress.is_indexing.load(Ordering::Relaxed)
                    {
                        ui.add_space(4.0);
                        ui.separator();
                        ui.weak(r#"Indexing local files in background..."#);
                    }
                    if self.status_error.is_some() || self.status_info.is_some() {
                        ui.add_space(4.0);
                        ui.separator();
                        if let Some(err) = &self.status_error {
                            ui.colored_label(egui::Color32::LIGHT_RED, err);
                        } else if let Some(info) = &self.status_info {
                            let is_update_banner = self.dialogs.available_update.is_some()
                                && info.starts_with(r#"Update available:"#);
                            if is_update_banner {
                                let resp = ui
                                    .add(
                                        egui::Label::new(
                                            egui::RichText::new(info).color(hl_color).underline(),
                                        )
                                        .sense(egui::Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if resp.clicked() && !self.dialogs.update_installing {
                                    if let Some(rel) = self.dialogs.available_update.clone() {
                                        self.dialogs.update_installing = true;
                                        self.dialogs.update_status = None;
                                        self.status_info = Some(format!(
                                            r#"Downloading {} & restarting..."#,
                                            rel.tag_name
                                        ));
                                        crate::updater::spawn_update_install(
                                            rel,
                                            self.update_tx.clone(),
                                        );
                                    }
                                }
                            } else {
                                ui.colored_label(hl_color, info);
                            }
                        }
                    }
                });
            })
            .response;
        if modal_open && ctx.input(|i| i.pointer.any_click()) {
            let top_vp = if self.dialogs.active_color_picker.is_some() {
                color_vp_id
            } else if self.dialogs.show_command_editor {
                editor_vp_id
            } else if self.dialogs.show_options {
                options_vp_id
            } else {
                list_vp_id
            };
            ctx.send_viewport_cmd_to(top_vp, egui::ViewportCommand::Focus);
        }
        if !modal_open {
            let alt_drag = ctx.input(|i| i.modifiers.alt && i.pointer.primary_down());
            if panel_resp.drag_started() || alt_drag {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if ctx.input(|i| i.pointer.any_released()) {
                if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                    let moved = self.last_pos.map_or(false, |prev| {
                        (prev.x - rect.min.x).abs() > 4.0 || (prev.y - rect.min.y).abs() > 4.0
                    });
                    if moved {
                        self.appearance.location = PromptLocation::Custom;
                        self.appearance.custom_pos = Some((rect.min.x, rect.min.y).into());
                        self.last_pos = Some(rect.min);
                        save_config(&self.settings, &self.appearance);
                    }
                }
            }
            if right_clicked || panel_resp.secondary_clicked() {
                if let Ok(handle) = frame.window_handle() {
                    if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                        unsafe {
                            self.context_menu
                                .show_context_menu_for_hwnd(win32.hwnd.get(), None);
                        }
                    }
                }
            }
        }
    }
}
fn open_file_hit(full_path: &str, reveal_in_folder: bool) {
    if reveal_in_folder {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let clean = full_path.trim().trim_matches('"');
            let _ = std::process::Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{clean}\""))
                .spawn();
            return;
        }
    }
    let _ = open::that(full_path);
}
fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let q_lower = query.to_lowercase();
    let c_lower = candidate.to_lowercase();
    if c_lower == q_lower {
        return Some(10_000);
    }
    let mut score: i64 = 0;
    if c_lower.starts_with(&q_lower) {
        score += 1_500;
    } else if c_lower.contains(&q_lower) {
        score += 700;
    }
    let orig_chars: CharVec = candidate.chars().collect();
    let mut q_iter = q_lower.chars().peekable();
    let mut prev_match_idx: Option<usize> = None;
    for (idx, ch) in c_lower.chars().enumerate() {
        if let Some(&target) = q_iter.peek() {
            if ch == target {
                q_iter.next();
                score += 40;
                if prev_match_idx == Some(idx.saturating_sub(1)) {
                    score += 65;
                }
                let is_boundary = idx == 0
                    || matches!(
                        orig_chars.get(idx.saturating_sub(1)),
                        Some(' ' | '-' | '_' | '.' | '\\' | '/')
                    )
                    || (orig_chars.get(idx).is_some_and(|c| c.is_uppercase())
                        && orig_chars
                            .get(idx.saturating_sub(1))
                            .is_some_and(|c| c.is_lowercase()));
                if is_boundary {
                    score += 80;
                }
                score -= idx as i64 * 2;
                prev_match_idx = Some(idx);
            }
        }
    }
    if q_iter.peek().is_none() {
        Some(score)
    } else {
        None
    }
}
fn find_fuzzy_indices(query: &str, candidate: &str) -> std::collections::HashSet<usize> {
    let mut indices = std::collections::HashSet::new();
    let q_lower = query.trim().to_lowercase();
    if q_lower.is_empty() {
        return indices;
    }
    let c_lower = candidate.to_lowercase();
    let q_chars: CharVec = q_lower.chars().collect();
    if let Some(byte_pos) = c_lower.find(&q_lower) {
        let char_start = c_lower[..byte_pos].chars().count();
        for offset in 0..q_chars.len() {
            indices.insert(char_start + offset);
        }
        return indices;
    }
    let orig_chars: CharVec = candidate.chars().collect();
    let lower_chars: CharVec = c_lower.chars().collect();
    let mut search_from = 0;
    for &target in &q_chars {
        let mut fallback = None;
        let mut chosen = None;
        for idx in search_from..lower_chars.len() {
            if lower_chars[idx] == target {
                if fallback.is_none() {
                    fallback = Some(idx);
                }
                let is_boundary = idx == 0
                    || matches!(
                        orig_chars.get(idx.saturating_sub(1)),
                        Some(' ' | '-' | '_' | '.' | '\\' | '/')
                    )
                    || (orig_chars.get(idx).is_some_and(|c| c.is_uppercase())
                        && orig_chars
                            .get(idx.saturating_sub(1))
                            .is_some_and(|c| c.is_lowercase()));
                if is_boundary {
                    chosen = Some(idx);
                    break;
                }
            }
        }
        if let Some(pos) = chosen.or(fallback) {
            indices.insert(pos);
            search_from = pos + 1;
        } else {
            indices.clear();
            return indices;
        }
    }
    indices
}
fn ensure_contrast(accent: egui::Color32, bg: egui::Color32, fg: egui::Color32) -> egui::Color32 {
    let lum =
        |c: egui::Color32| 0.299 * (c.r() as f32) + 0.587 * (c.g() as f32) + 0.114 * (c.b() as f32);
    if (lum(accent) - lum(bg)).abs() < 65.0 {
        if lum(bg) < 128.0 {
            egui::Color32::from_rgb(255, 210, 75)
        } else {
            egui::Color32::from_rgb(0, 90, 185)
        }
    } else {
        let _ = fg;
        accent
    }
}
fn build_highlighted_job(
    text: &str,
    query: &str,
    font_size: f32,
    base_color: egui::Color32,
    highlight_color: egui::Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let matched = find_fuzzy_indices(query, text);
    let normal_font = egui::FontId::proportional(font_size);
    let bold_font = egui::FontId::new(font_size, egui::FontFamily::Proportional);
    for (idx, ch) in text.chars().enumerate() {
        let is_hit = matched.contains(&idx);
        let mut fmt = egui::TextFormat {
            font_id: if is_hit {
                bold_font.clone()
            } else {
                normal_font.clone()
            },
            color: if is_hit { highlight_color } else { base_color },
            ..Default::default()
        };
        if is_hit {
            fmt.underline = egui::Stroke::new(1.5, highlight_color);
        }
        job.append(&ch.to_string(), 0.0, fmt);
    }
    job
}
fn copy_to_clipboard(ctx: &egui::Context, text: &str) {
    ctx.copy_text(text.to_string());
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn OpenClipboard(hwnd: isize) -> i32;
            fn EmptyClipboard() -> i32;
            fn SetClipboardData(format: u32, mem: isize) -> isize;
            fn CloseClipboard() -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalAlloc(flags: u32, bytes: usize) -> isize;
            fn GlobalLock(mem: isize) -> *mut u16;
            fn GlobalUnlock(mem: isize) -> i32;
        }
        const CF_UNICODETEXT: u32 = 13;
        const GMEM_MOVEABLE: u32 = 0x0002;
        let wide: Vec<u16> = OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let byte_len = wide.len() * std::mem::size_of::<u16>();
        unsafe {
            if OpenClipboard(0) != 0 {
                EmptyClipboard();
                let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
                if hmem != 0 {
                    let ptr = GlobalLock(hmem);
                    if !ptr.is_null() {
                        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                        GlobalUnlock(hmem);
                        SetClipboardData(CF_UNICODETEXT, hmem);
                    }
                }
                CloseClipboard();
            }
        }
    }
}
fn paint_star(ui: &mut egui::Ui, size: f32, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let c = rect.center();
    let r_out = size * 0.45;
    let r_in = size * 0.20;
    let mut pts = [egui::Pos2::ZERO; 10];
    for (i, pt) in pts.iter_mut().enumerate() {
        let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
        let r = if i % 2 == 0 { r_out } else { r_in };
        *pt = egui::pos2(c.x + r * angle.cos(), c.y + r * angle.sin());
    }
    for i in 0..10 {
        let tri = vec![c, pts[i], pts[(i + 1) % 10]];
        ui.painter()
            .add(egui::Shape::convex_polygon(tri, color, egui::Stroke::NONE));
    }
}
fn truncate_middle(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        return s.to_string();
    }
    let half = (max_chars.saturating_sub(3)) / 2;
    let start: String = s.chars().take(half).collect();
    let end: String = s.chars().skip(total - half).collect();
    format!("{start}...{end}")
}
