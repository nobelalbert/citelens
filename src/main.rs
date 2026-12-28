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

fn build_window_icon() -> egui::IconData {
    const SIZE: u32 = 64;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];

    let blend = |dst: &mut [u8; 4], src: [u8; 3], alpha: f32| {
        let a = alpha.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let dst_a = dst[3] as f32 / 255.0;
        let out_a = a + dst_a * (1.0 - a);
        if out_a <= 0.0 {
            return;
        }
        for c in 0..3 {
            let s = src[c] as f32;
            let d = dst[c] as f32;
            dst[c] = ((s * a + d * dst_a * (1.0 - a)) / out_a).round() as u8;
        }
        dst[3] = (out_a * 255.0).round() as u8;
    };

    let sd_round_rect = |px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32| -> f32 {
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let qx = (px - cx).abs() - (w * 0.5 - r);
        let qy = (py - cy).abs() - (h * 0.5 - r);
        let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        let inside = qx.max(qy).min(0.0);
        outside + inside - r
    };

    let sd_segment = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let pax = px - ax;
        let pay = py - ay;
        let bax = bx - ax;
        let bay = by - ay;
        let denom = bax * bax + bay * bay;
        let t = if denom > 0.0 {
            ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
        } else {
            0.0
        };
        ((pax - bax * t).powi(2) + (pay - bay * t).powi(2)).sqrt()
    };

    // Scale 1 pixel in 64x64 to 0.5 units in 32x32 design space
    let aa = 0.5_f32;
    for py_i in 0..SIZE {
        for px_i in 0..SIZE {
            let x = (px_i as f32 + 0.5) * (32.0 / SIZE as f32);
            let y = (py_i as f32 + 0.5) * (32.0 / SIZE as f32);
            let mut pixel = [0u8; 4];

            // Dark navy rounded square (#0e141f)
            let d_bg = sd_round_rect(x, y, 0.5, 0.5, 31.0, 31.0, 7.5);
            blend(&mut pixel, [0x0e, 0x14, 0x1f], (0.5 - d_bg / aa).clamp(0.0, 1.0));

            // Subtle slate rim (#475569)
            let d_rim = d_bg.abs() - 0.375;
            blend(
                &mut pixel,
                [0x47, 0x55, 0x69],
                (0.5 - d_rim / aa).clamp(0.0, 1.0) * 0.32,
            );

            // Warm amber highlight bar (#f59e0b)
            let d_amber = sd_round_rect(x, y, 5.5, 7.5, 13.0, 3.2, 1.6);
            blend(&mut pixel, [0xf5, 0x9e, 0x0b], (0.5 - d_amber / aa).clamp(0.0, 1.0));

            // Muted slate text lines (#94a3b8 and #64748b)
            let d_l1 = sd_round_rect(x, y, 5.5, 13.4, 9.5, 2.5, 1.25);
            blend(&mut pixel, [0x94, 0xa3, 0xb8], (0.5 - d_l1 / aa).clamp(0.0, 1.0));

            let d_l2 = sd_round_rect(x, y, 5.5, 18.5, 6.8, 2.5, 1.25);
            blend(&mut pixel, [0x64, 0x74, 0x8b], (0.5 - d_l2 / aa).clamp(0.0, 1.0));

            // Sky-blue magnifying glass (#38bdf8)
            let dist_c = ((x - 19.6).powi(2) + (y - 18.6).powi(2)).sqrt();
            let d_lens_fill = dist_c - 5.8;
            blend(
                &mut pixel,
                [0x38, 0xbd, 0xf8],
                (0.5 - d_lens_fill / aa).clamp(0.0, 1.0) * 0.11,
            );
            let d_ring = (dist_c - 5.8).abs() - 1.1;
            let d_handle = sd_segment(x, y, 23.8, 22.8, 27.3, 26.3) - 1.1;
            let d_glass = d_ring.min(d_handle);
            blend(&mut pixel, [0x38, 0xbd, 0xf8], (0.5 - d_glass / aa).clamp(0.0, 1.0));

            let idx = ((py_i * SIZE + px_i) * 4) as usize;
            rgba[idx..idx + 4].copy_from_slice(&pixel);
        }
    }

    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

fn main() -> eframe::Result<()> {
    let storage_dir = WorkspaceStore::default_storage_dir();
    install_crash_logger(storage_dir.clone());

    let store = WorkspaceStore::open(&storage_dir);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CiteLens — Scholarly Question & Journal Workspace")
            .with_icon(build_window_icon())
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
