//! Configurações persistentes (%APPDATA%\PineShot\settings.json).

use crate::{
    audio::AudioSource,
    upload::CustomUploader,
    workflow::{Job, Workflow},
};
use anyhow::{Context, Result};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageFormat {
    Png,
    Jpeg,
}

impl ImageFormat {
    pub fn ext(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum UploaderChoice {
    None,
    Imgur,
    Custom,
}

/// Serviço usado para encurtar links.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShortenerChoice {
    IsGd,
    VGd,
    TinyUrl,
    Custom,
}

impl ShortenerChoice {
    pub const ALL: [ShortenerChoice; 4] = [Self::IsGd, Self::VGd, Self::TinyUrl, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::IsGd => "is.gd",
            Self::VGd => "v.gd (mostra o destino antes de abrir)",
            Self::TinyUrl => "TinyURL",
            Self::Custom => "Personalizado (.sxcu)",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AfterCapture {
    pub open_editor: bool,
    pub save_file: bool,
    pub copy_image: bool,
    pub upload: bool,
    /// Encurta o link do upload antes de copiar.
    pub shorten_url: bool,
    pub copy_url: bool,
    pub notify: bool,
}

impl Default for AfterCapture {
    fn default() -> Self {
        Self { open_editor: false, save_file: true, copy_image: true, upload: false, shorten_url: false, copy_url: true, notify: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct HotkeySettings {
    pub region: String,
    pub fullscreen: String,
    pub active_window: String,
    pub monitor: String,
    pub color_picker: String,
    pub record_video: String,
    pub record_gif: String,
    pub ocr: String,
    pub qr: String,
    pub scroll: String,
    pub shorten: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            region: "Ctrl+PrintScreen".into(),
            fullscreen: "PrintScreen".into(),
            active_window: "Alt+PrintScreen".into(),
            monitor: "Shift+PrintScreen".into(),
            color_picker: String::new(),
            record_video: "Ctrl+Shift+PrintScreen".into(),
            record_gif: "Ctrl+Alt+PrintScreen".into(),
            ocr: String::new(),
            qr: String::new(),
            scroll: String::new(),
            shorten: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub open_main_on_start: bool,
    pub start_with_windows: bool,
    pub capture_delay_secs: f32,
    pub include_cursor: bool,
    /// Ferramentas de anotação ao vivo na seleção de região.
    pub region_annotate: bool,
    pub video_fps: u32,
    pub gif_fps: u32,
    /// Áudio gravado junto com o MP4.
    pub audio: AudioSource,
    /// Idioma do OCR (vazio = automático).
    pub ocr_language: String,
    pub after: AfterCapture,
    pub save_folder: PathBuf,
    pub monthly_subfolder: bool,
    pub filename_pattern: String,
    pub image_format: ImageFormat,
    pub jpeg_quality: u8,
    pub hotkeys: HotkeySettings,
    pub uploader: UploaderChoice,
    pub imgur_client_id: String,
    pub custom_uploaders: Vec<CustomUploader>,
    pub active_custom: usize,
    pub shortener: ShortenerChoice,
    pub custom_shorteners: Vec<CustomUploader>,
    pub active_shortener: usize,
    pub workflows: Vec<Workflow>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            open_main_on_start: true,
            start_with_windows: false,
            capture_delay_secs: 0.0,
            include_cursor: false,
            region_annotate: true,
            video_fps: 30,
            gif_fps: 15,
            audio: AudioSource::None,
            ocr_language: String::new(),
            after: AfterCapture::default(),
            save_folder: default_save_folder(),
            monthly_subfolder: true,
            filename_pattern: "PineShot_%Y-%m-%d_%H-%M-%S".into(),
            image_format: ImageFormat::Png,
            jpeg_quality: 90,
            hotkeys: HotkeySettings::default(),
            uploader: UploaderChoice::None,
            imgur_client_id: String::new(),
            custom_uploaders: Vec::new(),
            active_custom: 0,
            shortener: ShortenerChoice::IsGd,
            custom_shorteners: Vec::new(),
            active_shortener: 0,
            workflows: Vec::new(),
        }
    }
}

pub fn default_save_folder() -> PathBuf {
    dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("PineShot")
}

pub fn config_dir() -> PathBuf {
    let dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("PineShot");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(settings_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(settings_path(), json);
        }
    }

    /// Pasta onde a próxima captura será salva.
    pub fn output_dir(&self) -> PathBuf {
        let mut dir = self.save_folder.clone();
        if self.monthly_subfolder {
            dir.push(chrono::Local::now().format("%Y-%m").to_string());
        }
        dir
    }

    pub fn next_file_path(&self) -> PathBuf {
        self.next_path_with_ext(self.image_format.ext())
    }

    pub fn next_path_with_ext(&self, ext: &str) -> PathBuf {
        let dir = self.output_dir();
        let name = render_pattern(&self.filename_pattern);
        unique_path(&dir, &name, ext)
    }

    pub fn active_uploader(&self) -> Option<CustomUploader> {
        match self.uploader {
            UploaderChoice::None => None,
            UploaderChoice::Imgur => Some(CustomUploader::imgur(&self.imgur_client_id)),
            UploaderChoice::Custom => self.custom_uploaders.get(self.active_custom).cloned(),
        }
    }
}

impl Settings {
    pub fn active_shortener(&self) -> Option<CustomUploader> {
        Some(match self.shortener {
            ShortenerChoice::IsGd => CustomUploader::simple_shortener("is.gd", "https://is.gd/create.php?format=simple&url={input}"),
            ShortenerChoice::VGd => CustomUploader::simple_shortener("v.gd", "https://v.gd/create.php?format=simple&url={input}"),
            ShortenerChoice::TinyUrl => CustomUploader::simple_shortener("TinyURL", "https://tinyurl.com/api-create.php?url={input}"),
            ShortenerChoice::Custom => return self.custom_shorteners.get(self.active_shortener).cloned(),
        })
    }

    /// Opções das capturas comuns (fora dos fluxos de trabalho).
    pub fn default_job(&self) -> Job {
        Job {
            name: None,
            after: self.after.clone(),
            uploader: self.active_uploader(),
            shortener: self.active_shortener(),
            delay: self.capture_delay_secs,
            audio: self.audio,
        }
    }

    /// Opções de um fluxo de trabalho.
    pub fn workflow_job(&self, w: &Workflow) -> Job {
        Job {
            name: Some(w.name.clone()),
            after: w.after.clone(),
            uploader: match w.uploader {
                None => self.active_uploader(),
                Some(UploaderChoice::None) => None,
                Some(UploaderChoice::Imgur) => Some(CustomUploader::imgur(&self.imgur_client_id)),
                // Por nome: a posição na lista muda quando um uploader é excluído.
                Some(UploaderChoice::Custom) => self.custom_uploaders.iter().find(|u| u.name == w.custom_uploader).cloned(),
            },
            shortener: self.active_shortener(),
            delay: w.delay_secs,
            audio: w.audio,
        }
    }

    pub fn workflow(&self, id: u64) -> Option<&Workflow> {
        self.workflows.iter().find(|w| w.id == id)
    }
}

/// Aplica o padrão de nome (formato strftime) e remove caracteres inválidos.
pub fn render_pattern(pattern: &str) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let now = chrono::Local::now();
    if write!(s, "{}", now.format(pattern)).is_err() || s.trim().is_empty() {
        s = now.format("PineShot_%Y-%m-%d_%H-%M-%S").to_string();
    }
    s.chars()
        .map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c })
        .collect()
}

fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut i = 1;
    while p.exists() {
        p = dir.join(format!("{stem}_{i}.{ext}"));
        i += 1;
    }
    p
}

pub fn save_image(img: &RgbaImage, path: &Path, quality: u8) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("criar pasta de destino")?;
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    if ext == "jpg" || ext == "jpeg" {
        let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
        let file = std::fs::File::create(path)?;
        let mut w = std::io::BufWriter::new(file);
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, quality.clamp(1, 100));
        rgb.write_with_encoder(enc)?;
    } else {
        img.save_with_format(path, image::ImageFormat::Png)?;
    }
    Ok(())
}

pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)?;
    Ok(buf.into_inner())
}

/// Liga/desliga a inicialização com a sessão (Linux: ~/.config/autostart/pineshot.desktop).
#[cfg(target_os = "linux")]
pub fn set_start_with_windows(enable: bool) -> Result<()> {
    let dir = dirs::config_dir().ok_or_else(|| anyhow::anyhow!("sem pasta de configuração"))?.join("autostart");
    let file = dir.join("pineshot.desktop");
    if enable {
        std::fs::create_dir_all(&dir)?;
        // Dentro de um AppImage, o executável real é o próprio arquivo .AppImage.
        let exe = std::env::var_os("APPIMAGE").map(PathBuf::from).unwrap_or(std::env::current_exe()?);
        std::fs::write(
            &file,
            format!(
                "[Desktop Entry]\nType=Application\nName=PineShot\nExec=\"{}\" --silent\nIcon=pineshot\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            ),
        )?;
    } else {
        let _ = std::fs::remove_file(&file);
    }
    Ok(())
}

/// Liga/desliga a inicialização com o Windows (HKCU\...\Run).
#[cfg(windows)]
pub fn set_start_with_windows(enable: bool) -> Result<()> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    use winreg::RegKey;
    let run = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", KEY_SET_VALUE)?;
    if enable {
        let exe = std::env::current_exe()?;
        run.set_value("PineShot", &format!("\"{}\" --silent", exe.display()))?;
    } else {
        let _ = run.delete_value("PineShot");
    }
    Ok(())
}
