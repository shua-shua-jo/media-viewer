//! Keyboard shortcuts.

use eframe::egui;

use super::App;
use super::thumb_panel::ThumbMode;
use crate::config::{VIDEO_SEEK_STEP_SECS, VIDEO_VOLUME_STEP, ZOOM_STEP};

impl App {
    /// Left/Right: previous/next   F: favorite   R/L: rotate view   Delete: recycle bin
    /// + / - : zoom   0: fit to window
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Don't treat keys as shortcuts while the user is typing in the number box.
        if self.goto_focused {
            return;
        }

        let (
            left,
            right,
            fav,
            del,
            rot_r,
            rot_l,
            zoom_in,
            zoom_out,
            zoom_fit,
            space,
            fullscreen,
            esc,
            slideshow_key,
            undo,
            f1,
            t_key,
            up,
            down,
            enter,
        ) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::Delete),
                i.key_pressed(egui::Key::R),
                i.key_pressed(egui::Key::L),
                i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals),
                i.key_pressed(egui::Key::Minus),
                i.key_pressed(egui::Key::Num0),
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::F11),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::S),
                i.modifiers.command && i.key_pressed(egui::Key::Z),
                i.key_pressed(egui::Key::F1),
                i.key_pressed(egui::Key::T),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
            )
        });

        // Shift + arrows control the video on screen instead of changing files.
        let (mut left, mut right, mut up, mut down) = (left, right, up, down);
        if ctx.input(|i| i.modifiers.shift)
            && !self.photo_hidden()
            && let Some(p) = &mut self.player
        {
            if left {
                p.seek_by(-VIDEO_SEEK_STEP_SECS);
            }
            if right {
                p.seek_by(VIDEO_SEEK_STEP_SECS);
            }
            if up {
                p.change_volume(VIDEO_VOLUME_STEP);
            }
            if down {
                p.change_volume(-VIDEO_VOLUME_STEP);
            }
            (left, right, up, down) = (false, false, false, false);
        }

        if ctx.input(|i| i.key_pressed(egui::Key::O))
            && let Some(p) = &mut self.player
        {
            p.toggle_loop();
        }

        if left {
            self.step(-1);
        }
        if right {
            self.step(1);
        }
        if fav {
            self.toggle_favorite();
        }
        if rot_r {
            self.rotate_current(true);
        }
        if rot_l {
            self.rotate_current(false);
        }
        if del {
            self.delete_current();
        }
        if zoom_in {
            self.zoom.scale_by(ZOOM_STEP);
        }
        if zoom_out {
            self.zoom.scale_by(1.0 / ZOOM_STEP);
        }
        if zoom_fit {
            self.zoom.reset();
        }
        if space {
            if let Some(p) = &mut self.player {
                p.toggle_pause();
            } else if let Some(a) = &mut self.anim {
                a.toggle_pause();
            }
        }
        if fullscreen {
            self.toggle_fullscreen(ctx);
        }
        if esc {
            if self.show_keybinds {
                self.show_keybinds = false;
            } else if self.thumbs.mode == ThumbMode::Grid {
                self.open_from_grid();
            } else if self.fullscreen {
                self.set_fullscreen(ctx, false);
            }
        }
        if slideshow_key {
            self.toggle_slideshow();
        }
        if undo {
            self.undo_delete();
        }
        if f1 {
            self.show_keybinds = !self.show_keybinds;
        }
        if t_key {
            self.toggle_thumbs();
        }
        if up || down {
            let cols = self.thumbs.cols as isize;
            if self.thumbs.mode != ThumbMode::Hidden {
                self.move_selection(if up { -cols } else { cols });
            }
        }
        if enter && self.thumbs.mode == ThumbMode::Grid {
            self.open_from_grid();
        }
    }
}
