//! Reconhecimento de texto (OCR) local: nada é enviado para a internet.
//! Windows: motor nativo `Windows.Media.Ocr`. Linux: `tesseract` instalado no sistema.

use anyhow::{anyhow, bail, Context, Result};
use image::RgbaImage;

/// Idiomas disponíveis nesta máquina (etiqueta BCP-47 no Windows; código do tesseract no Linux).
pub fn languages() -> Vec<String> {
    imp::languages()
}

/// Reconhece o texto. `lang` vazio = automático (idiomas do usuário).
pub fn recognize(img: &RgbaImage, lang: &str) -> Result<String> {
    // Texto de tela é pequeno para os motores de OCR: ampliar melhora bastante a leitura.
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        bail!("imagem vazia");
    }
    let side = w.max(h) as f32;
    let k = (if side < 2000.0 { 2.0f32 } else { 1.0 }).min(imp::MAX_SIDE / side);
    let scaled;
    let img = if (k - 1.0).abs() < 0.01 {
        img
    } else {
        let size = |v: u32| ((v as f32 * k) as u32).max(1);
        scaled = image::imageops::resize(img, size(w), size(h), image::imageops::FilterType::CatmullRom);
        &scaled
    };
    imp::recognize(img, lang).map(|t| t.trim().to_string())
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::{
        core::HSTRING,
        Globalization::Language,
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Security::Cryptography::CryptographicBuffer,
        Win32::System::Com::CoIncrementMTAUsage,
    };

    pub const MAX_SIDE: f32 = 9900.0; // OcrEngine::MaxImageDimension = 10000

    /// As APIs WinRT esperam uma thread MTA; a principal é STA por causa das janelas.
    /// O MTA fica ativo até o fim do processo: o crate `windows` guarda as fábricas WinRT em
    /// cache, e encerrar o COM entre chamadas deixaria esse cache apontando para memória liberada.
    fn in_mta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        static MTA: std::sync::Once = std::sync::Once::new();
        MTA.call_once(|| unsafe {
            let _ = CoIncrementMTAUsage();
        });
        std::thread::spawn(f).join().ok()
    }

    pub fn languages() -> Vec<String> {
        in_mta(|| {
            OcrEngine::AvailableRecognizerLanguages()
                .map(|l| l.into_iter().filter_map(|l| l.LanguageTag().ok()).map(|t| t.to_string_lossy()).collect())
                .unwrap_or_default()
        })
        .unwrap_or_default()
    }

    pub fn recognize(img: &RgbaImage, lang: &str) -> Result<String> {
        let (w, h) = img.dimensions();
        let mut bgra = img.as_raw().clone();
        for p in bgra.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        let lang = lang.trim().to_string();
        in_mta(move || -> Result<String> {
            let engine = if lang.is_empty() {
                OcrEngine::TryCreateFromUserProfileLanguages()
            } else {
                OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from(lang.as_str()))?)
            }
            .map_err(|_| {
                anyhow!("nenhum idioma de OCR instalado — adicione em Configurações do Windows › Hora e idioma › Idioma e região")
            })?;
            let buf = CryptographicBuffer::CreateFromByteArray(&bgra)?;
            let bmp = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
            let result = engine.RecognizeAsync(&bmp)?.get().context("OCR do Windows")?;
            let mut lines = Vec::new();
            for line in result.Lines()? {
                lines.push(line.Text()?.to_string_lossy());
            }
            Ok(lines.join("\n"))
        })
        .ok_or_else(|| anyhow!("o OCR travou"))?
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    pub const MAX_SIDE: f32 = 30000.0;

    pub fn languages() -> Vec<String> {
        Command::new("tesseract")
            .arg("--list-langs")
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .skip(1)
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty() && l != "osd")
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn recognize(img: &RgbaImage, lang: &str) -> Result<String> {
        let lang = if lang.trim().is_empty() {
            let have = languages();
            let pick: Vec<&str> = ["por", "eng"].into_iter().filter(|l| have.iter().any(|h| h == l)).collect();
            pick.join("+")
        } else {
            lang.trim().to_string()
        };
        let png = crate::config::encode_png(img)?;
        let mut cmd = Command::new("tesseract");
        cmd.args(["stdin", "stdout"]);
        if !lang.is_empty() {
            cmd.args(["-l", &lang]);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| anyhow!("o tesseract não está instalado (Fedora: sudo dnf install tesseract tesseract-langpack-por)"))?;
        // O tesseract lê toda a entrada antes de escrever, então não há risco de bloqueio mútuo.
        child.stdin.take().context("tesseract sem entrada")?.write_all(&png)?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            bail!("tesseract: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use ab_glyph::{Font, FontVec, PxScale, ScaleFont};

    /// Desenha texto preto em fundo branco (tamanho comum de interface).
    fn text_image(text: &str) -> RgbaImage {
        let font = FontVec::try_from_vec(std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap()).unwrap();
        let sf = font.as_scaled(PxScale::from(22.0));
        let mut img = RgbaImage::from_pixel(560, 110, image::Rgba([255; 4]));
        for (row, line) in text.lines().enumerate() {
            let mut x = 16.0;
            for c in line.chars() {
                let mut g = sf.scaled_glyph(c);
                g.position = ab_glyph::point(x, 36.0 + row as f32 * 34.0);
                x += sf.h_advance(g.id);
                if let Some(o) = font.outline_glyph(g) {
                    let b = o.px_bounds();
                    o.draw(|gx, gy, v| {
                        let l = ((1.0 - v.min(1.0)) * 255.0) as u8;
                        img.put_pixel(b.min.x as u32 + gx, b.min.y as u32 + gy, image::Rgba([l, l, l, 255]));
                    });
                }
            }
        }
        img
    }

    #[test]
    fn le_texto() {
        if languages().is_empty() {
            return; // máquina sem pacote de OCR
        }
        // Chamadas repetidas, em threads diferentes, como no uso real.
        for _ in 0..3 {
            assert!(recognize(&text_image("Teste"), "").unwrap().contains("Teste"));
        }
        let out = recognize(&text_image("Pinheiro captura de tela\nTotal: 1234"), "").unwrap();
        println!("OCR: {out:?} idiomas: {:?}", languages());
        assert!(out.contains("Pinheiro captura de tela"));
        assert!(out.lines().nth(1).unwrap().contains("1234"));
    }
}
