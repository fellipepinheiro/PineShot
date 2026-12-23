//! Identidade visual Pinheiro Soluções aplicada ao egui.

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, IconData, RichText, Rounding,
    Stroke, TextStyle, TextureHandle, TextureOptions, Visuals,
};
use std::sync::Arc;

pub const APP_NAME: &str = "PineShot";
pub const COMPANY: &str = "Pinheiro Soluções";
pub const TAGLINE: &str = "Capture, anote e compartilhe.";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const PINE_DARK: Color32 = Color32::from_rgb(0x12, 0x4A, 0x2F);
pub const PINE: Color32 = Color32::from_rgb(0x1F, 0x7A, 0x4D);
pub const PINE_LIGHT: Color32 = Color32::from_rgb(0x3F, 0xB2, 0x72);
pub const MINT: Color32 = Color32::from_rgb(0xE6, 0xF4, 0xEC);
pub const GOLD: Color32 = Color32::from_rgb(0xE0, 0xA8, 0x2E);
pub const BG: Color32 = Color32::from_rgb(0x10, 0x18, 0x14);
pub const BG_ALT: Color32 = Color32::from_rgb(0x17, 0x22, 0x1C);
pub const BG_DEEP: Color32 = Color32::from_rgb(0x0A, 0x10, 0x0D);

const SEGOE: &str = r"C:\Windows\Fonts\segoeui.ttf";
const SEGOE_BOLD: &str = r"C:\Windows\Fonts\segoeuib.ttf";

pub fn heading_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn icon_data(size: u32) -> Arc<IconData> {
    Arc::new(IconData { rgba: crate::logo::logo_rgba(size), width: size, height: size })
}

pub fn logo_texture(ctx: &egui::Context, size: u32) -> TextureHandle {
    let img = egui::ColorImage::from_rgba_unmultiplied(
        [size as usize, size as usize],
        &crate::logo::logo_rgba(size),
    );
    ctx.load_texture(format!("pineshot-logo-{size}"), img, TextureOptions::LINEAR)
}

/// Fonte e tema verde-pinheiro.
pub fn apply_theme(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(SEGOE) {
        fonts.font_data.insert("segoe".into(), FontData::from_owned(bytes));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let bold_family = FontFamily::Name("bold".into());
    let mut bold_list = Vec::new();
    if let Ok(bytes) = std::fs::read(SEGOE_BOLD) {
        fonts.font_data.insert("segoe-bold".into(), FontData::from_owned(bytes));
        bold_list.push("segoe-bold".to_string());
    }
    bold_list.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(bold_family, bold_list);
    ctx.set_fonts(fonts);

    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = BG_ALT;
    v.extreme_bg_color = BG_DEEP;
    v.faint_bg_color = BG_ALT;
    v.hyperlink_color = PINE_LIGHT;
    v.selection.bg_fill = PINE;
    v.selection.stroke = Stroke::new(1.0_f32, MINT);
    v.window_rounding = Rounding::same(10.0);
    v.menu_rounding = Rounding::same(8.0);

    let r = Rounding::same(6.0);
    v.widgets.noninteractive.bg_fill = BG_ALT;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x24, 0x33, 0x2B));
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x1E, 0x2B, 0x24);
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x1E, 0x2B, 0x24);
    v.widgets.inactive.rounding = r;
    v.widgets.hovered.weak_bg_fill = PINE_DARK;
    v.widgets.hovered.bg_fill = PINE_DARK;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, PINE_LIGHT);
    v.widgets.hovered.rounding = r;
    v.widgets.active.weak_bg_fill = PINE;
    v.widgets.active.bg_fill = PINE;
    v.widgets.active.rounding = r;
    v.widgets.open.weak_bg_fill = PINE_DARK;
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.text_styles.insert(TextStyle::Heading, heading_font(20.0));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.5));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Os ícones de texto da interface precisam existir nas fontes (senão viram quadrados).
    #[test]
    fn glifos_existem() {
        let ctx = egui::Context::default();
        apply_theme(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let missing: Vec<char> = "▣🖵🗖🖥⬇▶⏺🎞🔎🔳🔗🎨✏⬆🗁✔✖●⏹"
            .chars()
            .filter(|c| !ctx.fonts(|f| f.has_glyph(&heading_font(16.0), *c)))
            .collect();
        assert!(missing.is_empty(), "sem glifo: {missing:?}");
    }
}

/// Cabeçalho com logo + nome do produto + empresa.
pub fn header(ui: &mut egui::Ui, logo: &TextureHandle) {
    ui.horizontal(|ui| {
        ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(40.0, 40.0)));
        ui.vertical(|ui| {
            ui.add_space(1.0);
            ui.label(RichText::new(APP_NAME).font(heading_font(22.0)).color(MINT));
            ui.label(RichText::new(TAGLINE).size(12.5).color(PINE_LIGHT));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(COMPANY).font(heading_font(14.0)).color(GOLD));
            ui.label(RichText::new("um produto").size(12.0).weak());
        });
    });
}

/// Botão de destaque (verde).
pub fn primary_button(text: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.into()).color(Color32::WHITE).strong())
        .fill(PINE)
        .stroke(Stroke::new(1.0_f32, PINE_LIGHT))
}
