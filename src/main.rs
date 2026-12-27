mod apex_syntax;
mod app;
mod editor;
mod harness_bridge;
mod lsp_dap;
mod search;
mod sf_devtools;
mod terminal;
mod test_suite;
mod theme;
mod workspace;

use app::SfAgentIdeApp;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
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

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_title("Bille's IDE"),
        ..Default::default()
    };

    eframe::run_native(
        "Bille's IDE",
        options,
        Box::new(move |_cc| Ok(Box::new(SfAgentIdeApp::new(workspace_root)))),
    )
}
