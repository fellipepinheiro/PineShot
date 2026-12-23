//! Fluxos de trabalho: cada um junta uma ação, um atalho e as próprias tarefas pós-captura.

use crate::{
    app::Command,
    audio::AudioSource,
    config::{AfterCapture, UploaderChoice},
    upload::CustomUploader,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Region,
    Fullscreen,
    ActiveWindow,
    Monitor,
    Scroll,
    RecordVideo,
    RecordGif,
    Ocr,
    Qr,
}

impl Action {
    pub const ALL: [Action; 9] = [
        Self::Region,
        Self::Fullscreen,
        Self::ActiveWindow,
        Self::Monitor,
        Self::Scroll,
        Self::RecordVideo,
        Self::RecordGif,
        Self::Ocr,
        Self::Qr,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Region => "Capturar região",
            Self::Fullscreen => "Capturar tela inteira",
            Self::ActiveWindow => "Capturar janela ativa",
            Self::Monitor => "Capturar monitor atual",
            Self::Scroll => "Captura com rolagem",
            Self::RecordVideo => "Gravar vídeo (MP4)",
            Self::RecordGif => "Gravar GIF",
            Self::Ocr => "Copiar texto da tela (OCR)",
            Self::Qr => "Ler QR code",
        }
    }

    pub fn command(self) -> Command {
        match self {
            Self::Region => Command::CaptureRegion,
            Self::Fullscreen => Command::CaptureFullscreen,
            Self::ActiveWindow => Command::CaptureActiveWindow,
            Self::Monitor => Command::CaptureMonitor,
            Self::Scroll => Command::CaptureScroll,
            Self::RecordVideo => Command::RecordVideo,
            Self::RecordGif => Command::RecordGif,
            Self::Ocr => Command::Ocr,
            Self::Qr => Command::ReadQr,
        }
    }

    pub fn is_recording(self) -> bool {
        matches!(self, Self::RecordVideo | Self::RecordGif)
    }

    /// OCR e QR code produzem texto, não uma imagem para salvar ou enviar.
    pub fn is_text(self) -> bool {
        matches!(self, Self::Ocr | Self::Qr)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Workflow {
    pub id: u64,
    pub name: String,
    pub action: Action,
    pub hotkey: String,
    pub delay_secs: f32,
    pub audio: AudioSource,
    pub after: AfterCapture,
    /// `None` = o destino padrão das configurações.
    pub uploader: Option<UploaderChoice>,
    /// Nome do uploader, quando `uploader` é `Custom`.
    pub custom_uploader: String,
}

impl Default for Workflow {
    fn default() -> Self {
        Self {
            id: 0,
            name: "Novo fluxo".into(),
            action: Action::Region,
            hotkey: String::new(),
            delay_secs: 0.0,
            audio: AudioSource::None,
            after: AfterCapture::default(),
            uploader: None,
            custom_uploader: String::new(),
        }
    }
}

/// Opções efetivas de uma execução, vindas das configurações ou de um fluxo.
#[derive(Clone, Debug)]
pub struct Job {
    pub name: Option<String>,
    pub after: AfterCapture,
    pub uploader: Option<CustomUploader>,
    pub shortener: Option<CustomUploader>,
    pub delay: f32,
    pub audio: AudioSource,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn configuracao_antiga_continua_valida() {
        // settings.json da versão 0.1 não tem os campos novos.
        let s: Settings = serde_json::from_str(r#"{"after":{"upload":true},"hotkeys":{"region":"F9"},"active_custom":2}"#).unwrap();
        assert!(s.after.upload && !s.after.shorten_url);
        assert_eq!(s.hotkeys.region, "F9");
        assert!(s.hotkeys.ocr.is_empty() && s.workflows.is_empty());
        assert_eq!(s.audio, AudioSource::None);
    }

    #[test]
    fn fluxo_usa_as_proprias_opcoes() {
        let mut s = Settings::default();
        for n in ["a", "b"] {
            s.custom_uploaders.push(CustomUploader { name: n.into(), ..Default::default() });
        }
        s.uploader = UploaderChoice::Custom;
        let mut w = Workflow { uploader: Some(UploaderChoice::Custom), custom_uploader: "b".into(), delay_secs: 2.0, ..Default::default() };
        w.after.upload = true;
        let j = s.workflow_job(&w);
        assert_eq!(j.uploader.unwrap().name, "b");
        assert!(j.after.upload && !s.default_job().after.upload);
        assert_eq!(j.delay, 2.0);
        w.uploader = None;
        assert_eq!(s.workflow_job(&w).uploader.unwrap().name, "a");
        // Sobrevive a salvar e carregar.
        s.workflows.push(w);
        let s2: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(s2.workflows[0].delay_secs, 2.0);
    }
}
