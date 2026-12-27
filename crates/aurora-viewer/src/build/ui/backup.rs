//! Object › Save as › Backup: the window of a linkset backup (`.oxp`), for
//! the creator of the object. How many of its prims and textures the creator
//! rule lets through, then Save as. The work is `app/object_backup.rs`, the
//! rule `build/export/rights.rs` (`backup_prim`).

use super::common;
use crate::theme::Palette;
use crate::ui::widgets::{self, ActionKind, Floater};
use egui::{RichText, Vec2};

/// The window's id.
pub const WINDOW: &str = "object_backup";

/// Where the selection stands, worked out by the app.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    /// The prims of the linksets, and those the rule lets through.
    pub total: usize,
    pub allowed: usize,
    /// Their textures, sculpt maps and particle images, and those that keep
    /// their data in the file.
    pub textures_total: usize,
    pub textures: usize,
    /// Some prims or textures still wait for an answer.
    pub waiting: bool,
}

/// A backup in progress.
#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    /// The file dialog is open.
    Choosing,
    Writing,
    /// The textures' data is read: how many are left of how many.
    Textures {
        left: usize,
        total: usize,
    },
}

#[derive(Default)]
pub struct BackupWindow {
    pub open: bool,
    /// The root's name (ObjectProperties).
    pub name: String,
    pub summary: Summary,
    pub progress: Option<Progress>,
    /// What the last Save as did, when it did not close the window.
    pub notice: Option<String>,
}

impl BackupWindow {
    /// Whether Save as was pressed.
    pub fn show(&mut self, ctx: &egui::Context, p: &Palette) -> bool {
        if !self.open {
            return false;
        }
        let mut open = true;
        let mut save = false;
        let mut floater = Floater::new(
            WINDOW,
            aurora_i18n::tr!("object-export-backup"),
            egui::pos2(120.0, 120.0),
            Vec2::new(400.0, 260.0),
        );
        floater.min_size = Vec2::new(300.0, 220.0);
        floater
            .title_note(self.name.clone())
            .show(ctx, p, &mut open, |ui| save = self.body(ui, p));
        // the window stays until the file is written
        if !open && self.progress.is_none() {
            self.open = false;
        }
        save
    }

    fn body(&self, ui: &mut egui::Ui, p: &Palette) -> bool {
        common::typography(ui);
        let s = &self.summary;
        common::small(ui, p, aurora_i18n::tr!("object-export-backup-note"));
        ui.add_space(8.0);
        common::text(ui, p, &aurora_i18n::tr!("object-export-prims", count = s.allowed, total = s.total));
        common::text(
            ui,
            p,
            &aurora_i18n::tr!("object-export-textures", count = s.textures, total = s.textures_total),
        );
        if s.waiting {
            common::small(ui, p, aurora_i18n::tr!("object-export-waiting"));
        } else if s.allowed == 0 {
            ui.add(egui::Label::new(RichText::new(aurora_i18n::tr!("object-export-nothing")).size(11.0).color(p.muted)).wrap());
        }
        ui.add_space(8.0);
        widgets::divider(ui, p);
        let mut save = false;
        ui.horizontal(|ui| {
            match &self.progress {
                Some(Progress::Textures { left, total }) => {
                    let done = total.saturating_sub(*left);
                    let fraction = if *total == 0 { 1.0 } else { done as f32 / *total as f32 };
                    let text = aurora_i18n::tr!("object-export-saving-textures", count = *left);
                    widgets::progress(ui, p, "object_backup_progress", fraction, 200.0, &text, None);
                }
                Some(Progress::Writing) => {
                    common::small(ui, p, aurora_i18n::tr!("object-export-writing"));
                }
                Some(Progress::Choosing) | None => {
                    if let Some(notice) = &self.notice {
                        ui.add(egui::Label::new(RichText::new(notice).size(11.0).color(p.muted)).wrap());
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                save = widgets::action_button_if(
                    ui,
                    p,
                    "device-floppy-filled",
                    aurora_i18n::tr!("object-export-save"),
                    ActionKind::Primary,
                    Vec2::new(0.0, 28.0),
                    self.progress.is_none() && s.allowed > 0,
                )
                .clicked();
            });
        });
        save
    }
}
