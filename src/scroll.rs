//! Captura com rolagem: rola a área selecionada e costura os quadros numa imagem alta.

use crate::{
    capture::{self, IRect},
    input,
    instance::pump_messages,
    record::Border,
};
use anyhow::{bail, Result};
use image::RgbaImage;
use std::time::{Duration, Instant};

const MAX_HEIGHT: u32 = 20_000;
const MAX_TIME: Duration = Duration::from_secs(120);

/// Resultado da captura e o motivo de ter parado antes do fim da página, se for o caso.
pub struct Scrolled {
    pub image: RgbaImage,
    pub note: Option<&'static str>,
}

/// Rola `rect` para baixo a partir da posição atual, até o fim da página ou Esc.
pub fn run(rect: IRect) -> Result<Scrolled> {
    #[cfg(target_os = "linux")]
    if capture::is_wayland() {
        bail!("a captura com rolagem não está disponível no Wayland, que não permite controlar a rolagem de outros programas");
    }
    if rect.h < 80 || rect.w < 40 {
        bail!("área pequena demais para capturar com rolagem");
    }
    let _border = Border::show(rect);
    let old = capture::cursor_pos();
    let (cx, cy) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
    input::focus_at(cx, cy);
    input::move_cursor(cx, cy);
    input::esc_pressed(); // descarta um Esc antigo
    pump_messages(1);
    std::thread::sleep(Duration::from_millis(200));
    let r = stitch_loop(rect);
    input::move_cursor(old.0, old.1);
    r
}

fn stitch_loop(rect: IRect) -> Result<Scrolled> {
    let started = Instant::now();
    let mut st = Stitcher::new(settled(rect)?);
    let mut notches = 1u32;
    let mut still = 0;
    let note = loop {
        if input::esc_pressed() {
            break Some("interrompida com Esc");
        }
        if st.height() >= MAX_HEIGHT {
            break Some("altura máxima atingida");
        }
        if started.elapsed() > MAX_TIME {
            break Some("tempo máximo atingido");
        }
        input::scroll_down(notches);
        pump_messages(1);
        std::thread::sleep(Duration::from_millis(120));
        match st.push(settled(rect)?) {
            Step::Same => {
                // Uma segunda tentativa cobre páginas que carregam conteúdo ao chegar ao fim.
                still += 1;
                if still >= 2 {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(400));
            }
            Step::Added(px) => {
                still = 0;
                // Ajusta o passo para avançar cerca de metade da área por vez.
                let per_notch = (px / notches).max(1);
                notches = (rect.h as u32 * 45 / 100 / per_notch).clamp(1, 10);
            }
            Step::Lost => break Some("não foi possível alinhar a continuação"),
        }
    };
    if st.pieces == 1 {
        bail!("{}", note.unwrap_or("a área selecionada não rolou"));
    }
    Ok(Scrolled { image: st.finish(), note })
}

/// Espera a rolagem suave terminar: dois quadros iguais seguidos (ou 1,2 s).
fn settled(rect: IRect) -> Result<RgbaImage> {
    let t = Instant::now();
    let mut prev = capture::capture_rect(rect, false)?;
    loop {
        std::thread::sleep(Duration::from_millis(60));
        let cur = capture::capture_rect(rect, false)?;
        if cur == prev || t.elapsed() > Duration::from_millis(1200) {
            return Ok(cur);
        }
        prev = cur;
    }
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// A tela não mudou (fim da página).
    Same,
    /// Linhas novas acrescentadas.
    Added(u32),
    /// Mudou, mas nada se encaixa com o quadro anterior.
    Lost,
}

const BUCKETS: usize = 48;
type RowSig = [f32; BUCKETS];

/// Costura quadros sucessivos. Invariante: a imagem acumulada termina com o último quadro inteiro.
pub struct Stitcher {
    w: u32,
    h: usize,
    data: Vec<u8>,
    last: Vec<RowSig>,
    last_shift: usize,
    pub pieces: u32,
}

impl Stitcher {
    pub fn new(first: RgbaImage) -> Self {
        let (w, h) = first.dimensions();
        let last = signature(&first);
        Self { w, h: h as usize, data: first.into_raw(), last, last_shift: 0, pieces: 1 }
    }

    pub fn height(&self) -> u32 {
        (self.data.len() / (self.w as usize * 4)) as u32
    }

    pub fn finish(self) -> RgbaImage {
        let h = self.height();
        RgbaImage::from_raw(self.w, h, self.data).expect("linhas completas")
    }

    pub fn push(&mut self, img: RgbaImage) -> Step {
        let sig = signature(&img);
        let row = |a: &RowSig, b: &RowSig| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / BUCKETS as f32;
        let still = (0..self.h).map(|y| row(&self.last[y], &sig[y])).sum::<f32>() / self.h as f32;
        if still < 0.03 {
            return Step::Same;
        }
        // Cabeçalhos e rodapés fixos não rolam: ficam fora da comparação.
        let fixed = |y: &usize| row(&self.last[*y], &sig[*y]) < 0.02;
        let top = (0..self.h).take_while(fixed).count();
        let bottom = (0..self.h).rev().take_while(fixed).count();
        // Linhas iguais por coincidência (espaço em branco) podem encolher demais a área: tenta também sem corte.
        let found = self.find_shift(&sig, top, bottom, still).map(|s| (s, bottom));
        let Some((shift, bottom)) = found.or_else(|| self.find_shift(&sig, 0, 0, still).map(|s| (s, 0))) else {
            return Step::Lost;
        };
        let stride = self.w as usize * 4;
        self.data.truncate(self.data.len() - bottom * stride);
        self.data.extend_from_slice(&img.as_raw()[(self.h - bottom - shift) * stride..]);
        self.last = sig;
        self.last_shift = shift;
        self.pieces += 1;
        Step::Added(shift as u32)
    }

    /// Deslocamento `s` em que `atual[y] == anterior[y + s]` na área que rola.
    fn find_shift(&self, sig: &[RowSig], top: usize, bottom: usize, still: f32) -> Option<usize> {
        let end = self.h - bottom;
        let content = end.checked_sub(top)?;
        let min_overlap = (content * 15 / 100).max(24);
        let limit = content.checked_sub(min_overlap)?;
        let mut best: Option<(f32, usize)> = None;
        for s in 1..=limit {
            let rows = content - s;
            // Desiste cedo quando já passou do melhor resultado.
            let cap = best.map_or(f32::MAX, |(c, _)| (c + 0.01) * (rows * BUCKETS) as f32);
            let mut sum = 0.0;
            for y in top..end - s {
                sum += sig[y].iter().zip(&self.last[y + s]).map(|(a, b)| (a - b).abs()).sum::<f32>();
                if sum > cap {
                    break;
                }
            }
            if sum > cap {
                continue;
            }
            let cost = sum / (rows * BUCKETS) as f32;
            let better = match best {
                None => true,
                // Empate (listas repetitivas, espaço em branco): fica com o passo mais parecido com o anterior.
                Some((c, b)) if (cost - c).abs() <= 0.01 => {
                    self.last_shift > 0 && s.abs_diff(self.last_shift) < b.abs_diff(self.last_shift)
                }
                Some((c, _)) => cost < c,
            };
            if better {
                best = Some((cost, s));
            }
        }
        best.filter(|(c, _)| *c <= (still * 0.4).max(0.05)).map(|(_, s)| s)
    }
}

/// Resumo de cada linha: luminância média em faixas, sem a barra de rolagem à direita.
fn signature(img: &RgbaImage) -> Vec<RowSig> {
    let w = img.width() as usize;
    let used = w - (w / 20).clamp(20, 40).min(w / 2);
    img.as_raw()
        .chunks_exact(w * 4)
        .map(|row| {
            let mut sum = [0f32; BUCKETS];
            let mut n = [0f32; BUCKETS];
            for (x, p) in row[..used * 4].chunks_exact(4).enumerate() {
                let b = x * BUCKETS / used;
                sum[b] += 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
                n[b] += 1.0;
            }
            for (s, n) in sum.iter_mut().zip(n) {
                if n > 0.0 {
                    *s /= n;
                }
            }
            sum
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// Página falsa: "linhas de texto" pseudoaleatórias com espaços em branco.
    fn page(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let line = y / 24;
            let word = x / 14;
            let hash = (line.wrapping_mul(2654435761) ^ word.wrapping_mul(40503)).wrapping_mul(2246822519) >> 24;
            let blank = line % 9 == 4 || line % 9 == 5;
            let ink = !blank && y % 24 > 6 && y % 24 < 18 && hash > 110 && (x + y * hash) % 5 < 3;
            if ink { Rgba([30, 30, 40, 255]) } else { Rgba([255, 255, 255, 255]) }
        })
    }

    /// Janela de `h` linhas sobre a página, com cabeçalho e rodapé fixos.
    fn view(p: &RgbaImage, off: u32, h: u32, head: u32, foot: u32) -> RgbaImage {
        RgbaImage::from_fn(p.width(), h, |x, y| {
            if y < head || y >= h - foot {
                Rgba([(x % 200) as u8, 90, (y % 100) as u8, 255])
            } else {
                *p.get_pixel(x, off + y - head)
            }
        })
    }

    #[test]
    fn costura_pagina_simples() {
        let p = page(400, 1500);
        let mut st = Stitcher::new(view(&p, 0, 400, 0, 0));
        for (off, step) in [(100, 100), (280, 180), (460, 180), (700, 240), (1000, 300), (1100, 100)] {
            assert_eq!(st.push(view(&p, off, 400, 0, 0)), Step::Added(step));
        }
        assert_eq!(st.push(view(&p, 1100, 400, 0, 0)), Step::Same);
        assert!(st.finish() == p);
    }

    #[test]
    fn cabecalho_e_rodape_fixos_aparecem_uma_vez() {
        let p = page(400, 1200);
        let (head, foot) = (60, 40);
        let vis = 500 - head - foot;
        let mut st = Stitcher::new(view(&p, 0, 500, head, foot));
        for off in [120, 300, 480, 660, 1200 - vis] {
            assert!(matches!(st.push(view(&p, off, 500, head, foot)), Step::Added(_)));
        }
        let out = st.finish();
        assert_eq!(out.height(), 1200 + head + foot);
        let body = image::imageops::crop_imm(&out, 0, head, 400, 1200).to_image();
        assert!(body == p);
    }

    /// Rola uma janela real. Manual (move o mouse):
    /// PINESHOT_RECT=x,y,w,h cargo test rola_janela_real -- --ignored --nocapture
    #[test]
    #[ignore]
    fn rola_janela_real() {
        let v: Vec<i32> = std::env::var("PINESHOT_RECT").unwrap().split(',').map(|n| n.trim().parse().unwrap()).collect();
        crate::instance::init_platform();
        let t = Instant::now();
        let s = run(IRect::new(v[0], v[1], v[2], v[3])).unwrap();
        let out = std::env::temp_dir().join("pineshot-rolagem.png");
        s.image.save(&out).unwrap();
        println!("{:?} em {:.1}s, aviso {:?}: {}", s.image.dimensions(), t.elapsed().as_secs_f32(), s.note, out.display());
    }

    #[test]
    fn sem_sobreposicao_nao_inventa() {
        let p = page(400, 3000);
        let mut st = Stitcher::new(view(&p, 0, 400, 0, 0));
        assert_eq!(st.push(view(&p, 1700, 400, 0, 0)), Step::Lost);
    }
}
