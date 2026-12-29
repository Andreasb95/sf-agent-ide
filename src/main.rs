mod agent;
mod apex_syntax;
mod app;
mod code_index;
mod deploy_workflow;
mod editor;
mod env_doctor;
mod git_cockpit;
mod harness_bridge;
mod lsp_dap;
mod lwc_validator;
mod platform;
mod project_templates;
mod search;
mod sf_api;
mod sf_async_monitor;
mod sf_bulk_api;
mod sf_debug_center;
mod sf_deploy_list;
mod sf_devtools;
mod sf_devtools_bus;
mod sf_explorers;
mod sf_generators;
mod sf_lwc_apex;
mod sf_org_compare;
mod sf_perm_builder;
mod sf_schema_cache;
mod sf_semantic_diff;
mod terminal;
mod test_suite;
mod theme;
mod ui;
mod ui_widgets;
mod updater;
mod workspace;

use app::SfAgentIdeApp;
use std::path::PathBuf;

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            let dir = PathBuf::from(home).join(".billes-ide").join("crashes");
            let _ = std::fs::create_dir_all(&dir);
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let path = dir.join(format!("crash-{ts}.log"));
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_string());
            let msg = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic payload".to_string());
            let report = format!(
                "Bille's IDE Crash Report\nTimestamp: {ts}\nLocation: {location}\nMessage: {msg}\n"
            );
            let _ = std::fs::write(path, report);
        }
        default_hook(info);
    }));
}

fn main() -> eframe::Result<()> {
    install_panic_hook();
    let workspace_root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| {
            let saved = harness_bridge::load_ide_state().last_workspace.map(PathBuf::from);
            saved.filter(|p| p.exists())
        })
        .or_else(|| {
            let candidate = PathBuf::from(r"c:\Users\Andreas\OneDrive\Dokumenter\SF agent harness");
            if candidate.exists() {
                Some(candidate)
            } else {
                std::env::current_dir().ok()
            }
        })
        .unwrap_or_else(|| PathBuf::from("."));

    let init_size = if std::env::var_os("BILLES_IDE_SCREENSHOT_OUT").is_some() {
        [1600.0, 960.0]
    } else {
        [1480.0, 920.0]
    };

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size(init_size)
        .with_min_inner_size([960.0, 620.0])
        .with_title("Bille's IDE — Precision Futurism Salesforce & Polyglot Studio");

    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/billes-ide-256.png")) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration {
        present_mode: eframe::wgpu::PresentMode::AutoNoVsync,
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(ref mut setup) = wgpu_options.wgpu_setup {
        setup.power_preference = eframe::wgpu::PowerPreference::HighPerformance;
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        vsync: false,
        wgpu_options,
        ..Default::default()
    };

    eframe::run_native(
        "Bille's IDE",
        options,
        Box::new(move |cc| {
            theme::configure_fonts(&cc.egui_ctx);
            theme::apply_theme_visuals_with_motion(&cc.egui_ctx, theme::IdeThemePreset::default(), false);
            Ok(Box::new(SfAgentIdeApp::new(workspace_root)))
        }),
    )
}
