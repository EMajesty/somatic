mod app;
mod panels;
mod state;
mod theme;

use state::SomaticApp;

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "somatic=info".into()),
        )
        .init();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Somatic (somati.cc) — DIY MIDI Controller Studio")
            .with_inner_size([1480.0, 920.0])
            .with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Somatic",
        native_options,
        Box::new(|cc| Ok(Box::new(SomaticApp::setup_egui(cc)))),
    )
}
