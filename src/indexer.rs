use crate::models::{AppSettings, CustomCommand};
use std::{
    collections::HashSet,
    env,
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct IndexedItem {
    pub short_name: String,
    pub full_name: String,
    pub run_count: u32,
    pub is_custom: bool,
}

pub fn build_command_index(
    custom_commands: &[CustomCommand],
    settings: &AppSettings,
) -> Vec<IndexedItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let pre = &settings.preload;

    // 1. Custom commands always take highest priority
    for cmd in custom_commands {
        let key = cmd.short_name.to_lowercase();
        if seen.insert(key) {
            items.push(IndexedItem {
                short_name: cmd.short_name.clone(),
                full_name: cmd.full_name.clone(),
                run_count: cmd.run_count,
                is_custom: true,
            });
        }
    }

    // 2. Windows-specific sources
    #[cfg(target_os = "windows")]
    {
        if pre.start_menu || pre.all_users_start_menu {
            index_windows_start_menu(
                &mut items,
                &mut seen,
                pre.start_menu,
                pre.all_users_start_menu,
            );
        }
        if pre.recent_documents {
            index_recent_documents(&mut items, &mut seen);
        }
        if pre.my_documents {
            index_my_documents(&mut items, &mut seen);
        }
        if pre.registry_app_paths {
            index_windows_app_paths(&mut items, &mut seen);
        }
        if pre.common_windows_dirs {
            index_common_windows_dirs(&mut items, &mut seen);
        }
        if pre.control_panel_applets {
            index_control_panel_applets(&mut items, &mut seen);
        }
    }

    // 3. Executables in system PATH (cross-platform)
    if pre.path_executables {
        index_path_executables(&mut items, &mut seen);
    }

    items.sort_by(|a, b| {
        b.run_count
            .cmp(&a.run_count)
            .then_with(|| b.is_custom.cmp(&a.is_custom))
            .then_with(|| {
                a.short_name
                    .to_lowercase()
                    .cmp(&b.short_name.to_lowercase())
            })
    });

    items
}

#[cfg(target_os = "windows")]
fn index_windows_start_menu(
    items: &mut Vec<IndexedItem>,
    seen: &mut HashSet<String>,
    include_user: bool,
    include_all_users: bool,
) {
    let mut roots = Vec::new();
    if include_user {
        if let Ok(appdata) = env::var("APPDATA") {
            roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
    }
    if include_all_users {
        if let Ok(programdata) = env::var("PROGRAMDATA") {
            roots.push(PathBuf::from(programdata).join(r"Microsoft\Windows\Start Menu\Programs"));
        }
    }

    for root in roots {
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(root).into_iter().filter_map(Result::ok) {
            let path = entry.path();
            if path.is_file() {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url") {
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            if seen.insert(stem.to_lowercase()) {
                                items.push(IndexedItem {
                                    short_name: stem.to_string(),
                                    full_name: path.to_string_lossy().into_owned(),
                                    run_count: 0,
                                    is_custom: false,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn index_recent_documents(items: &mut Vec<IndexedItem>, seen: &mut HashSet<String>) {
    let Ok(appdata) = env::var("APPDATA") else {
        return;
    };
    let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Recent");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if seen.insert(stem.to_lowercase()) {
                    items.push(IndexedItem {
                        short_name: stem.to_string(),
                        full_name: path.to_string_lossy().into_owned(),
                        run_count: 0,
                        is_custom: false,
                    });
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn index_my_documents(items: &mut Vec<IndexedItem>, seen: &mut HashSet<String>) {
    let Ok(profile) = env::var("USERPROFILE") else {
        return;
    };
    let docs = PathBuf::from(profile).join("Documents");
    let Ok(entries) = std::fs::read_dir(docs) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name.is_empty() || name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let label = if path.is_dir() {
            name
        } else {
            path.file_stem().and_then(|s| s.to_str()).unwrap_or(name)
        };
        if seen.insert(label.to_lowercase()) {
            items.push(IndexedItem {
                short_name: label.to_string(),
                full_name: path.to_string_lossy().into_owned(),
                run_count: 0,
                is_custom: false,
            });
        }
    }
}

#[cfg(target_os = "windows")]
fn index_common_windows_dirs(items: &mut Vec<IndexedItem>, seen: &mut HashSet<String>) {
    if let Ok(profile) = env::var("USERPROFILE") {
        let base = PathBuf::from(&profile);
        for folder in ["Desktop", "Downloads", "Documents", "Pictures", "Videos"] {
            let p = base.join(folder);
            if p.is_dir() && seen.insert(folder.to_lowercase()) {
                items.push(IndexedItem {
                    short_name: folder.to_string(),
                    full_name: p.to_string_lossy().into_owned(),
                    run_count: 0,
                    is_custom: false,
                });
            }
        }
    }
    for (alias, var_name) in [
        ("AppData", "APPDATA"),
        ("LocalAppData", "LOCALAPPDATA"),
        ("Temp", "TEMP"),
        ("ProgramFiles", "ProgramFiles"),
        ("ProgramData", "PROGRAMDATA"),
    ] {
        if let Ok(val) = env::var(var_name) {
            if seen.insert(alias.to_lowercase()) {
                items.push(IndexedItem {
                    short_name: alias.to_string(),
                    full_name: val,
                    run_count: 0,
                    is_custom: false,
                });
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn index_control_panel_applets(items: &mut Vec<IndexedItem>, seen: &mut HashSet<String>) {
    let win_dir = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let sys32 = PathBuf::from(win_dir).join("System32");
    let Ok(entries) = std::fs::read_dir(sys32) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("cpl"))
        {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if seen.insert(stem.to_lowercase()) {
                    items.push(IndexedItem {
                        short_name: stem.to_string(),
                        full_name: path.to_string_lossy().into_owned(),
                        run_count: 0,
                        is_custom: false,
                    });
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn index_windows_app_paths(items: &mut Vec<IndexedItem>, seen: &mut HashSet<String>) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    type Hkey = isize;
    const HKEY_CURRENT_USER: Hkey = -2147483647;
    const HKEY_LOCAL_MACHINE: Hkey = -2147483646;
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
        fn RegEnumKeyExW(
            hkey: Hkey,
            index: u32,
            name: *mut u16,
            name_len: *mut u32,
            reserved: *mut u32,
            class: *mut u16,
            class_len: *mut u32,
            last_write: *mut u64,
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

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn expand_env_vars(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut rest = input;
        while let Some(start) = rest.find('%') {
            out.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            if let Some(end) = after.find('%') {
                let var_name = &after[..end];
                if !var_name.is_empty() {
                    if let Ok(val) = env::var(var_name) {
                        out.push_str(&val);
                        rest = &after[end + 1..];
                        continue;
                    }
                }
                out.push('%');
                out.push_str(var_name);
                out.push('%');
                rest = &after[end + 1..];
            } else {
                out.push('%');
                out.push_str(after);
                return out;
            }
        }
        out.push_str(rest);
        out
    }

    let subkey_wide = to_wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths");
    let empty_wide = to_wide("");

    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut parent_key: Hkey = 0;
        if unsafe { RegOpenKeyExW(root, subkey_wide.as_ptr(), 0, KEY_READ, &mut parent_key) }
            != ERROR_SUCCESS
        {
            continue;
        }

        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 260];
            let mut name_len = name_buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    parent_key,
                    idx,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            idx += 1;

            let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let sub_wide = to_wide(&sub_name);
            let mut app_key: Hkey = 0;
            if unsafe { RegOpenKeyExW(parent_key, sub_wide.as_ptr(), 0, KEY_READ, &mut app_key) }
                != ERROR_SUCCESS
            {
                continue;
            }

            let mut byte_len = 0u32;
            let mut val_type = 0u32;
            let q1 = unsafe {
                RegQueryValueExW(
                    app_key,
                    empty_wide.as_ptr(),
                    std::ptr::null_mut(),
                    &mut val_type,
                    std::ptr::null_mut(),
                    &mut byte_len,
                )
            };

            if q1 == ERROR_SUCCESS && byte_len >= 2 {
                let mut raw_bytes = vec![0u8; byte_len as usize];
                let q2 = unsafe {
                    RegQueryValueExW(
                        app_key,
                        empty_wide.as_ptr(),
                        std::ptr::null_mut(),
                        &mut val_type,
                        raw_bytes.as_mut_ptr(),
                        &mut byte_len,
                    )
                };
                if q2 == ERROR_SUCCESS {
                    let u16_slice: Vec<u16> = raw_bytes
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .take_while(|&w| w != 0)
                        .collect();
                    let raw_target = String::from_utf16_lossy(&u16_slice);
                    let cleaned = expand_env_vars(raw_target.trim().trim_matches('"'));
                    let target_path = Path::new(&cleaned);

                    if !cleaned.is_empty() && target_path.is_file() {
                        let stem = Path::new(&sub_name)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&sub_name);
                        if seen.insert(stem.to_lowercase()) {
                            items.push(IndexedItem {
                                short_name: stem.to_string(),
                                full_name: cleaned,
                                run_count: 0,
                                is_custom: false,
                            });
                        }
                    }
                }
            }

            unsafe {
                RegCloseKey(app_key);
            }
        }

        unsafe {
            RegCloseKey(parent_key);
        }
    }
}

fn index_path_executables(items: &mut Vec<IndexedItem>, seen: &mut HashSet<String>) {
    let Some(path_var) = env::var_os("PATH") else {
        return;
    };

    for dir in env::split_paths(&path_var) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_file() && is_runnable(&path) {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if seen.insert(stem.to_lowercase()) {
                        items.push(IndexedItem {
                            short_name: stem.to_string(),
                            full_name: path.to_string_lossy().into_owned(),
                            run_count: 0,
                            is_custom: false,
                        });
                    }
                }
            }
        }
    }
}

fn is_runnable(path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "exe" | "bat" | "cmd" | "com" | "msc"
                )
            })
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
}
