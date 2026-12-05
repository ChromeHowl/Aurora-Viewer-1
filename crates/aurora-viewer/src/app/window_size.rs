// Original copyright notices of the code this file ports or follows, from the
// Second Life viewer and Firestorm sources (indra/):
//   newview/llfloaterwindowsize.cpp
//     Copyright (C) 2010, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the Aurora Viewer
// contributors from October 2026 on (dates in the Git history). LGPL 2.1 code
// is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! Advanced › Set Window Size › Custom size…: the width and height window
//! (`ui/window_size.rs`); Apply asks the size like a menu entry does
//! (LLFloaterWindowSize::onClickSet, indra/newview/llfloaterwindowsize.cpp,
//! originally LGPL 2.1).
use super::*;

impl App {
    /// The Custom size window: Apply asks the size like a menu entry does.
    pub(super) fn window_size_window(&mut self, ctx: &egui::Context, p: &Palette) {
        let monitor = self
            .gfx
            .as_ref()
            .and_then(|g| g.window.current_monitor())
            .map(|m| (m.size().width, m.size().height));
        if let Some(size) = self.window_size_ui.show(ctx, p, monitor) {
            self.pending_window_size = Some(size);
        }
    }
}
