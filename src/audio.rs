//! Áudio da gravação: som do sistema (loopback) e/ou microfone.
//!
//! Windows: WASAPI em modo compartilhado, já convertido para PCM 16 bits, 48 kHz, estéreo.
//! Linux: o próprio ffmpeg lê do PulseAudio/PipeWire (ver `record.rs`); aqui fica só a escolha.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AudioSource {
    #[default]
    None,
    System,
    Microphone,
    Both,
}

impl AudioSource {
    pub const ALL: [AudioSource; 4] = [Self::None, Self::System, Self::Microphone, Self::Both];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Sem áudio",
            Self::System => "Som do sistema",
            Self::Microphone => "Microfone",
            Self::Both => "Sistema + microfone",
        }
    }
    pub fn system(self) -> bool {
        matches!(self, Self::System | Self::Both)
    }
    pub fn mic(self) -> bool {
        matches!(self, Self::Microphone | Self::Both)
    }
}

#[cfg(windows)]
pub use win::{Capture, Chunk, RATE};

#[cfg(windows)]
mod win {
    use super::AudioSource;
    use anyhow::{anyhow, Context, Result};
    use std::{
        collections::VecDeque,
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc::{channel, Sender},
            Arc,
        },
        thread::JoinHandle,
        time::{Duration, Instant},
    };
    use windows::Win32::{
        Media::Audio::*,
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED},
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
        },
    };

    pub const RATE: u32 = 48_000;
    /// Folga antes de mixar, para os pacotes dos dois dispositivos chegarem.
    const LATENCY: u64 = RATE as u64 / 5;
    /// Diferença tolerada entre o relógio do dispositivo e o do vídeo (20 ms).
    const TOLERANCE: i64 = RATE as i64 / 50;

    type Sample = [i16; 2];

    /// Trecho de PCM 16 bits estéreo pronto para o codificador.
    pub struct Chunk {
        pub pcm: Vec<u8>,
        /// Posição desde o início da gravação, em amostras.
        pub start: u64,
        pub frames: u32,
    }

    /// Fila de uma fonte, alinhada ao relógio da gravação. O loopback não entrega nada
    /// enquanto o computador está em silêncio, então as lacunas viram zeros.
    #[derive(Default)]
    struct Track {
        base: u64,
        buf: VecDeque<Sample>,
    }

    impl Track {
        fn end(&self) -> u64 {
            self.base + self.buf.len() as u64
        }

        fn push(&mut self, at: Option<i64>, frames: &[Sample]) {
            let mut skip = 0usize;
            if let Some(at) = at {
                let gap = at - self.end() as i64;
                if gap > TOLERANCE {
                    self.buf.extend(std::iter::repeat([0, 0]).take(gap as usize));
                } else if gap < -TOLERANCE {
                    skip = (-gap) as usize;
                }
            }
            self.buf.extend(frames.iter().skip(skip));
        }

        /// Soma (com saturação) as amostras até `end` em `out` e avança.
        fn mix_into(&mut self, out: &mut [Sample]) {
            for o in out.iter_mut() {
                if let Some(s) = self.buf.pop_front() {
                    o[0] = o[0].saturating_add(s[0]);
                    o[1] = o[1].saturating_add(s[1]);
                }
            }
            self.base += out.len() as u64;
        }
    }

    struct Device {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        track: Track,
        failed: bool,
    }

    impl Device {
        unsafe fn open(loopback: bool) -> Result<Self> {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = devices
                .GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eConsole)
                .context("nenhum dispositivo padrão")?;
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
            let fmt = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 2,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 4,
                nBlockAlign: 4,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if loopback {
                flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            }
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 20_000_000, 0, &fmt, None)?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Self { client, capture, track: Track::default(), failed: false })
        }

        /// Lê os pacotes disponíveis. `origin` = início da gravação no relógio QPC (100 ns).
        unsafe fn drain(&mut self, origin: i64) -> Result<()> {
            while self.capture.GetNextPacketSize()? > 0 {
                let mut data: *mut u8 = std::ptr::null_mut();
                let (mut n, mut flags, mut qpc) = (0u32, 0u32, 0u64);
                self.capture.GetBuffer(&mut data, &mut n, &mut flags, None, Some(&mut qpc))?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                let bad_time = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0;
                let samples: Vec<Sample> = if silent {
                    vec![[0, 0]; n as usize]
                } else {
                    (0..n as usize).map(|i| std::ptr::read_unaligned((data as *const Sample).add(i))).collect()
                };
                self.capture.ReleaseBuffer(n)?;
                let at = (qpc as i64 - origin) * RATE as i64 / 10_000_000;
                if at + n as i64 <= 0 {
                    continue; // anterior ao início da gravação
                }
                let head = (-at).max(0) as usize;
                self.track.push((!bad_time).then_some(at.max(0)), &samples[head.min(samples.len())..]);
            }
            Ok(())
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            unsafe {
                let _ = self.client.Stop();
            }
        }
    }

    fn qpc_100ns() -> i64 {
        let (mut c, mut f) = (0i64, 0i64);
        unsafe {
            let _ = QueryPerformanceCounter(&mut c);
            let _ = QueryPerformanceFrequency(&mut f);
        }
        (c as i128 * 10_000_000 / f.max(1) as i128) as i64
    }

    /// Dispositivos abertos, aguardando o início da gravação.
    pub struct Capture {
        go: Sender<(Instant, Box<dyn FnMut(Chunk) -> bool + Send>)>,
        thread: JoinHandle<Option<String>>,
        /// Fontes que não puderam ser abertas.
        pub warning: Option<String>,
    }

    impl Capture {
        /// Abre as fontes pedidas. Falha só se nenhuma estiver disponível.
        pub fn open(source: AudioSource, stop: Arc<AtomicBool>) -> Result<Self> {
            let (ready_tx, ready_rx) = channel::<(usize, Vec<String>)>();
            let (go, go_rx) = channel::<(Instant, Box<dyn FnMut(Chunk) -> bool + Send>)>();
            let thread = std::thread::spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let mut devs = Vec::new();
                let mut errs = Vec::new();
                for (on, loopback, name) in [(source.system(), true, "som do sistema"), (source.mic(), false, "microfone")] {
                    if on {
                        match Device::open(loopback) {
                            Ok(d) => devs.push((name, d)),
                            Err(e) => errs.push(format!("{name}: {e:#}")),
                        }
                    }
                }
                let _ = ready_tx.send((devs.len(), errs));
                let mut lost = None;
                if let Ok((start, mut sink)) = go_rx.recv() {
                    lost = run(&mut devs, start, &stop, &mut *sink);
                }
                drop(devs); // antes de encerrar o COM
                CoUninitialize();
                lost
            });
            let (count, errs) = ready_rx.recv().map_err(|_| anyhow!("a captura de áudio travou"))?;
            if count == 0 {
                return Err(anyhow!("{}", errs.join("; ")));
            }
            Ok(Self { go, thread, warning: (!errs.is_empty()).then(|| errs.join("; ")) })
        }

        /// Começa a entregar trechos a `sink` (que devolve `false` para encerrar).
        pub fn start(self, start: Instant, sink: impl FnMut(Chunk) -> bool + Send + 'static) -> JoinHandle<Option<String>> {
            let _ = self.go.send((start, Box::new(sink)));
            self.thread
        }
    }

    unsafe fn run(devs: &mut [(&str, Device)], start: Instant, stop: &AtomicBool, sink: &mut dyn FnMut(Chunk) -> bool) -> Option<String> {
        let origin = qpc_100ns() - (start.elapsed().as_nanos() / 100) as i64;
        let mut lost = None;
        let mut done = 0u64;
        loop {
            let stopping = stop.load(Ordering::SeqCst);
            for (name, d) in devs.iter_mut().filter(|(_, d)| !d.failed) {
                // Ex.: fone desconectado no meio da gravação — segue em silêncio nessa fonte.
                if let Err(e) = d.drain(origin) {
                    d.failed = true;
                    lost = Some(format!("{name} interrompido: {e:#}"));
                }
            }
            let now = (start.elapsed().as_nanos() * RATE as u128 / 1_000_000_000) as u64;
            let target = if stopping { now } else { now.saturating_sub(LATENCY) };
            while done < target {
                let n = (target - done).min(RATE as u64 / 10) as usize;
                let mut mix = vec![[0i16; 2]; n];
                for (_, d) in devs.iter_mut() {
                    d.track.mix_into(&mut mix);
                }
                let pcm = mix.iter().flat_map(|s| [s[0].to_le_bytes(), s[1].to_le_bytes()]).flatten().collect();
                if !sink(Chunk { pcm, start: done, frames: n as u32 }) {
                    return lost;
                }
                done += n as u64;
            }
            if stopping {
                return lost;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn track_alinha_ao_relogio() {
            let mut t = Track::default();
            // Silêncio inicial: o primeiro pacote chega na amostra 5000.
            t.push(Some(5000), &[[7, 7]; 100]);
            assert_eq!(t.end(), 5100);
            // Pequena diferença de relógio é ignorada; atraso grande descarta a parte repetida.
            t.push(Some(5110), &[[8, 8]; 100]);
            assert_eq!(t.end(), 5200);
            t.push(Some(3200), &[[9, 9]; 2100]);
            assert_eq!(t.end(), 5300);
            let mut out = vec![[0i16; 2]; 5000];
            t.mix_into(&mut out);
            assert!(out.iter().all(|s| *s == [0, 0]));
            let mut out = vec![[i16::MAX, 1]; 1];
            t.mix_into(&mut out);
            assert_eq!(out[0], [i16::MAX, 8]);
            // Além do que há na fila: completa com silêncio e o tempo continua andando.
            let mut out = vec![[0i16; 2]; 1000];
            t.mix_into(&mut out);
            assert_eq!(t.end(), 6001);
        }
    }
}
