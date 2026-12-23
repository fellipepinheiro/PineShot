//! Leitor de QR code (local, em Rust puro).

use image::{GrayImage, RgbaImage};

/// Conteúdo de todos os QR codes encontrados na imagem, sem repetição.
pub fn read(img: &RgbaImage) -> Vec<String> {
    let gray = image::DynamicImage::ImageRgba8(img.clone()).to_luma8();
    let mut found = Vec::new();
    decode(&gray, &mut found);
    if found.is_empty() {
        // Código claro sobre fundo escuro (modo escuro).
        let mut inv = gray.clone();
        image::imageops::invert(&mut inv);
        decode(&inv, &mut found);
    }
    let (w, h) = gray.dimensions();
    if found.is_empty() && w.max(h) <= 1600 {
        // Código pequeno (módulos de 1–2 px): amplia.
        decode(&resize(&gray, 3.0), &mut found);
    }
    if found.is_empty() && w.max(h) > 1200 {
        // Código enorme ou com ruído de compressão: reduz.
        decode(&resize(&gray, 0.5), &mut found);
    }
    found
}

fn resize(g: &GrayImage, k: f32) -> GrayImage {
    let size = |v: u32| ((v as f32 * k) as u32).max(1);
    image::imageops::resize(g, size(g.width()), size(g.height()), image::imageops::FilterType::Triangle)
}

fn decode(g: &GrayImage, found: &mut Vec<String>) {
    let mut p = rqrr::PreparedImage::prepare_from_greyscale(g.width() as usize, g.height() as usize, |x, y| {
        g.get_pixel(x as u32, y as u32)[0]
    });
    for grid in p.detect_grids() {
        if let Ok((_, text)) = grid.decode() {
            if !text.is_empty() && !found.contains(&text) {
                found.push(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(img: &mut RgbaImage, text: &str, x0: u32, y0: u32, module: u32, dark: u8, light: u8) {
        let code = qrcode::QrCode::new(text).unwrap();
        let n = code.width() as u32;
        let colors = code.to_colors();
        for y in 0..(n + 8) * module {
            for x in 0..(n + 8) * module {
                let (mx, my) = ((x / module) as i32 - 4, (y / module) as i32 - 4);
                let inside = mx >= 0 && my >= 0 && mx < n as i32 && my < n as i32;
                let on = inside && colors[(my * n as i32 + mx) as usize] == qrcode::Color::Dark;
                let v = if on { dark } else { light };
                img.put_pixel(x0 + x, y0 + y, image::Rgba([v, v, v, 255]));
            }
        }
    }

    #[test]
    fn le_varios_codigos() {
        let mut img = RgbaImage::from_pixel(700, 400, image::Rgba([240, 240, 240, 255]));
        draw(&mut img, "https://exemplo.com.br/página?a=1", 20, 20, 6, 0, 255);
        draw(&mut img, "segundo código", 380, 60, 4, 0, 255);
        let mut r = read(&img);
        r.sort();
        assert_eq!(r, ["https://exemplo.com.br/página?a=1", "segundo código"]);
    }

    #[test]
    fn le_modo_escuro_e_pequeno() {
        let mut img = RgbaImage::from_pixel(400, 300, image::Rgba([20, 20, 20, 255]));
        draw(&mut img, "invertido", 30, 30, 5, 255, 20);
        assert_eq!(read(&img), ["invertido"]);
        let mut img = RgbaImage::from_pixel(120, 120, image::Rgba([255; 4]));
        draw(&mut img, "pequeno", 10, 10, 2, 0, 255);
        assert_eq!(read(&img), ["pequeno"]);
        assert!(read(&RgbaImage::from_pixel(200, 200, image::Rgba([128, 90, 30, 255]))).is_empty());
    }
}
