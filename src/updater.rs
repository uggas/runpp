use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const GITHUB_LATEST_URL: &str = r#"https://api.github.com/repos/uggas/runpp/releases/latest"#;
pub const ASSET_NAME: &str = r#"runpp-windows-x86_64.exe"#;
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub download_url: String,
}

#[derive(Debug, Clone)]
pub enum UpdateEvent {
    UpToDate(String),
    Available(ReleaseInfo),
    Installed,
    Error(String),
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_exe_path(&exe);
        if old.exists() {
            let _ = fs::remove_file(old);
        }
    }
}

fn old_exe_path(exe: &Path) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(r#".old"#);
    PathBuf::from(os)
}

fn new_exe_path(exe: &Path) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(r#".new"#);
    PathBuf::from(os)
}

pub fn is_newer_version(remote: &str, local: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s.trim().trim_start_matches(['v', 'V']);
        let core = clean.split('-').next().unwrap_or(clean);
        let mut parts = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(remote) > parse(local)
}

pub fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let agent = ureq::Agent::new_with_defaults();
    let mut resp = agent
        .get(GITHUB_LATEST_URL)
        .header(r#"User-Agent"#, r#"runpp-updater"#)
        .header(r#"Accept"#, r#"application/vnd.github+json"#)
        .call()
        .map_err(|e| format!("Update check failed: {e}"))?;

    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Failed to read release response: {e}"))?;

    let release: GithubRelease =
        serde_json::from_str(&body).map_err(|e| format!("Invalid release metadata: {e}"))?;

    if !is_newer_version(&release.tag_name, CURRENT_VERSION) {
        return Ok(None);
    }

    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(ASSET_NAME))
        .ok_or_else(|| format!("Release {} is missing {ASSET_NAME}.", release.tag_name))?;

    Ok(Some(ReleaseInfo {
        tag_name: release.tag_name,
        download_url: asset.browser_download_url,
    }))
}

pub fn download_and_install(info: &ReleaseInfo) -> Result<(), String> {
    let exe =
        std::env::current_exe().map_err(|e| format!("Failed to locate current executable: {e}"))?;
    let new_path = new_exe_path(&exe);
    let old_path = old_exe_path(&exe);

    let agent = ureq::Agent::new_with_defaults();
    let mut resp = agent
        .get(&info.download_url)
        .header(r#"User-Agent"#, r#"runpp-updater"#)
        .call()
        .map_err(|e| format!("Failed to download update: {e}"))?;

    let mut reader = resp.body_mut().as_reader();
    let mut out_file =
        fs::File::create(&new_path).map_err(|e| format!("Failed to stage update binary: {e}"))?;
    std::io::copy(&mut reader, &mut out_file)
        .map_err(|e| format!("Failed while writing update: {e}"))?;
    drop(out_file);

    if old_path.exists() {
        let _ = fs::remove_file(&old_path);
    }

    fs::rename(&exe, &old_path).map_err(|e| format!("Failed to move running executable: {e}"))?;

    if let Err(err) = fs::rename(&new_path, &exe) {
        let _ = fs::rename(&old_path, &exe);
        return Err(format!("Failed to activate updated executable: {err}"));
    }

    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("Updated binary installed, but relaunch failed: {e}"))?;

    Ok(())
}

pub fn spawn_update_check(tx: std::sync::mpsc::Sender<UpdateEvent>) {
    std::thread::spawn(move || {
        let ev = match check_latest_release() {
            Ok(Some(info)) => UpdateEvent::Available(info),
            Ok(None) => UpdateEvent::UpToDate(CURRENT_VERSION.to_string()),
            Err(err) => UpdateEvent::Error(err),
        };
        let _ = tx.send(ev);
    });
}

pub fn spawn_update_install(info: ReleaseInfo, tx: std::sync::mpsc::Sender<UpdateEvent>) {
    std::thread::spawn(move || {
        let ev = match download_and_install(&info) {
            Ok(()) => UpdateEvent::Installed,
            Err(err) => UpdateEvent::Error(err),
        };
        let _ = tx.send(ev);
    });
}
