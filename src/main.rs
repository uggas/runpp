#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod dialogs;
mod file_indexer;
mod indexer;
mod models;
mod runner;
mod updater;

use app::RunppApp;
use eframe::egui;
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager,
    hotkey::{Code, HotKey, Modifiers},
};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use std::sync::Arc;
use tray_icon::{Icon, TrayIconBuilder};

pub fn create_icon_rgba() -> (Vec<u8>, u32, u32) {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];

    let set_px = |buf: &mut [u8], x: usize, y: usize, r: u8, g: u8, b: u8, a: u8| {
        if x < size && y < size {
            let idx = (y * size + x) * 4;
            buf[idx] = r;
            buf[idx + 1] = g;
            buf[idx + 2] = b;
            buf[idx + 3] = a;
        }
    };

    for y in 0..size {
        for x in 0..size {
            let in_corner = (x < 4 && y < 4 && (x + y < 4))
                || (x >= size - 4 && y < 4 && ((size - 1 - x) + y < 4))
                || (x < 4 && y >= size - 4 && (x + (size - 1 - y) < 4))
                || (x >= size - 4 && y >= size - 4 && ((size - 1 - x) + (size - 1 - y) < 4));
            if !in_corner {
                set_px(&mut rgba, x, y, 0, 120, 215, 255);
            }
        }
    }

    for i in 0..7 {
        for thickness in 0..3 {
            set_px(&mut rgba, 6 + i + thickness, 9 + i, 255, 255, 255, 255);
            set_px(&mut rgba, 6 + i + thickness, 21 - i, 255, 255, 255, 255);
        }
    }

    for d in 0..7 {
        set_px(&mut rgba, 20 + d, 15, 255, 110, 64, 255);
        set_px(&mut rgba, 20 + d, 16, 255, 110, 64, 255);
        set_px(&mut rgba, 23, 12 + d, 255, 110, 64, 255);
        set_px(&mut rgba, 24, 12 + d, 255, 110, 64, 255);
    }

    (rgba, size as u32, size as u32)
}

fn main() -> eframe::Result<()> {
    updater::cleanup_old_binary();
    let initial_cfg = models::load_config();

    let hotkey_manager = GlobalHotKeyManager::new().expect("Failed to init hotkey manager");
    let show_hotkey = models::parse_hotkey(&initial_cfg.settings.show_hotkey)
        .unwrap_or_else(|| HotKey::new(Some(Modifiers::ALT), Code::Space));
    let exit_hotkey = models::parse_hotkey(&initial_cfg.settings.exit_hotkey)
        .unwrap_or_else(|| HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyX));

    let _ = hotkey_manager.register(show_hotkey);
    let _ = hotkey_manager.register(exit_hotkey);

    let tray_menu = Menu::new();
    let show_item = MenuItem::new("Show Run++", true, None);
    let new_cmd_item = MenuItem::new("New Command... (Ctrl+N)", true, None);
    let edit_cmds_item = MenuItem::new("Edit Commands... (Ctrl+E)", true, None);
    let options_item = MenuItem::new(r#"Options... (Ctrl+O)"#, true, None);
    let update_item = MenuItem::new(r#"Check for Updates..."#, true, None);
    let exit_item = MenuItem::new(r#"Exit"#, true, None);

    let _ = tray_menu.append(&show_item);
    let _ = tray_menu.append(&PredefinedMenuItem::separator());
    let _ = tray_menu.append(&new_cmd_item);
    let _ = tray_menu.append(&edit_cmds_item);
    let _ = tray_menu.append(&PredefinedMenuItem::separator());
    let _ = tray_menu.append(&options_item);
    let _ = tray_menu.append(&update_item);
    let _ = tray_menu.append(&PredefinedMenuItem::separator());
    let _ = tray_menu.append(&exit_item);

    let (rgba, width, height) = create_icon_rgba();
    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu.clone()))
        .with_tooltip("Run++")
        .with_icon(Icon::from_rgba(rgba.clone(), width, height).expect("valid tray icon"))
        .build()
        .expect("Failed to create tray icon");

    let app_icon = Arc::new(egui::IconData {
        rgba,
        width,
        height,
    });

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(egui::vec2(initial_cfg.appearance.width, 44.0))
            .with_icon(app_icon.clone())
            .with_decorations(false)
            .with_taskbar(false),
        ..Default::default()
    };

    let (hk_tx, hk_rx) = std::sync::mpsc::channel();
    let (menu_tx, menu_rx) = std::sync::mpsc::channel();

    eframe::run_native(
        "Run++",
        native_options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            models::load_custom_fonts(&cc.egui_ctx);

            let wake_hk = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                while let Ok(ev) = GlobalHotKeyEvent::receiver().recv() {
                    let _ = hk_tx.send(ev);
                    wake_hk.request_repaint();
                }
            });

            let wake_menu = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                while let Ok(ev) = MenuEvent::receiver().recv() {
                    let _ = menu_tx.send(ev);
                    wake_menu.request_repaint();
                }
            });

            Ok(Box::new(RunppApp::new(
                hotkey_manager,
                show_hotkey,
                exit_hotkey,
                hk_rx,
                menu_rx,
                tray_icon,
                app_icon,
                tray_menu,
                show_item.id().clone(),
                new_cmd_item.id().clone(),
                edit_cmds_item.id().clone(),
                options_item.id().clone(),
                update_item.id().clone(),
                exit_item.id().clone(),
            )))
        }),
    )
}
