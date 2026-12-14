#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod drops;
mod settings;
mod worker;

use eframe::egui;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png"))
        .expect("bundled icon");
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.rgba,
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([592., 620.])
            .with_min_inner_size([495., 500.])
            .with_drag_and_drop(true)
            .with_app_id("lut-inverse")
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "LUT Inverse",
        options,
        Box::new(|cc| {
            Ok(Box::new(app::App::new(
                cc,
                cc.egui_ctx.load_texture(
                    "logo",
                    image,
                    egui::TextureOptions::LINEAR
                        .with_mipmap_mode(Some(egui::TextureFilter::Linear)),
                ),
                std::env::args_os().nth(1).map(Into::into),
            )))
        }),
    )
}
