use directories::ProjectDirs;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomCommand {
    pub short_name: String,
    pub full_name: String,
    pub arguments: Option<String>,
    pub hotkey: Option<String>,
    pub working_directory: Option<String>,
    pub last_ran: Option<String>,
    pub run_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PreloadSettings {
    pub start_menu: bool,
    pub all_users_start_menu: bool,
    pub recent_documents: bool,
    pub my_documents: bool,
    pub registry_app_paths: bool,
    pub path_executables: bool,
    pub common_windows_dirs: bool,
    pub control_panel_applets: bool,
}

impl Default for PreloadSettings {
    fn default() -> Self {
        Self {
            start_menu: true,
            all_users_start_menu: true,
            recent_documents: true,
            my_documents: true,
            registry_app_paths: true,
            path_executables: true,
            common_windows_dirs: true,
            control_panel_applets: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileSearchSettings {
    pub enabled: bool,
    pub index_all_local_drives: bool,
    pub custom_roots: StringVec,
    pub excluded_dirs: StringVec,
}

impl Default for FileSearchSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            index_all_local_drives: true,
            custom_roots: Vec::new(),
            excluded_dirs: vec![
                "$Recycle.Bin".into(),
                "System Volume Information".into(),
                "WinSxS".into(),
                "node_modules".into(),
                ".git".into(),
                "target".into(),
                "__pycache__".into(),
            ],
        }
    }
}

pub fn detect_local_drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLogicalDrives() -> u32;
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        const DRIVE_FIXED: u32 = 3;
        let mut drives = Vec::new();
        let mask = unsafe { GetLogicalDrives() };
        for i in 0..26u8 {
            if (mask & (1 << i)) != 0 {
                let letter = (b'A' + i) as char;
                let root_str = format!("{letter}:\\");
                let wide: Vec<u16> = root_str.encode_utf16().chain(std::iter::once(0)).collect();
                let dtype = unsafe { GetDriveTypeW(wide.as_ptr()) };
                if dtype == DRIVE_FIXED {
                    drives.push(PathBuf::from(root_str));
                }
            }
        }
        drives
    }
    #[cfg(not(windows))]
    {
        vec![PathBuf::from("/")]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub enable_suggestion_list: bool,
    pub enable_auto_append: bool,
    pub open_web_in_new_window: bool,
    pub pause_console_apps: bool,
    pub start_with_windows: bool,
    pub auto_check_updates: bool,
    pub suggestion_limit: usize,
    pub show_hotkey: String,
    pub exit_hotkey: String,
    pub preload: PreloadSettings,
    pub file_search: FileSearchSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            enable_suggestion_list: true,
            enable_auto_append: true,
            open_web_in_new_window: true,
            pause_console_apps: false,
            start_with_windows: is_start_with_windows_enabled(),
            auto_check_updates: true,
            suggestion_limit: 10,
            show_hotkey: r#"Alt + Space"#.into(),
            exit_hotkey: r#"Alt + Shift + X"#.into(),
            preload: PreloadSettings::default(),
            file_search: FileSearchSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PromptLocation {
    TopLeft,
    TopMiddle,
    TopRight,
    CenterLeft,
    #[default]
    CenterMiddle,
    CenterRight,
    BottomLeft,
    BottomMiddle,
    BottomRight,
    Custom,
}

impl PromptLocation {
    pub const ALL: [Self; 10] = [
        Self::TopLeft,
        Self::TopMiddle,
        Self::TopRight,
        Self::CenterLeft,
        Self::CenterMiddle,
        Self::CenterRight,
        Self::BottomLeft,
        Self::BottomMiddle,
        Self::BottomRight,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top Left",
            Self::TopMiddle => "Top Middle",
            Self::TopRight => "Top Right",
            Self::CenterLeft => "Center Left",
            Self::CenterMiddle => "Center Middle",
            Self::CenterRight => "Center Right",
            Self::BottomLeft => "Bottom Left",
            Self::BottomMiddle => "Bottom Middle",
            Self::BottomRight => "Bottom Right",
            Self::Custom => "Custom (Dragged)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub opacity: f32,
    pub width: f32,
    pub font_family: String,
    pub font_size: f32,
    pub bg_color: [u8; 3],
    pub fg_color: [u8; 3],
    pub border_color: [u8; 3],
    pub location: PromptLocation,
    pub custom_pos: Option<[f32; 2]>,
    pub command_list_size: [f32; 2],
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            opacity: 0.92,
            width: 420.0,
            font_family: "Sans-Serif".into(),
            font_size: 18.0,
            bg_color: (20, 20, 24).into(),
            fg_color: (255, 255, 255).into(),
            border_color: (0, 120, 215).into(),
            location: PromptLocation::CenterMiddle,
            custom_pos: None,
            command_list_size: (620.0, 380.0).into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FullConfig {
    pub settings: AppSettings,
    pub appearance: AppearanceSettings,
}

pub fn parse_hotkey(spec: &str) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    let mut key_code = None;

    for part in spec.split('+').map(|s| s.trim()) {
        match part.to_ascii_lowercase().as_str() {
            "alt" => mods |= Modifiers::ALT,
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "win" | "super" | "meta" => mods |= Modifiers::META,
            "space" => key_code = Some(Code::Space),
            "enter" | "return" => key_code = Some(Code::Enter),
            "tab" => key_code = Some(Code::Tab),
            "esc" | "escape" => key_code = Some(Code::Escape),
            "backspace" => key_code = Some(Code::Backspace),
            "insert" => key_code = Some(Code::Insert),
            "delete" | "del" => key_code = Some(Code::Delete),
            "home" => key_code = Some(Code::Home),
            "end" => key_code = Some(Code::End),
            "pageup" => key_code = Some(Code::PageUp),
            "pagedown" => key_code = Some(Code::PageDown),
            "up" | "arrowup" => key_code = Some(Code::ArrowUp),
            "down" | "arrowdown" => key_code = Some(Code::ArrowDown),
            "left" | "arrowleft" => key_code = Some(Code::ArrowLeft),
            "right" | "arrowright" => key_code = Some(Code::ArrowRight),
            "f1" => key_code = Some(Code::F1),
            "f2" => key_code = Some(Code::F2),
            "f3" => key_code = Some(Code::F3),
            "f4" => key_code = Some(Code::F4),
            "f5" => key_code = Some(Code::F5),
            "f6" => key_code = Some(Code::F6),
            "f7" => key_code = Some(Code::F7),
            "f8" => key_code = Some(Code::F8),
            "f9" => key_code = Some(Code::F9),
            "f10" => key_code = Some(Code::F10),
            "f11" => key_code = Some(Code::F11),
            "f12" => key_code = Some(Code::F12),
            s if s.len() == 1 => {
                key_code = match s.chars().next()? {
                    'a' => Some(Code::KeyA),
                    'b' => Some(Code::KeyB),
                    'c' => Some(Code::KeyC),
                    'd' => Some(Code::KeyD),
                    'e' => Some(Code::KeyE),
                    'f' => Some(Code::KeyF),
                    'g' => Some(Code::KeyG),
                    'h' => Some(Code::KeyH),
                    'i' => Some(Code::KeyI),
                    'j' => Some(Code::KeyJ),
                    'k' => Some(Code::KeyK),
                    'l' => Some(Code::KeyL),
                    'm' => Some(Code::KeyM),
                    'n' => Some(Code::KeyN),
                    'o' => Some(Code::KeyO),
                    'p' => Some(Code::KeyP),
                    'q' => Some(Code::KeyQ),
                    'r' => Some(Code::KeyR),
                    's' => Some(Code::KeyS),
                    't' => Some(Code::KeyT),
                    'u' => Some(Code::KeyU),
                    'v' => Some(Code::KeyV),
                    'w' => Some(Code::KeyW),
                    'x' => Some(Code::KeyX),
                    'y' => Some(Code::KeyY),
                    'z' => Some(Code::KeyZ),
                    '0' => Some(Code::Digit0),
                    '1' => Some(Code::Digit1),
                    '2' => Some(Code::Digit2),
                    '3' => Some(Code::Digit3),
                    '4' => Some(Code::Digit4),
                    '5' => Some(Code::Digit5),
                    '6' => Some(Code::Digit6),
                    '7' => Some(Code::Digit7),
                    '8' => Some(Code::Digit8),
                    '9' => Some(Code::Digit9),
                    _ => None,
                };
            }
            _ => {}
        }
    }

    let code = key_code?;
    let opt_mods = if mods.is_empty() { None } else { Some(mods) };
    Some(HotKey::new(opt_mods, code))
}

pub fn test_register_hotkey(spec: &str) -> Result<HotKey, String> {
    let hk = parse_hotkey(spec).ok_or_else(|| format!("Invalid hotkey format: '{spec}'"))?;
    let probe = global_hotkey::GlobalHotKeyManager::new()
        .map_err(|e| format!("Hotkey service unavailable: {e}"))?;
    probe
        .register(hk)
        .map_err(|_| format!("'{spec}' is reserved by Windows or another app."))?;
    let _ = probe.unregister(hk);
    Ok(hk)
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn unescape_xml(s: &str) -> String {
    s.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
}

fn extract_tag_raw(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&close)? + start;
    Some(unescape_xml(&block[start..end]))
}

fn extract_tag(block: &str, tag: &str) -> Option<String> {
    extract_tag_raw(block, tag).map(|s| s.trim().to_string())
}

pub fn export_commands_xml(commands: &[CustomCommand]) -> String {
    let mut out = String::from(
        r#"<?xml version="1.0" standalone="yes"?>
<CustomCommands xmlns="http://tempuri.org">
"#,
    );
    for cmd in commands {
        out.push_str("  <CustomCommand>\r\n");
        out.push_str(&format!(
            "    <ShortName>{}</ShortName>\r\n",
            escape_xml(&cmd.short_name)
        ));
        out.push_str(&format!(
            "    <FullName>{}</FullName>\r\n",
            escape_xml(&cmd.full_name)
        ));
        if let Some(args) = &cmd.arguments {
            if !args.is_empty() {
                out.push_str(&format!(
                    "    <Arguments>{}</Arguments>\r\n",
                    escape_xml(args)
                ));
            }
        }
        if let Some(hk) = &cmd.hotkey {
            if !hk.is_empty() {
                out.push_str(&format!("    <Hotkey>{}</Hotkey>\r\n", escape_xml(hk)));
            }
        }
        if let Some(dir) = &cmd.working_directory {
            if !dir.is_empty() {
                out.push_str(&format!(
                    "    <WorkingDirectory>{}</WorkingDirectory>\r\n",
                    escape_xml(dir)
                ));
            }
        }
        if let Some(last_ran) = &cmd.last_ran {
            if !last_ran.is_empty() {
                out.push_str(&format!(
                    "    <LastRan>{}</LastRan>\r\n",
                    escape_xml(last_ran)
                ));
            }
        }
        if cmd.run_count > 0 || cmd.last_ran.is_some() {
            out.push_str(&format!("    <RunCount>{}</RunCount>\r\n", cmd.run_count));
        }
        out.push_str("  </CustomCommand>\r\n");
    }
    out.push_str("</CustomCommands>\r\n");
    out
}

pub fn import_commands_xml(xml: &str) -> Result<Vec<CustomCommand>, String> {
    let mut imported = Vec::new();
    let mut rest = xml;
    while let Some(start_idx) = rest.find("<CustomCommand>") {
        let after_open = &rest[start_idx + "<CustomCommand>".len()..];
        let Some(end_idx) = after_open.find("</CustomCommand>") else {
            return Err("Malformed XML: unclosed <CustomCommand> tag.".into());
        };
        let block = &after_open[..end_idx];
        rest = &after_open[end_idx + "</CustomCommand>".len()..];
        let Some(short_name) = extract_tag(block, "ShortName") else {
            continue;
        };
        let Some(full_name) = extract_tag(block, "FullName") else {
            continue;
        };
        if short_name.is_empty() || full_name.is_empty() {
            continue;
        }
        let arguments = extract_tag_raw(block, "Arguments").filter(|s| !s.is_empty());
        let hotkey = extract_tag(block, "Hotkey").filter(|s| !s.is_empty());
        let working_directory = extract_tag(block, "WorkingDirectory").filter(|s| !s.is_empty());
        let last_ran = extract_tag(block, "LastRan").filter(|s| !s.is_empty());
        let run_count = extract_tag(block, "RunCount")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        imported.push(CustomCommand {
            short_name,
            full_name,
            arguments,
            hotkey,
            working_directory,
            last_ran,
            run_count,
        });
    }
    if imported.is_empty() {
        return Err("No valid <CustomCommand> entries found in XML file.".into());
    }
    Ok(imported)
}

pub fn config_dir() -> PathBuf {
    let dir = ProjectDirs::from("com", "runpp", "Runpp")
        .map(|p| p.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn load_commands() -> Vec<CustomCommand> {
    let path = config_dir().join("commands.json");
    if let Ok(data) = fs::read_to_string(&path) {
        if let Ok(cmds) = serde_json::from_str(&data) {
            return cmds;
        }
    }
    vec![
        CustomCommand {
            short_name: "g".into(),
            full_name: "google.com{*}".into(),
            ..Default::default()
        },
        CustomCommand {
            short_name: "np".into(),
            full_name: "notepad.exe".into(),
            ..Default::default()
        },
    ]
}

pub fn save_commands(commands: &[CustomCommand]) {
    let path = config_dir().join("commands.json");
    if let Ok(json) = serde_json::to_string_pretty(commands) {
        let _ = fs::write(path, json);
    }
}

pub fn load_config() -> FullConfig {
    let path = config_dir().join(r#"settings.json"#);
    let mut cfg = match fs::read_to_string(&path) {
        Ok(raw) => match serde_json::from_str(&raw) {
            Ok(parsed) => parsed,
            Err(err) => {
                eprintln!("Warning: failed to parse settings.json ({err}); backing up old file.");
                let _ = fs::copy(&path, path.with_extension(r#"json.bak"#));
                FullConfig::default()
            }
        },
        Err(_) => FullConfig::default(),
    };
    cfg.settings.start_with_windows = is_start_with_windows_enabled();
    cfg
}

pub fn save_config(settings: &AppSettings, appearance: &AppearanceSettings) {
    let path = config_dir().join("settings.json");
    let cfg = FullConfig {
        settings: settings.clone(),
        appearance: appearance.clone(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&cfg) {
        let _ = fs::write(path, json);
    }
}

pub type QueryTargetMap = std::collections::HashMap<String, u32>;
pub type QueryHistoryMap = std::collections::HashMap<String, QueryTargetMap>;

pub fn load_query_history() -> QueryHistoryMap {
    let path = config_dir().join("query_history.json");
    if let Ok(data) = fs::read_to_string(&path) {
        if let Ok(map) = serde_json::from_str(&data) {
            return map;
        }
    }
    QueryHistoryMap::new()
}

pub fn save_query_history(history: &QueryHistoryMap) {
    let path = config_dir().join("query_history.json");
    if let Ok(json) = serde_json::to_string_pretty(history) {
        let _ = fs::write(path, json);
    }
}

pub fn record_query_selection(
    history: &mut QueryHistoryMap,
    query: &str,
    selected_short_name: &str,
) {
    let q = query.trim().to_lowercase();
    let target = selected_short_name.trim().to_lowercase();
    if q.is_empty() || target.is_empty() || q == target {
        return;
    }
    let entry = history.entry(q).or_default();
    *entry.entry(target).or_insert(0) += 1;
    save_query_history(history);
}

pub type StringVec = Vec<String>;

pub fn available_font_choices() -> StringVec {
    let mut choices = vec!["Sans-Serif".to_string(), "Monospace".to_string()];
    let candidates = [
        ("Consolas", r"C:\Windows\Fonts\consola.ttf"),
        ("Cascadia Mono", r"C:\Windows\Fonts\CascadiaMono.ttf"),
        ("Segoe UI", r"C:\Windows\Fonts\segoeui.ttf"),
        ("Courier New", r"C:\Windows\Fonts\cour.ttf"),
        ("SF Mono", "/System/Library/Fonts/SFNSMono.ttf"),
        ("Menlo", "/System/Library/Fonts/Menlo.ttc"),
        (
            "DejaVu Sans Mono",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ),
        (
            "Liberation Mono",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        ),
    ];
    for (name, path) in candidates {
        if std::path::Path::new(path).exists() {
            choices.push(name.to_string());
        }
    }
    choices
}

pub fn load_custom_fonts(ctx: &eframe::egui::Context) {
    let mut fonts = eframe::egui::FontDefinitions::default();
    let candidates = [
        ("Consolas", r"C:\Windows\Fonts\consola.ttf"),
        ("Cascadia Mono", r"C:\Windows\Fonts\CascadiaMono.ttf"),
        ("Segoe UI", r"C:\Windows\Fonts\segoeui.ttf"),
        ("Courier New", r"C:\Windows\Fonts\cour.ttf"),
        ("SF Mono", "/System/Library/Fonts/SFNSMono.ttf"),
        ("Menlo", "/System/Library/Fonts/Menlo.ttc"),
        (
            "DejaVu Sans Mono",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ),
        (
            "Liberation Mono",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        ),
    ];
    for (name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                name.to_owned(),
                std::sync::Arc::new(eframe::egui::FontData::from_owned(bytes)),
            );
            fonts.families.insert(
                eframe::egui::FontFamily::Name(name.into()),
                vec![name.to_owned()],
            );
        }
    }
    ctx.set_fonts(fonts);
}

pub fn resolve_prompt_font(appearance: &AppearanceSettings) -> eframe::egui::FontId {
    let family = match appearance.font_family.as_str() {
        "Sans-Serif" => eframe::egui::FontFamily::Proportional,
        "Monospace" => eframe::egui::FontFamily::Monospace,
        custom => eframe::egui::FontFamily::Name(custom.into()),
    };
    eframe::egui::FontId::new(appearance.font_size, family)
}

pub fn read_from_clipboard() -> Option<String> {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn OpenClipboard(hwnd: isize) -> i32;
            fn GetClipboardData(format: u32) -> isize;
            fn CloseClipboard() -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalLock(mem: isize) -> *mut u16;
            fn GlobalUnlock(mem: isize) -> i32;
        }
        const CF_UNICODETEXT: u32 = 13;
        unsafe {
            if OpenClipboard(0) == 0 {
                return None;
            }
            let hmem = GetClipboardData(CF_UNICODETEXT);
            let result = if hmem != 0 {
                let ptr = GlobalLock(hmem);
                if !ptr.is_null() {
                    let mut len = 0;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    let text = String::from_utf16_lossy(slice);
                    GlobalUnlock(hmem);
                    Some(text)
                } else {
                    None
                }
            } else {
                None
            };
            CloseClipboard();
            result
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn current_iso8601_timestamp() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTimeWin {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[repr(C)]
        struct TimeZoneInfo {
            bias: i32,
            standard_name: [u16; 32],
            standard_date: SystemTimeWin,
            standard_bias: i32,
            daylight_name: [u16; 32],
            daylight_date: SystemTimeWin,
            daylight_bias: i32,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(st: *mut SystemTimeWin);
            fn GetTimeZoneInformation(tzi: *mut TimeZoneInfo) -> u32;
        }
        unsafe {
            let mut st = std::mem::zeroed::<SystemTimeWin>();
            GetLocalTime(&mut st);
            let mut tzi = std::mem::zeroed::<TimeZoneInfo>();
            let tz_id = GetTimeZoneInformation(&mut tzi);
            let total_bias_mins = match tz_id {
                1 => tzi.bias + tzi.standard_bias,
                2 => tzi.bias + tzi.daylight_bias,
                _ => tzi.bias,
            };
            let offset_mins = -total_bias_mins;
            let sign = if offset_mins >= 0 { '+' } else { '-' };
            let abs_mins = offset_mins.abs();
            let off_h = abs_mins / 60;
            let off_m = abs_mins % 60;
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{}{:02}:{:02}",
                st.year,
                st.month,
                st.day,
                st.hour,
                st.minute,
                st.second,
                st.milliseconds,
                sign,
                off_h,
                off_m
            )
        }
    }
    #[cfg(not(windows))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let days = secs / 86_400;
        let rem = secs % 86_400;
        let hour = rem / 3_600;
        let min = (rem % 3_600) / 60;
        let sec = rem % 60;
        let z = days as i64 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097) as u64;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = if month <= 2 { y + 1 } else { y };
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z")
    }
}

pub type WideU16Vec = Vec<u16>;

pub fn is_start_with_windows_enabled() -> bool {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        type Hkey = isize;
        const HKEY_CURRENT_USER: Hkey = -2147483647;
        const KEY_READ: u32 = 0x20019;
        const ERROR_SUCCESS: i32 = 0;

        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn RegOpenKeyExW(
                hkey: Hkey,
                sub_key: *const u16,
                options: u32,
                sam: u32,
                result: *mut Hkey,
            ) -> i32;
            fn RegQueryValueExW(
                hkey: Hkey,
                value_name: *const u16,
                reserved: *mut u32,
                val_type: *mut u32,
                data: *mut u8,
                data_len: *mut u32,
            ) -> i32;
            fn RegCloseKey(hkey: Hkey) -> i32;
        }

        let to_wide = |s: &str| -> WideU16Vec {
            OsStr::new(s)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        };

        let subkey = to_wide(r#"Software\Microsoft\Windows\CurrentVersion\Run"#);
        let val_name = to_wide(r#"Runpp"#);
        let mut hkey: Hkey = 0;
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) }
            != ERROR_SUCCESS
        {
            return false;
        }
        let mut byte_len = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                val_name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut byte_len,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        status == ERROR_SUCCESS && byte_len > 2
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_start_with_windows(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        type Hkey = isize;
        const HKEY_CURRENT_USER: Hkey = -2147483647;
        const KEY_SET_VALUE: u32 = 0x0002;
        const REG_SZ: u32 = 1;
        const ERROR_SUCCESS: i32 = 0;
        const ERROR_FILE_NOT_FOUND: i32 = 2;

        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn RegOpenKeyExW(
                hkey: Hkey,
                sub_key: *const u16,
                options: u32,
                sam: u32,
                result: *mut Hkey,
            ) -> i32;
            fn RegSetValueExW(
                hkey: Hkey,
                value_name: *const u16,
                reserved: u32,
                val_type: u32,
                data: *const u8,
                data_len: u32,
            ) -> i32;
            fn RegDeleteValueW(hkey: Hkey, value_name: *const u16) -> i32;
            fn RegCloseKey(hkey: Hkey) -> i32;
        }

        let to_wide = |s: &str| -> WideU16Vec {
            OsStr::new(s)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        };

        let subkey = to_wide(r#"Software\Microsoft\Windows\CurrentVersion\Run"#);
        let val_name = to_wide(r#"Runpp"#);
        let mut hkey: Hkey = 0;
        let open_res = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            )
        };
        if open_res != ERROR_SUCCESS {
            return Err(format!("Failed to open Windows Run key (code {open_res})."));
        }

        let res = if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Could not resolve executable path: {e}"))?;
            let quoted = format!(r#""{}""#, exe.to_string_lossy());
            let wide = to_wide(&quoted);
            let byte_len = (wide.len() * std::mem::size_of::<u16>()) as u32;
            unsafe {
                RegSetValueExW(
                    hkey,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide.as_ptr() as *const u8,
                    byte_len,
                )
            }
        } else {
            let del = unsafe { RegDeleteValueW(hkey, val_name.as_ptr()) };
            if del == ERROR_FILE_NOT_FOUND {
                ERROR_SUCCESS
            } else {
                del
            }
        };

        unsafe {
            RegCloseKey(hkey);
        }

        if res == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!(
                "Failed to update Windows startup entry (code {res})."
            ))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(())
    }
}
