use crate::{
    settings::{FORMATS, command, extension, label, reveal},
    worker::{Event, Job},
};
use eframe::egui::*;
use lut_inverse::{Args, Format, Method, Progress, parse_transfer, transfers};
use std::{path::PathBuf, sync::mpsc::TryRecvError, time::Duration};

const BG: Color32 = Color32::from_rgb(23, 26, 31);
const CARD: Color32 = Color32::from_rgb(32, 37, 44);
const FIELD: Color32 = Color32::from_rgb(43, 50, 59);
const ACCENT: Color32 = Color32::from_rgb(223, 156, 104);
const SOFT: Color32 = Color32::from_rgb(165, 177, 191);
const TEXT: Color32 = Color32::from_rgb(234, 239, 245);
const WARNING: Color32 = Color32::from_rgb(255, 146, 117);

pub struct App {
    logo: TextureHandle,
    drops: crate::drops::Drops,
    args: Args,
    input_size: Option<usize>,
    query: String,
    advanced: bool,
    job: Option<Job>,
    notice: Option<(&'static str, String)>,
    cancelled: bool,
    finished: Option<Completed>,
    closing: bool,
}
#[derive(Clone)]
struct Completed {
    file: PathBuf,
    summary: String,
    timings: String,
    command: Option<String>,
}

fn section(ui: &mut Ui, title: &str) {
    ui.label(
        RichText::new(title)
            .size(11.)
            .strong()
            .color(ACCENT)
            .extra_letter_spacing(1.5),
    );
}
fn row(ui: &mut Ui, name: &str, draw: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(138., 30.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(138.);
                ui.label(name);
            },
        );
        draw(ui);
    });
}
fn picker(ui: &mut Ui, key: &str, current: &str, draw: impl FnOnce(&mut Ui)) {
    ComboBox::from_id_salt(key)
        .height(285.)
        .width(ui.available_width())
        .selected_text(current)
        .show_ui(ui, draw);
}
impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        logo: TextureHandle,
        input: Option<PathBuf>,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.set_visuals(Visuals::dark());
        ctx.style_mut(|s| {
            s.spacing.item_spacing = vec2(10., 7.);
            s.spacing.interact_size.y = 30.;
            s.spacing.button_padding = vec2(10., 6.);
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(14.));
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(14.));
            s.visuals.panel_fill = BG;
            s.visuals.window_fill = CARD;
            s.visuals.extreme_bg_color = FIELD;
            s.visuals.widgets.noninteractive.fg_stroke.color = TEXT;
            s.visuals.widgets.inactive.weak_bg_fill = FIELD;
            s.visuals.widgets.inactive.bg_fill = FIELD;
            s.visuals.widgets.inactive.fg_stroke.color = TEXT;
            s.visuals.selection.bg_fill = Color32::from_rgb(130, 72, 37);
            s.visuals.selection.stroke.color = TEXT;
        });
        let mut app = Self {
            drops: crate::drops::Drops::attach(cc),
            logo,
            args: Args::default(),
            input_size: None,
            query: String::new(),
            advanced: false,
            job: None,
            notice: None,
            cancelled: false,
            finished: None,
            closing: false,
        };
        if let Some(path) = input {
            app.load(ctx, path);
        }
        app
    }

    fn load(&mut self, ctx: &Context, path: PathBuf) {
        self.args.input = Some(path);
        self.args.input_transfer = None;
        self.args.output = None;
        self.args.output_format = None;
        self.finished = None;
        self.cancelled = false;
        self.query.clear();
        self.input_size = None;
        self.job = Some(Job::start(ctx.clone(), self.args.clone(), true));
    }
    fn poll(&mut self, ctx: &Context) {
        let Some(job) = self.job.as_mut() else { return };
        loop {
            let event = match job.events.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    Event::Failed("Worker stopped unexpectedly".into())
                }
            };
            match event {
                Event::Progress(step) => {
                    match step {
                        Progress::Stage(name) => {
                            job.stage = name;
                            job.iteration = None;
                        }
                        Progress::Iteration { done, total } => job.iteration = Some((done, total)),
                        Progress::Timing(..) => {}
                        Progress::Writing => {
                            job.stage = "Writing LUT";
                            job.iteration = None;
                            job.writing = true;
                        }
                    }
                    continue;
                }
                Event::Inspected(n) => self.input_size = Some(n),
                Event::Written(export) => {
                    self.notice = export
                        .warning
                        .map(|message| ("Saved with clipping", message));
                    let size = self.args.export_edge().unwrap_or(self.args.size);
                    self.finished = Some(Completed {
                        file: export.path,
                        timings: format!(
                            "Serialize {:.3} s   ·   Write {:.3} s",
                            export.serialization.as_secs_f64(),
                            export.write.as_secs_f64()
                        ),
                        summary: format!(
                            "{size}³   ·   {:.2} MB   ·   {:.2} s",
                            export.bytes as f64 / 1e6,
                            job.started.elapsed().as_secs_f64()
                        ),
                        command: command(&self.args),
                    });
                }
                Event::Failed(message) => self.notice = Some(("LUT Inverse error", message)),
                Event::Cancelled => self.cancelled = true,
            }
            break;
        }
        self.job = None;
        if self.closing {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn file(&mut self, ui: &mut Ui) {
        let loaded = self.args.input.is_some();
        let height = if loaded { 72. } else { 100. };
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        let border = if response.hovered() {
            ACCENT
        } else {
            Color32::from_rgb(62, 75, 84)
        };
        ui.painter().rect(
            rect,
            9,
            CARD,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        if let Some(path) = &self.args.input {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let meta = if let Some(n) = self.input_size {
                format!(
                    "{n}³   ·   {}   ·   {}",
                    path.extension()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_uppercase(),
                    path.parent().unwrap_or(path).display()
                )
            } else if self.job.is_some() {
                "Checking input…".into()
            } else {
                "Choose a different LUT".into()
            };
            let painter = ui
                .painter()
                .with_clip_rect(rect.shrink(8.).intersect(ui.clip_rect()));
            painter.text(
                rect.min + vec2(16., 23.),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(16.),
                TEXT,
            );
            painter.text(
                rect.min + vec2(16., 48.),
                Align2::LEFT_CENTER,
                meta,
                FontId::proportional(13.),
                SOFT,
            );
            response
                .clone()
                .on_hover_text(format!("{}\nClick to replace", path.display()));
        } else {
            ui.painter().text(
                rect.center() - vec2(0., 20.),
                Align2::CENTER_CENTER,
                "Drop a LUT here  or  browse…",
                FontId::proportional(18.),
                TEXT,
            );
            ui.painter().text(
                rect.center() + vec2(0., 14.),
                Align2::CENTER_CENTER,
                "CUBE   /   CUB   /   3DL   /   VF   /   CSP   /   SPI3D",
                FontId::proportional(12.),
                SOFT,
            );
        }
        if response.clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("3D LUT", &FORMATS.map(|(_, ext)| ext))
                .pick_file()
        {
            self.load(ui.ctx(), path);
        }
    }
    fn transfer(&mut self, ui: &mut Ui) {
        row(ui, "Input transfer", |ui| {
            let active = self.args.effective_transfer().name;
            let current = label(active);
            let response = ComboBox::from_id_salt("transfer")
                .width(ui.available_width())
                .height(280.)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    let search = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .hint_text("Search log curves")
                            .desired_width(f32::INFINITY),
                    );
                    if !search.has_focus() {
                        search.request_focus();
                    }
                    let q = self.query.trim().to_lowercase();
                    let mut found = false;
                    for name in transfers()
                        .filter(|key| key.contains(&q) || label(key).to_lowercase().contains(&q))
                    {
                        let selected = active == name;
                        if ui.selectable_label(selected, label(name)).clicked()
                            || (!found && ui.input(|i| i.key_pressed(Key::Enter)))
                        {
                            self.args.input_transfer = (name != "auto")
                                .then(|| parse_transfer(name).ok())
                                .flatten();
                            ui.close();
                        }
                        found = true;
                    }
                    if !found {
                        ui.label("No matching transfer");
                    }
                });
            if response.inner.is_none() {
                self.query.clear();
            }
            response.response.on_hover_text(
                "Optional. Auto fits a smooth log curve to the forward LUT's shadow toe, midtone and highlight range, or choose the exact log encoding.",
            );
        });
    }
    fn advanced_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(t) = self.args.input_transfer
            && t.name != "auto"
        {
            parts.push(label(t.name).to_owned());
        } else {
            parts.push("Auto".into());
        }
        parts.push(match self.args.method {
            Method::Wls => "WLS".into(),
            Method::Spline => "Spline".into(),
        });
        if self.args.adaptive_grid {
            parts.push("Adaptive".into());
        } else if self.args.asymmetric_grid {
            parts.push("Asymmetric".into());
        }
        let edge = self.args.export_edge().unwrap_or(self.args.size);
        parts.push(format!("{edge}³"));
        parts.join("  ·  ")
    }
    fn advanced_panel(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui
                .button(if self.advanced {
                    "−  Advanced settings"
                } else {
                    "+  Advanced settings"
                })
                .clicked()
            {
                self.advanced = !self.advanced;
                let size = ui.ctx().content_rect().size();
                let target_h = if self.advanced {
                    size.y.max(660.)
                } else {
                    370.
                };
                ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                    size.x.max(560.),
                    target_h,
                )));
            }
            if self.advanced {
                if ui
                    .button("Reset")
                    .on_hover_text("Restore default settings")
                    .clicked()
                {
                    let old = std::mem::take(&mut self.args);
                    self.args = Args {
                        input: old.input,
                        output: old.output,
                        ..Default::default()
                    };
                }
            } else {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.colored_label(SOFT, self.advanced_summary());
                });
            }
        });
        if !self.advanced {
            return;
        }
        ui.add_space(4.);
        self.transfer(ui);
        row(ui, "Method", |ui| {
            ui.selectable_value(&mut self.args.method, Method::Wls, "Weighted LS")
                .on_hover_text("Regularized weighted least squares");
            ui.selectable_value(&mut self.args.method, Method::Spline, "Cubic spline")
                .on_hover_text("Refine smooth controls and bake a sampled LUT");
            if self.args.method == Method::Wls {
                self.args.bake_size = None;
            }
        });
        row(ui, "Grid spacing", |ui| {
            let mut index = if self.args.adaptive_grid {
                1
            } else if self.args.asymmetric_grid {
                2
            } else {
                0
            };
            let choices = ["Uniform", "Adaptive", "Asymmetric"];
            picker(ui, "grid", choices[index], |ui| {
                for (i, tip) in [
                    "Even spacing across display codes",
                    "Fit twice to redistribute points where the inverse bends",
                    "Concentrate samples near black and white",
                ]
                .into_iter()
                .enumerate()
                {
                    let compatible = i == 0
                        || !matches!(
                            self.args.destination(),
                            Ok((_, Format::ThreeDl | Format::Vf | Format::Spi3d))
                        );
                    ui.add_enabled_ui(compatible, |ui| {
                        ui.selectable_value(&mut index, i, choices[i])
                            .on_hover_text(tip);
                    })
                    .response
                    .on_disabled_hover_text("Choose CUBE, CUB or CSP output first.");
                }
            });
            self.args.adaptive_grid = index == 1;
            self.args.asymmetric_grid = index == 2;
        });
        row(ui, "LUT size", |ui| {
            ui.add(
                DragValue::new(&mut self.args.size)
                    .range(5..=97)
                    .suffix("³"),
            )
            .on_hover_text("Click to type or drag to adjust");
            for edge in [17, 33, 49, 65, 97] {
                ui.selectable_value(&mut self.args.size, edge, edge.to_string());
            }
        });
        if self.args.method == Method::Spline {
            row(ui, "Bake size", |ui| {
                let mut same = self.args.bake_size.is_none();
                if ui.checkbox(&mut same, "Match LUT size").changed() {
                    self.args.bake_size = (!same).then_some(self.args.size);
                }
                if let Some(edge) = &mut self.args.bake_size {
                    ui.add(DragValue::new(edge).range(2..=203).suffix("³"));
                }
            });
        }
        row(ui, "Format", |ui| {
            let before = self.args.output_format;
            let name = before.map(extension).unwrap_or("Same as input");
            picker(ui, "format", name, |ui| {
                ui.selectable_value(&mut self.args.output_format, None, "Same as input");
                for (fmt, ext) in FORMATS {
                    let enabled = fmt
                        .check_grid(self.args.asymmetric_grid || self.args.adaptive_grid)
                        .is_ok();
                    ui.add_enabled_ui(enabled, |ui| {
                        ui.selectable_value(&mut self.args.output_format, Some(fmt), ext);
                    })
                    .response
                    .on_disabled_hover_text("Choose uniform spacing first.");
                }
            });
            if before != self.args.output_format
                && let Some(path) = &mut self.args.output
                && let Some(fmt) = self
                    .args
                    .output_format
                    .or_else(|| Format::from_path(self.args.input.as_ref()?).ok())
            {
                path.set_extension(extension(fmt));
            }
        });
        row(ui, "Training samples", |ui| {
            ui.add(
                DragValue::new(&mut self.args.samples)
                    .range(1..=10_000_000)
                    .speed(1000),
            );
        });
        row(ui, "Regularization λ", |ui| {
            ui.add(
                DragValue::new(&mut self.args.lambda)
                    .range(0.0..=10000.)
                    .speed(0.01)
                    .min_decimals(3),
            );
        });
    }
    fn save_to(&mut self, ui: &mut Ui) {
        row(ui, "Save to", |ui| {
            let path = self
                .args
                .output
                .clone()
                .or_else(|| self.args.destination().ok().map(|v| v.0));
            let mut text = path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let id = ui.make_persistent_id("output-path");
            let editing = ui.memory(|m| m.has_focus(id));
            if !editing && let Some(file) = path.as_ref() {
                let width = ui.available_width() - 72.;
                if ui
                    .painter()
                    .layout_no_wrap(text.clone(), FontId::proportional(14.), TEXT)
                    .size()
                    .x
                    > width
                {
                    text = format!(
                        "…{}{}",
                        std::path::MAIN_SEPARATOR,
                        file.file_name().unwrap_or_default().to_string_lossy()
                    );
                }
            }
            let edit = ui.add_sized(
                [ui.available_width() - 49., 30.],
                TextEdit::singleline(&mut text)
                    .id(id)
                    .hint_text("Suggested after opening a LUT"),
            );
            if editing && edit.changed() {
                self.args.output = (!text.is_empty()).then(|| PathBuf::from(&text));
                if let Some(p) = &self.args.output
                    && let Ok(fmt) = Format::from_path(p)
                {
                    self.args.output_format = Some(fmt);
                }
            }
            if let Some(path) = &path {
                edit.on_hover_text(path.display().to_string());
            }
            if ui.button("…").on_hover_text("Choose output file").clicked() {
                let mut dialog = rfd::FileDialog::new();
                if let Some(path) = &path {
                    if let Some(parent) = path.parent() {
                        dialog = dialog.set_directory(parent);
                    }
                    if let Some(name) = path.file_name() {
                        dialog = dialog.set_file_name(name.to_string_lossy());
                    }
                }
                if let Some(path) = dialog.save_file() {
                    if let Ok(fmt) = Format::from_path(&path) {
                        self.args.output_format = Some(fmt);
                    }
                    self.args.output = Some(path);
                }
            }
        });
    }
    fn footer(&mut self, ui: &mut Ui) {
        if let Some(job) = &self.job {
            ui.set_min_height(63.);
            ui.horizontal(|ui| {
                ui.label(if job.stopping() {
                    "Cancelling…"
                } else {
                    job.stage
                });
                ui.label(format!("{:.1} s", job.started.elapsed().as_secs_f32()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(!job.writing && !job.stopping(), Button::new("Cancel"))
                        .clicked()
                    {
                        job.cancel();
                    }
                });
            });
            if let Some((done, total)) = job.iteration {
                ui.add(
                    ProgressBar::new(done as f32 / total as f32)
                        .text(format!("{done} / {total} iterations"))
                        .fill(ui.visuals().selection.bg_fill),
                );
            }
            return;
        }
        if let Some(done) = self.finished.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(ACCENT, "Saved");
                ui.label(&done.summary);
                ui.add(
                    Label::new(done.file.file_name().unwrap_or_default().to_string_lossy())
                        .truncate(),
                );
            })
            .response
            .on_hover_text(done.file.display().to_string());
            ui.colored_label(SOFT, &done.timings);
            ui.horizontal(|ui| {
                if ui.button("Show in folder").clicked()
                    && let Err(e) = reveal(&done.file)
                {
                    self.notice = Some(("Could not open folder", e.to_string()));
                }
                if let Some(cmd) = &done.command
                    && ui.button("Copy CLI command").on_hover_text(cmd).clicked()
                {
                    ui.ctx().copy_text(cmd.clone());
                }
                if ui.button("Done").clicked() {
                    self.finished = None;
                }
            });
            return;
        }
        let validation = self.args.validate();
        let ready = validation.is_ok() && self.input_size.is_some();
        let (color, message) = if self.input_size.is_none() {
            (SOFT, "Choose a single 3D LUT to begin.".into())
        } else if let Err(e) = validation {
            (WARNING, e.to_string())
        } else if self.cancelled {
            (SOFT, "Cancelled. No LUT written.".into())
        } else if self.args.adaptive_grid || self.args.asymmetric_grid {
            (
                SOFT,
                "Playback requires both the embedded 1D and 3D tables.".into(),
            )
        } else {
            (
                SOFT,
                "Ready   ·   Use tetrahedral interpolation for playback.".into(),
            )
        };
        ui.add(Label::new(RichText::new(&message).color(color)).truncate())
            .on_hover_text(message);
        ui.horizontal(|ui| {
            let width = ui.available_width() - 103.;
            if ui
                .add_enabled(
                    ready,
                    Button::new(RichText::new("Generate inverse LUT").strong().color(BG))
                        .fill(ACCENT)
                        .min_size(vec2(width, 38.)),
                )
                .clicked()
            {
                self.cancelled = false;
                self.job = Some(Job::start(ui.ctx().clone(), self.args.clone(), false));
            }
            let cmd = command(&self.args);
            if ui
                .add_enabled(
                    cmd.is_some() && ready,
                    Button::new("Copy CLI").min_size(vec2(90., 38.)),
                )
                .on_hover_text(cmd.as_deref().unwrap_or("Copy equivalent CLI command"))
                .clicked()
            {
                ui.ctx().copy_text(cmd.unwrap());
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        if let Some(job) = &self.job
            && ctx.input(|i| i.viewport().close_requested())
        {
            self.closing = true;
            if !job.writing {
                job.cancel();
            }
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        let dropped = self.drops.poll(ctx);
        if self.job.is_none() && self.notice.is_none() {
            match dropped {
                Ok(Some(file)) => self.load(ctx, file),
                Ok(None) => {}
                Err(message) => self.notice = Some(("LUT Inverse error", message)),
            }
        }
        let busy = self.job.is_some();
        let margin = Frame::new()
            .inner_margin(Margin::symmetric(22, 15))
            .fill(BG);
        TopBottomPanel::bottom("status")
            .resizable(false)
            .frame(margin)
            .show(ctx, |ui| self.footer(ui));
        CentralPanel::default().frame(margin).show(ctx, |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.image((self.logo.id(), vec2(36., 36.)));
                        ui.label(RichText::new("LUT Inverse").size(23.).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.colored_label(SOFT, format!("v{}", env!("CARGO_PKG_VERSION")));
                        });
                    });
                    ui.add_space(6.);
                    ui.add_enabled_ui(!busy, |ui| {
                        section(ui, "INPUT");
                        self.file(ui);
                        ui.add_space(5.);
                        section(ui, "OUTPUT");
                        self.save_to(ui);
                        ui.add_space(6.);
                        self.advanced_panel(ui);
                    });
                });
        });
        if let Some(done) = &self.finished
            && done.command != command(&self.args)
        {
            self.finished = None;
            ctx.request_repaint();
        }
        if let Some((title, message)) = &self.notice {
            let dialog = Modal::new(Id::new("notice")).show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 72.).clamp(240., 440.));
                ui.add_space(5.);
                ui.heading(RichText::new(*title).color(WARNING));
                ui.separator();
                ScrollArea::vertical()
                    .max_height(ctx.content_rect().height() * 0.55)
                    .show(ui, |ui| {
                        ui.add(Label::new(message).wrap().selectable(true));
                    });
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if ui.button("Copy message").clicked() {
                        ctx.copy_text(message.clone());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(Button::new(RichText::new("Dismiss").color(BG)).fill(ACCENT))
                            .clicked()
                        {
                            ui.close();
                        }
                    });
                });
            });
            if dialog.should_close() {
                self.notice = None;
            }
        } else if !busy && self.drops.hovering(ctx) {
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("drop")));
            let rect = ctx.content_rect().shrink(4.);
            p.rect(
                rect,
                8,
                Color32::from_black_alpha(218),
                Stroke::new(2.0_f32, ACCENT),
                StrokeKind::Inside,
            );
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Drop one LUT to open",
                FontId::proportional(22.),
                ACCENT,
            );
        }
    }
}
