#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use citelens::storage::WorkspaceStore;
use citelens::ui::app::CiteLensApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let storage_dir = WorkspaceStore::default_storage_dir();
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
