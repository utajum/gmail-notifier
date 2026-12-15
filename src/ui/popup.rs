//! Dark mail list popup (EmailListPopup).

use std::io::{BufRead, BufReader, Stdin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontFamily, FontId, Key, Margin, Pos2, Rect, RichText,
    Sense, Shape, Stroke, Vec2, pos2, vec2,
};

use super::{BOLD, PopupEvent, PopupInput, emit};
use crate::email_utils::Email;

const WIDTH: f32 = 380.0;
const HEIGHT: f32 = 550.0;
const BG: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
const BORDER: Color32 = Color32::from_rgb(0x3d, 0x3d, 0x3d);
const LINE: Color32 = Color32::from_rgb(0x2d, 0x2d, 0x2d);
const HOVER: Color32 = Color32::from_rgb(0x2d, 0x2d, 0x2d);
const LINK: Color32 = Color32::from_rgb(0x4d, 0xa6, 0xff);
const TEXT: Color32 = Color32::from_rgb(0xe0, 0xe0, 0xe0);
const SUBTLE: Color32 = Color32::from_rgb(0xaa, 0xaa, 0xaa);
const EMPTY: Color32 = Color32::from_rgb(0x88, 0x88, 0x88);
const DANGER: Color32 = Color32::from_rgb(0xff, 0x55, 0x55);

struct PopupApp {
    emails: Arc<Mutex<Vec<Email>>>,
    parent_gone: Arc<AtomicBool>,
    was_focused: bool,
    closing: bool,
}

pub fn run(input: PopupInput, mut stdin: BufReader<Stdin>) -> eframe::Result {
    let emails = Arc::new(Mutex::new(input.emails));
    let parent_gone = Arc::new(AtomicBool::new(false));
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([WIDTH, HEIGHT])
        .with_always_on_top()
        .with_minimize_button(false)
        .with_maximize_button(false);
    // Near the click point, above it (honored on X11).
    if let Some((x, y)) = input.pos {
        viewport = viewport.with_position(pos2(
            (x - 150).max(0) as f32,
            (y as f32 - HEIGHT - 10.0).max(0.0),
        ));
    }
    let options = super::options(crate::config::APP_NAME, viewport);
    let app = PopupApp {
        emails: emails.clone(),
        parent_gone: parent_gone.clone(),
        was_focused: false,
        closing: false,
    };
    eframe::run_native(
        crate::config::APP_NAME,
        options,
        Box::new(move |cc| {
            super::setup_fonts(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            // Later lines are list updates from the tray process. EOF: the tray process is gone.
            std::thread::spawn(move || {
                let mut line = String::new();
                loop {
                    line.clear();
                    match stdin.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if let Ok(update) = serde_json::from_str::<PopupInput>(&line)
                                && let Ok(mut list) = emails.lock()
                            {
                                *list = update.emails;
                            }
                            ctx.request_repaint();
                        }
                    }
                }
                parent_gone.store(true, Ordering::SeqCst);
                ctx.request_repaint();
            });
            Ok(Box::new(app))
        }),
    )
}

impl PopupApp {
    fn finish(&mut self, ctx: &egui::Context, event: Option<PopupEvent>) {
        if self.closing {
            return;
        }
        self.closing = true;
        if let Some(e) = event {
            emit(&e);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn header(&self, ui: &mut egui::Ui) -> bool {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
        let p = ui.painter();
        p.rect_filled(rect, 0.0, if resp.hovered() { HOVER } else { BG });
        p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, LINE));
        let font = FontId::new(14.0, FontFamily::Name(BOLD.into()));
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Open Gmail Inbox",
            font,
            LINK,
        );
        resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }

    fn row(&self, ui: &mut egui::Ui, e: &Email) -> Option<PopupEvent> {
        let full = ui.available_width();
        let top = ui.cursor().min;
        let bg = ui.painter().add(Shape::Noop);
        let text_w = (full - 10.0 - 8.0 - 8.0 - 28.0).max(50.0);
        let mut event = None;
        let subject = if e.thread_count > 1 {
            format!("{} ({})", e.subject, e.thread_count)
        } else {
            e.subject.clone()
        };
        egui::Frame::new()
            .inner_margin(Margin {
                left: 10,
                right: 8,
                top: 8,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                    ui.allocate_ui(vec2(text_w, 0.0), |ui| {
                        ui.set_width(text_w);
                        ui.vertical(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&e.sender)
                                        .family(FontFamily::Name(BOLD.into()))
                                        .color(TEXT)
                                        .size(14.0),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(RichText::new(subject).color(SUBTLE).size(13.0))
                                    .wrap(),
                            );
                        });
                    });
                    if trash_button(ui).clicked() {
                        let ids = if e.thread_email_ids.is_empty() {
                            vec![e.id.clone()]
                        } else {
                            e.thread_email_ids.clone()
                        };
                        event = Some(PopupEvent::Delete { ids });
                    }
                });
            });
        let bottom = ui.cursor().min.y;
        let rect = Rect::from_min_max(top, pos2(top.x + full, bottom));
        let text_rect = Rect::from_min_max(top, pos2(top.x + 10.0 + text_w, bottom));
        let click = ui.interact(
            text_rect,
            ui.scope_id().with(("row", &e.id)),
            Sense::click(),
        );
        if event.is_none() && click.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            event = Some(PopupEvent::Clicked {
                id: e.id.clone(),
                link: e.link.clone(),
            });
        }
        let hovered = ui.rect_contains_pointer(rect);
        ui.painter().set(
            bg,
            Shape::rect_filled(rect, 0.0, if hovered { HOVER } else { BG }),
        );
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, LINE));
        event
    }
}

/// 28x28 trash can button; red on hover.
fn trash_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 4.0, DANGER);
    }
    let c = rect.center();
    let s = Stroke::new(1.4, TEXT);
    let at = |x: f32, y: f32| Pos2::new(c.x + x, c.y + y);
    p.line_segment([at(-7.0, -5.0), at(7.0, -5.0)], s);
    p.add(Shape::line(
        vec![at(-2.5, -5.0), at(-2.5, -7.5), at(2.5, -7.5), at(2.5, -5.0)],
        s,
    ));
    p.add(Shape::closed_line(
        vec![at(-5.5, -5.0), at(5.5, -5.0), at(4.5, 8.0), at(-4.5, 8.0)],
        s,
    ));
    for x in [-2.2, 0.0, 2.2] {
        p.line_segment([at(x, -2.0), at(x * 0.85, 5.5)], s);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

impl eframe::App for PopupApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Close on focus loss, Esc, or when the tray process is gone.
        let focused = ctx.input(|i| i.viewport().focused);
        if focused == Some(true) {
            self.was_focused = true;
        }
        if (self.was_focused && focused == Some(false))
            || ctx.input(|i| i.key_pressed(Key::Escape))
            || self.parent_gone.load(Ordering::SeqCst)
        {
            self.finish(&ctx, None);
        }
        let emails = self.emails.lock().map(|l| l.clone()).unwrap_or_default();
        let frame = egui::Frame::new().fill(BG).stroke(Stroke::new(1.0, BORDER));
        let mut event = None;
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if self.header(ui) {
                event = Some(PopupEvent::OpenGmail);
            }
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if emails.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("No new emails").color(EMPTY))
                        });
                    }
                    for e in &emails {
                        if let Some(ev) = self.row(ui, e) {
                            event = Some(ev);
                        }
                    }
                });
        });
        if let Some(ev) = event {
            self.finish(&ctx, Some(ev));
        }
    }
}
