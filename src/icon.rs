//! Tray icon: the Gmail icon with a badge. Badge priority: error > snoozed > unread.
//! 64x64 canvas.

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

use crate::config;

pub const SIZE: u32 = 64;
const SNOOZE_OPACITY: f32 = 0.35;
const EMBEDDED: &[u8] = include_bytes!("../assets/gmail.png");
const FALLBACK_PATHS: [&str; 2] = [
    "/usr/share/icons/hicolor/48x48/apps/gmail.png",
    "/usr/share/pixmaps/gmail.png",
];

/// Loads the Gmail icon at `size`: config dir, then system icons, then the built-in copy.
pub fn load_base(size: u32) -> Pixmap {
    let local = config::icon_path();
    let candidates = std::iter::once(local.to_string_lossy().into_owned())
        .chain(FALLBACK_PATHS.iter().map(|p| p.to_string()));
    for path in candidates {
        if let Some(p) = std::fs::read(&path)
            .ok()
            .and_then(|d| Pixmap::decode_png(&d).ok())
        {
            return downscale(&p, size);
        }
    }
    downscale(&Pixmap::decode_png(EMBEDDED).expect("embedded icon"), size)
}

/// Area-average resize on premultiplied pixels.
fn downscale(src: &Pixmap, size: u32) -> Pixmap {
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    let mut dst = Pixmap::new(size, size).expect("size > 0");
    let data = src.data();
    let out = dst.data_mut();
    for y in 0..size {
        let (y0, y1) = (
            (y as f32 * sh / size as f32) as u32,
            (((y + 1) as f32 * sh / size as f32).ceil() as u32).min(src.height()),
        );
        for x in 0..size {
            let (x0, x1) = (
                (x as f32 * sw / size as f32) as u32,
                (((x + 1) as f32 * sw / size as f32).ceil() as u32).min(src.width()),
            );
            let mut sum = [0u32; 4];
            let mut n = 0;
            for sy in y0..y1.max(y0 + 1) {
                for sx in x0..x1.max(x0 + 1) {
                    let i = ((sy * src.width() + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += data[i + c] as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * size + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (sum[c] / n) as u8;
            }
        }
    }
    dst
}

fn paint(hex: u32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(
        (hex >> 16) as u8,
        (hex >> 8) as u8,
        hex as u8,
        255,
    ));
    p.anti_alias = true;
    p
}

fn circle(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, hex: u32) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        pm.fill_path(
            &path,
            &paint(hex),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn polygon(pm: &mut Pixmap, pts: &[(f32, f32)], hex: u32) {
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for &(x, y) in &pts[1..] {
        pb.line_to(x, y);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        pm.fill_path(
            &path,
            &paint(hex),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Builds the 64x64 tray icon for the current state.
pub fn compose(base: &Pixmap, unread: bool, snoozed: bool, error: bool) -> Pixmap {
    let mut pm = Pixmap::new(SIZE, SIZE).expect("size > 0");
    let opacity = if snoozed { SNOOZE_OPACITY } else { 1.0 };
    let pp = PixmapPaint {
        opacity,
        ..Default::default()
    };
    pm.draw_pixmap(0, 0, base.as_ref(), &pp, Transform::identity(), None);
    if error {
        // Orange disc (24 px, bottom right) with a white "!".
        circle(&mut pm, 50.0, 50.0, 12.0, 0xff9800);
        if let Some(r) = Rect::from_ltrb(48.4, 42.5, 51.6, 53.0) {
            pm.fill_rect(r, &paint(0xffffff), Transform::identity(), None);
        }
        circle(&mut pm, 50.0, 56.0, 1.8, 0xffffff);
    } else if snoozed {
        // Blue bold "Z" at the bottom right.
        let z = [
            (42.0, 37.0),
            (60.0, 37.0),
            (60.0, 41.5),
            (48.5, 53.5),
            (60.0, 53.5),
            (60.0, 58.0),
            (42.0, 58.0),
            (42.0, 53.5),
            (53.5, 41.5),
            (42.0, 41.5),
        ];
        polygon(&mut pm, &z, 0x4da6ff);
    } else if unread {
        // KDE blue dot (20 px, bottom right).
        circle(&mut pm, 52.0, 52.0, 10.0, 0x1d99f3);
    }
    pm
}

/// Converts to the StatusNotifierItem format: ARGB32, not premultiplied.
pub fn to_sni(pm: &Pixmap) -> ksni::Icon {
    let mut data = Vec::with_capacity(pm.data().len());
    for px in pm.pixels() {
        let c = px.demultiply();
        data.extend([c.alpha(), c.red(), c.green(), c.blue()]);
    }
    ksni::Icon {
        width: pm.width() as i32,
        height: pm.height() as i32,
        data,
    }
}

/// Window icon for eframe: RGBA, not premultiplied.
pub fn to_rgba(pm: &Pixmap) -> Vec<u8> {
    pm.pixels()
        .iter()
        .flat_map(|px| {
            let c = px.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(pm: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = pm.pixel(x, y).unwrap().demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    #[test]
    fn badges_follow_priority() {
        let base = downscale(&Pixmap::decode_png(EMBEDDED).unwrap(), SIZE);
        assert_eq!(
            pixel(&compose(&base, true, false, false), 52, 52),
            [0x1d, 0x99, 0xf3, 255]
        );
        assert_eq!(
            pixel(&compose(&base, true, true, true), 44, 50),
            [0xff, 0x98, 0x00, 255]
        );
        assert_eq!(
            pixel(&compose(&base, true, true, false), 51, 39),
            [0x4d, 0xa6, 0xff, 255]
        );
    }

    #[test]
    fn snooze_fades_the_icon() {
        let base = downscale(&Pixmap::decode_png(EMBEDDED).unwrap(), SIZE);
        let normal = compose(&base, false, false, false)
            .pixel(32, 32)
            .unwrap()
            .alpha();
        let faded = compose(&base, false, true, false)
            .pixel(32, 32)
            .unwrap()
            .alpha();
        assert!(normal > 0 && (faded as f32) < normal as f32 * 0.4);
    }
}
