// winit 0.30 supplies native file events on X11, macOS and Windows.
// On Wayland attach a data device to the existing window for file URIs.
use eframe::egui::Context;
use std::path::PathBuf;

#[derive(Default)]
pub struct Drops {
    #[cfg(target_os = "linux")]
    native: Option<guth_wayland_dnd::FileDnd>,
    hovering: bool,
}

impl Drops {
    pub fn attach(_cc: &eframe::CreationContext<'_>) -> Self {
        #[cfg(target_os = "linux")]
        {
            let ctx = _cc.egui_ctx.clone();
            let native = guth_wayland_dnd::FileDnd::attach(_cc, move || ctx.request_repaint());
            if let Some(device) = &native {
                device.set_incoming_drop_policy(false, guth_wayland_dnd::DropAction::Copy);
            }
            Self {
                native,
                hovering: false,
            }
        }
        #[cfg(not(target_os = "linux"))]
        Self::default()
    }

    pub fn hovering(&self, ctx: &Context) -> bool {
        self.hovering || ctx.input(|i| !i.raw.hovered_files.is_empty())
    }

    pub fn poll(&mut self, ctx: &Context) -> Result<Option<PathBuf>, String> {
        let one = "Drop one local LUT file at a time.";
        #[cfg(target_os = "linux")]
        if let Some(device) = &self.native {
            use guth_wayland_dnd::{DndEvent, DropCompletion};
            for event in device.poll() {
                match event {
                    DndEvent::Hovered { .. } => self.hovering = true,
                    DndEvent::Left => self.hovering = false,
                    DndEvent::Dropped {
                        paths,
                        completion_id,
                        actions,
                        ..
                    } => {
                        self.hovering = false;
                        let accepted = paths.len() == 1 && actions.allow_copy;
                        if let Some(id) = completion_id {
                            device.complete_drop_with_action(
                                id,
                                accepted.then_some(DropCompletion::Copy),
                            );
                        }
                        if !accepted {
                            return Err(one.into());
                        }
                        return Ok(paths.into_iter().next());
                    }
                    DndEvent::DropFailed { reason } | DndEvent::WorkerUnavailable { reason } => {
                        self.hovering = false;
                        return Err(reason);
                    }
                    _ => {}
                }
            }
        }
        ctx.input(|i| match i.raw.dropped_files.as_slice() {
            [] => Ok(None),
            [file] if file.path.is_some() => Ok(file.path.clone()),
            _ => Err(one.into()),
        })
    }
}
