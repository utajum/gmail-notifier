//! Message box (QMessageBox): icon, text, buttons. Prints the clicked button index.

use eframe::egui::{
    self, Align, Align2, Color32, FontFamily, FontId, Key, Layout, Sense, Stroke, Vec2,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MsgIcon {
    #[default]
    None,
    Information,
    Warning,
    Critical,
    Question,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MessageSpec {
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub informative: String,
    #[serde(default)]
    pub icon: MsgIcon,
    pub buttons: Vec<String>,
    /// Button for Enter.
    #[serde(default)]
    pub default: Option<usize>,
    /// Button for Esc and the window close button.
    #[serde(default)]
    pub escape: Option<usize>,
}

impl MessageSpec {
    /// One "OK" button.
    pub fn ok(icon: MsgIcon, title: &str, text: &str) -> Self {
        MessageSpec {
            title: title.into(),
            text: text.into(),
            icon,
            buttons: vec!["OK".into()],
            default: Some(0),
            escape: Some(0),
            ..Default::default()
        }
    }
}

const WIDTH: f32 = 440.0;

fn draw_icon(ui: &mut egui::Ui, icon: MsgIcon) {
    let (color, glyph) = match icon {
        MsgIcon::Information => (Color32::from_rgb(0x3d, 0xae, 0xe9), "i"),
        MsgIcon::Warning => (Color32::from_rgb(0xf6, 0x74, 0x00), "!"),
        MsgIcon::Critical => (Color32::from_rgb(0xda, 0x44, 0x53), "\u{00d7}"),
        MsgIcon::Question => (Color32::from_rgb(0x3d, 0xae, 0xe9), "?"),
        MsgIcon::None => return,
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
    let p = ui.painter();
    p.circle_filled(rect.center(), 17.0, color);
    let font = FontId::new(22.0, FontFamily::Name(super::BOLD.into()));
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        font,
        Color32::WHITE,
    );
}

/// Draws the message. Returns the clicked button: Enter = default, Esc = escape.
pub fn body(ui: &mut egui::Ui, spec: &MessageSpec) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal_top(|ui| {
        if spec.icon != MsgIcon::None {
            draw_icon(ui, spec.icon);
            ui.add_space(12.0);
        }
        ui.vertical(|ui| {
            ui.add(egui::Label::new(&spec.text).wrap());
            if !spec.informative.is_empty() {
                ui.add_space(6.0);
                ui.add(egui::Label::new(&spec.informative).wrap());
            }
        });
    });
    ui.add_space(14.0);
    let row = Vec2::new(ui.available_width(), 28.0);
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
        for (i, label) in spec.buttons.iter().enumerate().rev() {
            let mut button = egui::Button::new(label).min_size(Vec2::new(80.0, 26.0));
            if Some(i) == spec.default {
                button = button.stroke(Stroke::new(1.5, ui.visuals().selection.bg_fill));
            }
            if ui.add(button).clicked() {
                clicked = Some(i);
            }
        }
    });
    let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    clicked
        .or(if enter { spec.default } else { None })
        .or(if esc { spec.escape } else { None })
}

struct MessageApp {
    spec: MessageSpec,
    done: bool,
    height: f32,
}

impl eframe::App for MessageApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let inner = egui::CentralPanel::default().show(ui, |ui| {
            let content = ui.vertical(|ui| body(ui, &self.spec));
            (content.inner, content.response.rect.height())
        });
        let (clicked, content) = inner.inner;
        if let Some(i) = clicked
            && !self.done
        {
            self.done = true;
            println!("{i}");
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Fit the window height to the text.
        let target = (content + 24.0).ceil().max(80.0);
        if (target - self.height).abs() > 1.0 {
            self.height = target;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(WIDTH, target)));
        }
    }
}

/// Window height for the message, from one layout pass without a window.
/// Wayland keeps a non-resizable window at its first size, so it must start right.
fn fit_height(spec: &MessageSpec) -> f32 {
    let ctx = egui::Context::default();
    super::setup_fonts(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            Vec2::new(WIDTH, 1000.0),
        )),
        ..Default::default()
    };
    let mut content = 0.0;
    let _ = ctx.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            content = ui.vertical(|ui| body(ui, spec)).response.rect.height();
        });
    });
    (content + 24.0).ceil().max(80.0)
}

pub fn run(spec: MessageSpec) -> eframe::Result {
    let title = if spec.title.is_empty() {
        crate::config::APP_NAME.to_string()
    } else {
        spec.title.clone()
    };
    let height = fit_height(&spec);
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([WIDTH, height])
        .with_resizable(false)
        .with_minimize_button(false)
        .with_maximize_button(false);
    let options = super::options(&title, viewport);
    eframe::run_native(
        crate::config::APP_NAME,
        options,
        Box::new(move |cc| {
            super::setup_fonts(&cc.egui_ctx);
            Ok(Box::new(MessageApp {
                spec,
                done: false,
                height,
            }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_fits_the_text() {
        let delete = MessageSpec {
            text: "Are you sure you want to delete this thread?".into(),
            buttons: vec!["Yes".into(), "No".into()],
            ..Default::default()
        };
        let one_line = fit_height(&delete);
        let long = fit_height(&MessageSpec::ok(MsgIcon::Warning, "", &"word ".repeat(150)));
        assert!(one_line < 100.0, "{one_line}");
        assert!(long > one_line + 100.0, "{long}");
    }
}
