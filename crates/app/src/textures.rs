//! Images on the GPU, loaded on demand.

use std::collections::HashMap;

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, Rect, TextureHandle, TextureOptions, Ui, pos2, vec2,
};

use crate::backend::Backend;
use crate::theme::Palette;

enum Slot {
    Loading,
    Ready(TextureHandle),
    Failed,
}

#[derive(Default)]
pub struct Textures {
    slots: HashMap<String, (Slot, u64)>,
    frame: u64,
    /// The main colour of each image, kept after its texture is let go.
    colors: HashMap<String, Option<Color32>>,
}

const MAX: usize = 350;

impl Textures {
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        if self.slots.len() > MAX {
            let keep = self.frame.saturating_sub(120);
            self.slots.retain(|_, (s, used)| *used >= keep || matches!(s, Slot::Loading));
        }
    }

    pub fn insert(&mut self, ctx: &egui::Context, url: String, image: Option<ColorImage>) {
        if let Some(i) = &image {
            if self.colors.len() > 4 * MAX {
                self.colors.clear();
            }
            self.colors.insert(url.clone(), main_color(i));
        }
        let slot = match image {
            Some(i) => Slot::Ready(ctx.load_texture(
                &url,
                i,
                TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
            )),
            None => Slot::Failed,
        };
        self.slots.insert(url, (slot, self.frame));
    }

    /// The main colour of a loaded image; `None` while loading or when it is mostly grey.
    pub fn color(&self, url: &str) -> Option<Color32> {
        self.colors.get(url).copied().flatten()
    }

    /// Lets failed downloads be tried again.
    pub fn forget_failures(&mut self) {
        self.slots.retain(|_, (s, _)| !matches!(s, Slot::Failed));
    }

    pub fn get(&mut self, bg: &Backend, url: &str) -> Option<&TextureHandle> {
        let frame = self.frame;
        if !self.slots.contains_key(url) {
            bg.image(url.to_owned());
            self.slots.insert(url.to_owned(), (Slot::Loading, frame));
        }
        let (slot, used) = self.slots.get_mut(url)?;
        *used = frame;
        match slot {
            Slot::Ready(t) => Some(t),
            _ => None,
        }
    }

    /// Paints an image that fills `rect`, cropping what does not fit.
    pub fn paint(&mut self, ui: &Ui, p: &Palette, bg: &Backend, url: Option<&str>, rect: Rect, radius: u8) {
        self.paint_rounded(ui, p, bg, url, rect, CornerRadius::same(p.rad(radius)));
    }

    pub fn paint_rounded(
        &mut self,
        ui: &Ui,
        p: &Palette,
        bg: &Backend,
        url: Option<&str>,
        rect: Rect,
        cr: CornerRadius,
    ) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        match url.filter(|u| !u.is_empty()).and_then(|u| self.get(bg, u)) {
            Some(t) => {
                let size = t.resolution_vec2();
                let scale = (rect.width() / size.x).max(rect.height() / size.y);
                let shown = vec2(rect.width() / (size.x * scale), rect.height() / (size.y * scale));
                let uv = Rect::from_center_size(pos2(0.5, 0.5), shown);
                egui::Image::from_texture(t).uv(uv).corner_radius(cr).paint_at(ui, rect);
            }
            None => {
                ui.painter().rect_filled(rect, cr, p.raised);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    crate::icons::IMAGE,
                    crate::theme::icon((rect.width() * 0.3).clamp(10.0, 32.0)),
                    Color32::from_gray(if p.dark { 90 } else { 170 }),
                );
            }
        }
    }
}

/// The colour that stands out in `image`: an average where vivid pixels count most.
fn main_color(image: &ColorImage) -> Option<Color32> {
    let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
    let step = (image.pixels().len() / 4096).max(1);
    for c in image.pixels().iter().step_by(step) {
        let [r, g, b] = [c.r(), c.g(), c.b()].map(f32::from);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        if max < 30.0 {
            continue;
        }
        let saturation = (max - min) / max;
        // Very dark and nearly white pixels say little about the cover.
        let w = saturation * saturation * if max > 245.0 && saturation < 0.15 { 0.0 } else { 1.0 };
        sum = [sum[0] + r * w, sum[1] + g * w, sum[2] + b * w];
        weight += w;
    }
    let samples = image.pixels().len().div_ceil(step) as f32;
    if weight < samples * 0.02 {
        return None;
    }
    let [r, g, b] = sum.map(|v| (v / weight).round() as u8);
    Some(Color32::from_rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(pixels: Vec<Color32>) -> ColorImage {
        ColorImage::new([pixels.len(), 1], pixels)
    }

    #[test]
    fn the_vivid_colour_of_a_cover_wins() {
        let mut px = vec![Color32::from_gray(200); 80];
        px.extend(vec![Color32::from_rgb(220, 40, 60); 20]);
        let c = main_color(&image(px)).unwrap();
        assert!(c.r() > 200 && c.g() < 60 && c.b() < 80, "{c:?}");
    }

    #[test]
    fn a_grey_cover_has_no_colour() {
        assert_eq!(main_color(&image(vec![Color32::from_gray(120); 100])), None);
        assert_eq!(main_color(&image(vec![Color32::BLACK; 100])), None);
    }
}
