//! Gravação de tela: MP4 (H.264 + AAC via Media Foundation do Windows) ou GIF animado.

use crate::{
    app::{notify, set_clipboard_text, Command, Core},
    audio::AudioSource,
    branding::{self, MINT},
    capture::{self, IRect},
    history::HistoryItem,
    overlay,
    workflow::Job,
};
use anyhow::{anyhow, Context, Result};
use eframe::egui::{self, Color32, RichText};
use std::{
    cell::RefCell,
    path::Path,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, Receiver},
        Arc,
    },
    time::{Duration, Instant},
};

const BAR_TITLE: &str = "PineShot Gravando";

struct Frame {
    bgra: Vec<u8>,
    /// Tempo desde o início, em unidades de 100 ns.
    t100: i64,
}

/// O que chega ao codificador.
enum Msg {
    Video(Frame),
    #[cfg(windows)]
    Audio(crate::audio::Chunk),
}

pub struct Stats {
    pub frames: u32,
    pub dropped: u32,
    pub seconds: f32,
    /// Problema com o áudio que não impediu a gravação.
    pub warning: Option<String>,
}

/// Seleciona a área, grava até o usuário parar e processa o arquivo.
pub fn run_recording(core: &Rc<RefCell<Core>>, gif: bool, cursor: bool, job: &Job) {
    #[cfg(target_os = "linux")]
    if capture::is_wayland() {
        let msg = "A gravação de tela ainda não está disponível no Wayland (Fedora padrão). \
                   As capturas de imagem funcionam normalmente.";
        core.borrow_mut().status = msg.into();
        notify(msg);
        return;
    }
    let vs = capture::virtual_screen();
    let shot = match capture::capture_rect(vs, false) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            core.borrow_mut().status = format!("Falha na captura: {e}");
            return;
        }
    };
    let rect = match overlay::run(shot, vs, capture::visible_windows(), capture::monitors(), overlay::Mode::Region, false) {
        overlay::Outcome::Region(r) => r.offset(vs.x, vs.y),
        _ => return,
    };
    // O H.264 exige dimensões pares.
    let rect = IRect::new(rect.x, rect.y, (rect.w & !1).max(2), (rect.h & !1).max(2));

    let (path, fps) = {
        let c = core.borrow();
        let fps = if gif { c.settings.gif_fps } else { c.settings.video_fps }.clamp(1, 60);
        (c.settings.next_path_with_ext(if gif { "gif" } else { "mp4" }), fps)
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }

    let stop = Arc::new(AtomicBool::new(false));
    let audio = if gif { AudioSource::None } else { job.audio };
    let worker = {
        let (stop, path) = (stop.clone(), path.clone());
        std::thread::spawn(move || record(rect, gif, fps, cursor, audio, &path, stop))
    };

    let border = Border::show(rect);
    let keep = control_bar(core.clone(), rect, gif, stop.clone());
    stop.store(true, Ordering::SeqCst);
    drop(border);
    if gif {
        core.borrow_mut().status = "Finalizando o GIF…".into();
    }
    let result = worker.join().unwrap_or_else(|_| Err(anyhow!("a gravação travou")));

    let mut c = core.borrow_mut();
    match result {
        Ok(_) if !keep => {
            let _ = std::fs::remove_file(&path);
            c.status = "Gravação descartada.".into();
        }
        Ok(stats) => {
            let kind = if gif { "GIF" } else { "Vídeo MP4" };
            let id = c.history.add(HistoryItem {
                kind: match &job.name {
                    Some(n) => format!("{kind} · {n}"),
                    None => kind.into(),
                },
                file_path: Some(path.clone()),
                width: rect.w as u32,
                height: rect.h as u32,
                ..Default::default()
            });
            let mut msg = format!(
                "{kind} gravado: {:.1}s, {} quadros{}",
                stats.seconds,
                stats.frames,
                if stats.dropped > 0 { format!(" ({} descartados)", stats.dropped) } else { String::new() }
            );
            if let Some(w) = &stats.warning {
                msg.push_str(&format!(" — áudio: {w}"));
            }
            if job.after.copy_image {
                set_clipboard_text(&path.display().to_string());
                msg.push_str(" — caminho copiado");
            }
            if job.after.upload {
                if let (Some(up), Ok(data)) = (job.uploader.clone(), std::fs::read(&path)) {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("video").to_string();
                    c.start_upload(up, job, name, data, Some(id));
                }
            }
            if job.after.notify {
                notify(&format!("{msg}\n{}", path.display()));
            }
            c.status = msg;
        }
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            c.status = format!("Falha na gravação: {e:#}");
            notify(&c.status);
        }
    }
}

/// Laço de captura (esta thread) + codificação (outra thread).
fn record(rect: IRect, gif: bool, fps: u32, cursor: bool, audio: AudioSource, path: &Path, stop: Arc<AtomicBool>) -> Result<Stats> {
    let (tx, rx) = sync_channel::<Msg>(90);
    // Os dispositivos são abertos antes do codificador: o MP4 precisa saber se haverá faixa de áudio.
    #[allow(unused_mut)]
    let mut warning: Option<String> = None;
    #[cfg(windows)]
    let capture_audio = if audio == AudioSource::None {
        None
    } else {
        match crate::audio::Capture::open(audio, stop.clone()) {
            Ok(mut c) => {
                warning = c.warning.take();
                Some(c)
            }
            Err(e) => {
                warning = Some(format!("gravado sem som ({e:#})"));
                None
            }
        }
    };
    #[cfg(windows)]
    let audio = if capture_audio.is_some() { audio } else { AudioSource::None };
    let (w, h) = (rect.w as u32, rect.h as u32);
    let enc_path = path.to_path_buf();
    let encoder = std::thread::spawn(move || {
        if gif {
            encode_gif(&enc_path, w, h, fps, rx)
        } else {
            encode_mp4(&enc_path, w, h, fps, audio, rx)
        }
    });

    let start = Instant::now();
    #[cfg(windows)]
    let audio_thread = capture_audio.map(|c| {
        let tx = tx.clone();
        c.start(start, move |chunk| tx.send(Msg::Audio(chunk)).is_ok())
    });
    let interval = Duration::from_secs_f64(1.0 / fps as f64);
    let (mut frames, mut dropped) = (0u32, 0u32);
    let mut next = start;
    while !stop.load(Ordering::SeqCst) {
        let bgra = match capture::capture_bgra(rect, cursor) {
            Ok(b) => b,
            Err(e) => {
                stop.store(true, Ordering::SeqCst); // encerra também o áudio
                return Err(e);
            }
        };
        let t100 = (start.elapsed().as_nanos() / 100) as i64;
        match tx.try_send(Msg::Video(Frame { bgra, t100 })) {
            Ok(()) => frames += 1,
            Err(std::sync::mpsc::TrySendError::Full(_)) => dropped += 1,
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break, // o codificador falhou
        }
        next += interval;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
    let seconds = start.elapsed().as_secs_f32();
    stop.store(true, Ordering::SeqCst); // também quando o laço acabou por falha do codificador
    drop(tx);
    #[cfg(windows)]
    if let Some(lost) = audio_thread.and_then(|t| t.join().ok().flatten()) {
        warning = Some(lost);
    }
    encoder.join().map_err(|_| anyhow!("o codificador travou"))??;
    Ok(Stats { frames, dropped, seconds, warning })
}

fn encode_gif(path: &Path, w: u32, h: u32, fps: u32, rx: Receiver<Msg>) -> Result<()> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame as GifFrame, RgbaImage};
    let file = std::io::BufWriter::new(std::fs::File::create(path).context("criar arquivo GIF")?);
    let mut enc = GifEncoder::new_with_speed(file, 10);
    enc.set_repeat(Repeat::Infinite)?;
    let mut pending: Option<(RgbaImage, i64)> = None;
    let push = |enc: &mut GifEncoder<_>, img: RgbaImage, ms: u32| -> Result<()> {
        enc.encode_frame(GifFrame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(ms.max(20), 1)))?;
        Ok(())
    };
    #[allow(irrefutable_let_patterns)]
    for m in rx {
        let Msg::Video(f) = m else { continue };
        let mut px = f.bgra;
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        let img = RgbaImage::from_raw(w, h, px).ok_or_else(|| anyhow!("quadro inválido"))?;
        if let Some((prev, t)) = pending.take() {
            push(&mut enc, prev, ((f.t100 - t) / 10_000) as u32)?;
        }
        pending = Some((img, f.t100));
    }
    if let Some((prev, _)) = pending {
        push(&mut enc, prev, 1000 / fps)?;
    }
    Ok(())
}

/// Linux: envia os quadros ao `ffmpeg` (H.264 com libx264 ou, no Fedora, libopenh264).
#[cfg(not(windows))]
fn encode_mp4(path: &Path, w: u32, h: u32, fps: u32, audio: AudioSource, rx: Receiver<Msg>) -> Result<()> {
    use std::io::Write;
    use std::process::{Command as Proc, Stdio};
    let codecs = Proc::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map_err(|_| anyhow!("o ffmpeg não está instalado (Fedora: sudo dnf install ffmpeg-free)"))?;
    let list = String::from_utf8_lossy(&codecs.stdout);
    let codec = ["libx264", "libopenh264", "h264_vaapi"]
        .into_iter()
        .find(|c| list.contains(c))
        .filter(|c| *c != "h264_vaapi")
        .unwrap_or("mpeg4");
    let mut cmd = Proc::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
    // Áudio pelo PulseAudio (o PipeWire do Fedora é compatível); as fontes abrem antes do vídeo.
    let mut inputs = 0;
    for (on, dev) in [(audio.system(), "@DEFAULT_MONITOR@"), (audio.mic(), "@DEFAULT_SOURCE@")] {
        if on {
            cmd.args(["-thread_queue_size", "1024", "-f", "pulse", "-i", dev]);
            inputs += 1;
        }
    }
    cmd.args(["-thread_queue_size", "64", "-f", "rawvideo", "-pix_fmt", "bgra"])
        .args(["-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-"]);
    if inputs > 0 {
        let video = format!("{inputs}:v");
        if inputs == 2 {
            cmd.args(["-filter_complex", "[0:a][1:a]amix=inputs=2:duration=longest:normalize=0[a]", "-map", &video, "-map", "[a]"]);
        } else {
            cmd.args(["-map", &video, "-map", "0:a"]);
        }
        // O áudio ao vivo não termina sozinho: acaba junto com o vídeo.
        cmd.args(["-c:a", "aac", "-b:a", "160k", "-ar", "48000", "-ac", "2", "-shortest"]);
    }
    let mut child = cmd
        .args(["-c:v", codec, "-pix_fmt", "yuv420p", "-b:v", &format!("{}", ((w as u64 * h as u64 * fps as u64) / 8).clamp(1_000_000, 40_000_000))])
        .args(["-movflags", "+faststart"])
        .arg(path)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("iniciar o ffmpeg")?;
    let mut stdin = child.stdin.take().ok_or_else(|| anyhow!("ffmpeg sem entrada"))?;
    // Taxa fixa: repete/omite quadros conforme o tempo real de captura.
    let step = 10_000_000 / fps as i64;
    let mut written: i64 = 0;
    'frames: for m in rx {
        let Msg::Video(f) = m;
        let target = f.t100 / step + 1;
        while written < target {
            if stdin.write_all(&f.bgra).is_err() {
                break 'frames;
            }
            written += 1;
        }
    }
    drop(stdin);
    let out = child.wait_with_output()?;
    if !out.status.success() {
        anyhow::bail!("ffmpeg falhou: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

#[cfg(windows)]
fn encode_mp4(path: &Path, w: u32, h: u32, fps: u32, audio: AudioSource, rx: Receiver<Msg>) -> Result<()> {
    use windows::core::HSTRING;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).context("MFStartup")?;
        let result = (|| -> Result<()> {
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, None)
                .context("criar arquivo MP4")?;
            let size = ((w as u64) << 32) | h as u64;
            let rate = ((fps as u64) << 32) | 1;
            let bitrate = ((w as u64 * h as u64 * fps as u64) / 8).clamp(1_000_000, 40_000_000) as u32;

            let out = MFCreateMediaType()?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            out.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
            let stream = writer.AddStream(&out).context("H.264 não aceitou estas dimensões")?;

            let inp = MFCreateMediaType()?;
            inp.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            inp.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            inp.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            inp.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
            inp.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            inp.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            inp.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
            writer.SetInputMediaType(stream, &inp, None).context("formato de entrada")?;

            let audio_stream = if audio == AudioSource::None {
                None
            } else {
                use crate::audio::RATE;
                let common = |sub: &windows::core::GUID, bytes_per_sec: u32| -> Result<IMFMediaType> {
                    let t = MFCreateMediaType()?;
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                    t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
                    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                    t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_sec)?;
                    Ok(t)
                };
                let s = writer.AddStream(&common(&MFAudioFormat_AAC, 20_000)?).context("codificador AAC")?;
                let pcm = common(&MFAudioFormat_PCM, RATE * 4)?;
                pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                pcm.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
                writer.SetInputMediaType(s, &pcm, None).context("formato de áudio")?;
                Some(s)
            };
            writer.BeginWriting()?;

            let frame_len = (w * h * 4) as usize;
            let mut prev: Option<Frame> = None;
            let write_to = |stream: u32, data: &[u8], len: usize, t100: i64, dur: i64| -> Result<()> {
                let buf = MFCreateMemoryBuffer(len as u32)?;
                let mut p: *mut u8 = std::ptr::null_mut();
                buf.Lock(&mut p, None, None)?;
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, len.min(data.len()));
                buf.Unlock()?;
                buf.SetCurrentLength(len as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buf)?;
                sample.SetSampleTime(t100)?;
                sample.SetSampleDuration(dur.max(1))?;
                writer.WriteSample(stream, &sample)?;
                Ok(())
            };
            let write = |f: &Frame, dur: i64| write_to(stream, &f.bgra, frame_len, f.t100, dur);
            for m in rx {
                let f = match m {
                    Msg::Video(f) => f,
                    Msg::Audio(a) => {
                        if let Some(s) = audio_stream {
                            let t = |frames: u64| (frames * 10_000_000 / crate::audio::RATE as u64) as i64;
                            write_to(s, &a.pcm, a.pcm.len(), t(a.start), t(a.frames as u64))?;
                        }
                        continue;
                    }
                };
                if let Some(p) = prev.take() {
                    write(&p, f.t100 - p.t100)?;
                }
                prev = Some(f);
            }
            if let Some(p) = prev {
                write(&p, 10_000_000 / fps as i64)?;
            }
            writer.Finalize().context("finalizar MP4")?;
            Ok(())
        })();
        let _ = MFShutdown();
        CoUninitialize();
        result
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn rec(gif: bool, ext: &str, audio: AudioSource) -> (Stats, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("pineshot-test-{audio:?}.{ext}"));
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            s2.store(true, Ordering::SeqCst);
        });
        let stats = record(IRect::new(0, 0, 640, 360), gif, if gif { 10 } else { 30 }, true, audio, &path, stop).unwrap();
        (stats, path)
    }

    #[test]
    fn mp4_records() {
        let (stats, path) = rec(false, "mp4", AudioSource::None);
        let bytes = std::fs::read(&path).unwrap();
        println!("mp4: {} quadros, {} descartados, {} bytes, {}", stats.frames, stats.dropped, bytes.len(), path.display());
        assert!(stats.frames > 30);
        assert_eq!(&bytes[4..8], b"ftyp");
    }

    /// Som do sistema: o arquivo precisa ter uma faixa AAC com a mesma duração do vídeo.
    #[test]
    fn mp4_com_audio() {
        let (stats, path) = rec(false, "mp4", AudioSource::System);
        let bytes = std::fs::read(&path).unwrap();
        let has = |tag: &[u8]| bytes.windows(4).any(|w| w == tag);
        println!("mp4+áudio: {} quadros, aviso {:?}, {} bytes, {}", stats.frames, stats.warning, bytes.len(), path.display());
        assert!(stats.frames > 30 && has(b"avc1"));
        // Sem dispositivo de saída (servidor de CI), grava sem som e avisa.
        assert!(has(b"mp4a") != stats.warning.is_some());
    }

    /// Decodifica a faixa de áudio do MP4 para PCM mono (canal esquerdo).
    fn decode_audio(path: &Path) -> Vec<i16> {
        use windows::{core::HSTRING, Win32::Media::MediaFoundation::*};
        let mut out = Vec::new();
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
            let r = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None).unwrap();
            let s = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
            r.SetCurrentMediaType(s, None, &t).unwrap();
            loop {
                let (mut flags, mut sample) = (0u32, None);
                r.ReadSample(s, 0, None, Some(&mut flags), None, Some(&mut sample)).unwrap();
                if let Some(sample) = sample {
                    let b = sample.ConvertToContiguousBuffer().unwrap();
                    let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
                    b.Lock(&mut p, None, Some(&mut n)).unwrap();
                    let v = std::slice::from_raw_parts(p as *const i16, n as usize / 2);
                    out.extend(v.iter().step_by(2));
                    b.Unlock().unwrap();
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
        }
        out
    }

    /// Toca um tom de 15 kHz aos 0,8 s (distinguível de música tocando) e confere em que instante ele aparece no arquivo.
    /// Manual (faz som): cargo test audio_sincronizado -- --ignored --nocapture
    #[test]
    #[ignore]
    fn audio_sincronizado() {
        use windows::{core::PCWSTR, Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY}};
        let rate = 48_000u32;
        let pcm: Vec<u8> = (0..rate / 2)
            .flat_map(|i| ((((i % 16) as f32 * 15_000.0 * std::f32::consts::TAU / rate as f32).sin() * 1500.0) as i16).to_le_bytes())
            .collect();
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + pcm.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 2).to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend((pcm.len() as u32).to_le_bytes());
        wav.extend(pcm);
        let wav: &'static [u8] = Vec::leak(wav);
        std::thread::spawn(move || unsafe {
            std::thread::sleep(Duration::from_millis(800));
            let _ = PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC);
        });
        let (stats, path) = rec(false, "mp4", AudioSource::System);
        let a = decode_audio(&path);
        let peak = a.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        // Energia em 15 kHz (Goertzel) em janelas de 10 ms.
        let k = 2.0 * (15_000.0 * std::f32::consts::TAU / rate as f32).cos();
        let e: Vec<f32> = a
            .chunks_exact(480)
            .map(|w| {
                let (mut s1, mut s2) = (0f32, 0f32);
                for x in w {
                    let s0 = *x as f32 + k * s1 - s2;
                    s2 = s1;
                    s1 = s0;
                }
                (s1 * s1 + s2 * s2 - k * s1 * s2).max(0.0).sqrt()
            })
            .collect();
        let top = e.iter().cloned().fold(0.0, f32::max);
        let first = e.iter().position(|v| *v > top / 2.0).unwrap_or(0) as f32 / 100.0;
        let len = e.iter().filter(|v| **v > top / 2.0).count() as f32 / 100.0;
        println!("tom: {len:.2}s");
        println!("duração vídeo {:.2}s, áudio {:.2}s; pico {peak}; som em {first:.3}s; aviso {:?}", stats.seconds, a.len() as f32 / rate as f32, stats.warning);
        assert!((a.len() as f32 / rate as f32 - stats.seconds).abs() < 0.25);
        assert!((0.7..1.4).contains(&first) && (0.4..0.6).contains(&len));
    }

    #[test]
    fn gif_records() {
        let (stats, path) = rec(true, "gif", AudioSource::None);
        let dec = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).unwrap();
        use image::AnimationDecoder;
        let n = dec.into_frames().count();
        println!("gif: {} quadros capturados, {} no arquivo, {}", stats.frames, n, path.display());
        assert!(n >= 10);
    }
}

// ───────────────────────── Moldura da área gravada ─────────────────────────

/// Quatro janelas finas vermelhas em volta da área: sempre no topo, sem cliques
/// e excluídas da captura (não aparecem na gravação).
#[cfg(windows)]
pub struct Border {
    hwnds: Vec<windows_sys::Win32::Foundation::HWND>,
}

/// Linux: sem moldura (o servidor gráfico não oferece janelas excluídas da captura).
#[cfg(not(windows))]
pub struct Border;
#[cfg(not(windows))]
impl Border {
    pub fn show(_r: IRect) -> Self {
        Border
    }
}

#[cfg(windows)]
impl Border {
    pub fn show(r: IRect) -> Self {
        use windows_sys::Win32::{
            Graphics::Gdi::CreateSolidBrush,
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, RegisterClassW, SetWindowDisplayAffinity, ShowWindow, SW_SHOWNOACTIVATE,
                WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_EX_LAYERED, WS_POPUP,
                SetLayeredWindowAttributes, LWA_ALPHA,
            },
        };
        const T: i32 = 3;
        let class: Vec<u16> = "PineShotRecBorder\0".encode_utf16().collect();
        let mut hwnds = Vec::new();
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(DefWindowProcW);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hbrBackground = CreateSolidBrush(0x0035_39E5); // COLORREF = 0x00BBGGRR → #E53935
            RegisterClassW(&wc); // falha inofensiva se já registrada

            let vs = capture::virtual_screen();
            let (vx1, vy1) = (vs.x + vs.w, vs.y + vs.h);
            // Fora da área quando houver espaço; senão, na borda (excluída da captura de todo modo).
            let left = (r.x - T).max(vs.x);
            let top = (r.y - T).max(vs.y);
            let right = (r.x + r.w).min(vx1 - T);
            let bottom = (r.y + r.h).min(vy1 - T);
            let w = right + T - left;
            let h = bottom + T - top;
            let pieces = [
                (left, top, w, T),     // cima
                (left, bottom, w, T),  // baixo
                (left, top, T, h),     // esquerda
                (right, top, T, h),    // direita
            ];
            for (x, y, pw, ph) in pieces {
                let hwnd = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_POPUP,
                    x,
                    y,
                    pw,
                    ph,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    hinst,
                    std::ptr::null(),
                );
                if !hwnd.is_null() {
                    SetLayeredWindowAttributes(hwnd, 0, 230, LWA_ALPHA);
                    SetWindowDisplayAffinity(hwnd, 0x11); // WDA_EXCLUDEFROMCAPTURE
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    hwnds.push(hwnd);
                }
            }
        }
        Border { hwnds }
    }
}

#[cfg(windows)]
impl Drop for Border {
    fn drop(&mut self) {
        for h in self.hwnds.drain(..) {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(h);
            }
        }
    }
}

// ───────────────────────── Barra de controle ─────────────────────────

struct BarApp {
    core: Rc<RefCell<Core>>,
    rect: IRect,
    gif: bool,
    start: Instant,
    stop: Arc<AtomicBool>,
    keep: Rc<RefCell<bool>>,
    placed: bool,
}

/// Mostra a barra "REC" (invisível na própria gravação). Retorna `false` se o usuário descartou.
fn control_bar(core: Rc<RefCell<Core>>, rect: IRect, gif: bool, stop: Arc<AtomicBool>) -> bool {
    let keep = Rc::new(RefCell::new(true));
    let k2 = keep.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(BAR_TITLE)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([300.0, 44.0])
            .with_icon(branding::icon_data(64)),
        centered: false,
        ..Default::default()
    };
    let _ = eframe::run_native(
        BAR_TITLE,
        options,
        Box::new(move |cc| {
            branding::apply_theme(&cc.egui_ctx);
            Ok(Box::new(BarApp { core, rect, gif, start: Instant::now(), stop, keep: k2, placed: false }))
        }),
    );
    let k = *keep.borrow();
    k
}

impl BarApp {
    #[cfg(not(windows))]
    fn place(&mut self, _ctx: &egui::Context) {
        let _ = self.rect;
        self.placed = true;
    }

    #[cfg(windows)]
    fn place(&mut self, ctx: &egui::Context) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowW, SetWindowDisplayAffinity, SetWindowPos, HWND_TOPMOST, SWP_NOSIZE, SWP_SHOWWINDOW,
        };
        let title: Vec<u16> = BAR_TITLE.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
            if hwnd.is_null() {
                return;
            }
            // WDA_EXCLUDEFROMCAPTURE: a barra não aparece no vídeo.
            SetWindowDisplayAffinity(hwnd, 0x11);
            let ppp = ctx.pixels_per_point();
            let (bw, bh) = ((300.0 * ppp) as i32, (44.0 * ppp) as i32);
            let vs = capture::virtual_screen();
            let x = (self.rect.x + self.rect.w / 2 - bw / 2).clamp(vs.x, vs.x + vs.w - bw);
            // Abaixo da área; se não couber, acima; senão, dentro (excluída da captura de qualquer forma).
            let y = if self.rect.y + self.rect.h + 8 + bh <= vs.y + vs.h {
                self.rect.y + self.rect.h + 8
            } else if self.rect.y - 8 - bh >= vs.y {
                self.rect.y - 8 - bh
            } else {
                self.rect.y + self.rect.h - bh - 12
            };
            SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW);
        }
        self.placed = true;
    }

    fn end(&mut self, ctx: &egui::Context, keep: bool) {
        *self.keep.borrow_mut() = keep;
        self.stop.store(true, Ordering::SeqCst);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for BarApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.placed {
            self.place(ctx);
        }
        // O mesmo atalho (ou o item da bandeja) encerra a gravação.
        let toggle = {
            let mut c = self.core.borrow_mut();
            c.poll();
            let c = &mut *c;
            let recs = |q: &Command| match q {
                Command::RecordVideo | Command::RecordGif => true,
                Command::Workflow(id) => c.settings.workflow(*id).is_some_and(|w| w.action.is_recording()),
                _ => false,
            };
            let hit = c.queue.iter().any(recs);
            c.queue.retain(|q| !recs(q) && *q != Command::OpenMain);
            hit
        };
        if toggle {
            self.end(ctx, true);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(branding::BG_ALT).stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0x39, 0x35))).inner_margin(egui::Margin::symmetric(10.0, 6.0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let secs = self.start.elapsed().as_secs();
                    let blink = (self.start.elapsed().as_millis() / 500) % 2 == 0;
                    let dot = if blink { Color32::from_rgb(0xE5, 0x39, 0x35) } else { Color32::from_rgb(0x70, 0x20, 0x20) };
                    ui.label(RichText::new("●").color(dot).size(16.0));
                    ui.label(RichText::new(format!("{} {:02}:{:02}", if self.gif { "GIF" } else { "REC" }, secs / 60, secs % 60)).font(branding::heading_font(15.0)).color(MINT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("✖").on_hover_text("Descartar").clicked() {
                            self.end(ctx, false);
                        }
                        if ui.add(branding::primary_button("⏹ Parar")).clicked() {
                            self.end(ctx, true);
                        }
                    });
                });
            });
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
