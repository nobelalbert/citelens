#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use chrono::Utc;
use citelens::storage::WorkspaceStore;
use citelens::ui::app::CiteLensApp;
use eframe::egui;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

fn install_crash_logger(storage_dir: PathBuf) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let timestamp = Utc::now().to_rfc3339();
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let location = panic_info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let message = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };

        let _ = fs::create_dir_all(&storage_dir);
        let log_path = storage_dir.join("crash.log");
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = writeln!(
                file,
                "[{timestamp}] PANIC on thread '{thread_name}' at {location}: {message}"
            );
            let _ = file.flush();
        }

        default_hook(panic_info);
    }));
}

fn main() -> eframe::Result<()> {
    let storage_dir = WorkspaceStore::default_storage_dir();
    install_crash_logger(storage_dir.clone());

    let store = WorkspaceStore::open(&storage_dir);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CiteLens — Scholarly Question & Journal Workspace")
            .with_inner_size([1340.0, 840.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "CiteLens",
        options,
        Box::new(move |_cc| Ok(Box::new(CiteLensApp::new(store)))),
    )
}
