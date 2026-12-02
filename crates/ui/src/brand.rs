//! Discore's mascot marks, decoded once and reused wherever the brand appears.
use egui::{Color32, ColorImage, Context, Rect, TextureHandle, TextureOptions, Vec2};

const GLYPH: &[u8] = include_bytes!("../../../packaging/windows/discore-glyph-128.png");
const MASCOT: &[u8] = include_bytes!("../../../packaging/windows/discore-mascot-144.png");
const GLYPH_KEY: &str = "discore-glyph";
const MASCOT_KEY: &str = "discore-mascot";

fn load(ctx: &Context, key: &str, bytes: &[u8]) -> Option<TextureHandle> {
	let id = egui::Id::unique(key);
	if let Some(texture) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
		return Some(texture);
	}
	let image = image::load_from_memory(bytes).ok()?.into_rgba8();
	let size = [image.width() as usize, image.height() as usize];
	let image = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
	let texture = ctx.load_texture(key, image, TextureOptions::LINEAR);
	ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
	Some(texture)
}

fn texture(ctx: &Context, key: &str, bytes: &[u8]) -> Option<TextureHandle> {
	load(ctx, key, bytes)
}

/// Upload the marks for `ctx` during application creation, outside the render callback.
pub(crate) fn install(ctx: &Context) {
	let _ = texture(ctx, GLYPH_KEY, GLYPH);
	let _ = texture(ctx, MASCOT_KEY, MASCOT);
}

fn fitted(painter: &egui::Painter, texture: &TextureHandle, rect: Rect, color: Color32) {
	let size = texture.resolution_vec2();
	let scale = (rect.width() / size.x).min(rect.height() / size.y);
	let target = Rect::from_center_size(rect.center(), Vec2::new(size.x, size.y) * scale);
	painter.image(
		texture.id(),
		target,
		Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
		color,
	);
}

/// Paint the white mascot glyph, tinted for the surface it sits on.
pub(crate) fn paint_glyph(painter: &egui::Painter, rect: Rect, color: Color32) {
	if let Some(texture) = texture(painter.ctx(), GLYPH_KEY, GLYPH) {
		fitted(painter, &texture, rect, color);
	}
}

/// Paint the simplified coloured mascot, used large on the sign-in screen.
pub fn paint_mascot(painter: &egui::Painter, rect: Rect) {
	if let Some(texture) = texture(painter.ctx(), MASCOT_KEY, MASCOT) {
		fitted(painter, &texture, rect, Color32::WHITE);
	}
}
