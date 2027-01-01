use crate::{
    indexer::IndexedItem,
    models::{AppSettings, CustomCommand, current_iso8601_timestamp},
};
use std::{path::Path, process::Command};

pub fn execute_input(
    input: &str,
    commands: &mut [CustomCommand],
    index: &[IndexedItem],
    settings: &AppSettings,
) -> anyhow::Result<()> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(());
    }

    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    let trigger = parts[0];
    let args = &parts[1..];

    // 1. Check user-defined custom commands first
    if let Some(cmd) = commands
        .iter_mut()
        .find(|c| c.short_name.eq_ignore_ascii_case(trigger))
    {
        cmd.run_count += 1;
        cmd.last_ran = Some(current_iso8601_timestamp());
        let target = format_args(&cmd.full_name, args);

        if is_shell_target(&target) {
            open::that(target)?;
            return Ok(());
        }

        // Keep console open for .bat/.cmd scripts when pause_console_apps is enabled
        #[cfg(target_os = "windows")]
        if settings.pause_console_apps
            && (target.to_ascii_lowercase().ends_with(".bat")
                || target.to_ascii_lowercase().ends_with(".cmd"))
        {
            let mut cmd_proc = Command::new("cmd.exe");
            cmd_proc.args(["/c", &target]);
            if let Some(ref raw_args) = cmd.arguments {
                cmd_proc.args(format_args(raw_args, args).split_whitespace());
            } else if !args.is_empty() {
                cmd_proc.args(args);
            }
            cmd_proc.args(["&&", "pause"]);
            if let Some(ref dir) = cmd.working_directory {
                if !dir.is_empty() {
                    cmd_proc.current_dir(dir);
                }
            }
            cmd_proc.spawn()?;
            return Ok(());
        }

        let mut proc = Command::new(&target);
        if let Some(ref raw_args) = cmd.arguments {
            let formatted = format_args(raw_args, args);
            proc.args(formatted.split_whitespace());
        } else if !args.is_empty() {
            proc.args(args);
        }

        if let Some(ref dir) = cmd.working_directory {
            if !dir.is_empty() {
                proc.current_dir(dir);
            }
        }

        proc.spawn()?;
        return Ok(());
    }

    // 2. Check indexed Start Menu / App Paths / PATH commands (matching full input or first token)
    if let Some(item) = index.iter().find(|i| {
        i.short_name.eq_ignore_ascii_case(trimmed) || i.short_name.eq_ignore_ascii_case(trigger)
    }) {
        if is_shell_target(&item.full_name) {
            open::that(&item.full_name)?;
        } else {
            Command::new(&item.full_name).args(args).spawn()?;
        }
        return Ok(());
    }

    // 3. Fallback: raw URL, file path, or system command
    if is_shell_target(trimmed) {
        open::that(trimmed)?;
    } else {
        Command::new(trigger).args(args).spawn()?;
    }

    Ok(())
}

fn is_shell_target(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.ends_with(".lnk")
        || lower.ends_with(".url")
        || lower.ends_with(".cpl")
        || Path::new(target).is_dir()
}

fn format_args(template: &str, args: &[&str]) -> String {
    let mut result = template.replace("{*}", &args.join(" "));
    for (i, arg) in args.iter().enumerate() {
        result = result.replace(&format!("{{{i}}}"), arg);
    }
    result
}
