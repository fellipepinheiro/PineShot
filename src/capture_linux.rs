//! Captura de tela no Linux.
//! - X11 (inclusive XWayland em sessões X): x11rb, sem dependências em C.
//! - Wayland (padrão no Fedora/GNOME): portal XDG `org.freedesktop.portal.Screenshot` via D-Bus.
//!   O Wayland não permite capturar a tela, listar janelas nem ler o cursor diretamente;
//!   nesses casos a seleção funciona sem "encaixe" em janelas.

use anyhow::{anyhow, bail, Context, Result};
use image::RgbaImage;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// Retângulo em pixels físicos (coordenadas de tela).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    pub fn intersect(&self, o: &IRect) -> Option<IRect> {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        (x1 > x0 && y1 > y0).then(|| IRect::new(x0, y0, x1 - x0, y1 - y0))
    }
    pub fn offset(&self, dx: i32, dy: i32) -> IRect {
        IRect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct WindowInfo {
    pub title: String,
    pub rect: IRect,
}

/// Sessão Wayland (sem acesso direto à tela). Mesmo com XWayland disponível, a janela raiz
/// X11 não pode ser lida (GetImage → BadMatch), então a captura usa o portal.
pub fn is_wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE").map(|v| v.eq_ignore_ascii_case("wayland")).unwrap_or(false)
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

// ───────────────────────── X11 ─────────────────────────

mod x11 {
    use super::{IRect, WindowInfo};
    use anyhow::{anyhow, Result};
    use x11rb::{
        connection::Connection,
        protocol::xproto::{AtomEnum, ConnectionExt, ImageFormat, Window},
        rust_connection::RustConnection,
    };

    pub fn connect() -> Result<(RustConnection, Window)> {
        let (conn, screen) = x11rb::connect(None).map_err(|e| anyhow!("X11 indisponível: {e}"))?;
        let root = conn.setup().roots[screen].root;
        Ok((conn, root))
    }

    pub fn root_rect() -> Option<IRect> {
        let (conn, root) = connect().ok()?;
        let g = conn.get_geometry(root).ok()?.reply().ok()?;
        Some(IRect::new(0, 0, g.width as i32, g.height as i32))
    }

    pub fn cursor() -> Option<(i32, i32)> {
        let (conn, root) = connect().ok()?;
        let p = conn.query_pointer(root).ok()?.reply().ok()?;
        Some((p.root_x as i32, p.root_y as i32))
    }

    /// Captura em BGRA (ordem de bytes do formato ZPixmap de 32 bits).
    pub fn capture_bgra(r: IRect) -> Result<Vec<u8>> {
        let (conn, root) = connect()?;
        let reply = conn
            .get_image(ImageFormat::Z_PIXMAP, root, r.x as i16, r.y as i16, r.w as u16, r.h as u16, !0)?
            .reply()?;
        let need = (r.w * r.h * 4) as usize;
        if reply.depth < 24 || reply.data.len() < need {
            return Err(anyhow!("formato de tela X11 não suportado (profundidade {})", reply.depth));
        }
        let mut data = reply.data;
        data.truncate(need);
        Ok(data)
    }

    pub fn monitors() -> Vec<IRect> {
        use x11rb::protocol::randr::ConnectionExt as _;
        let Ok((conn, root)) = connect() else { return Vec::new() };
        let Ok(cookie) = conn.randr_get_monitors(root, true) else { return Vec::new() };
        let Ok(reply) = cookie.reply() else { return Vec::new() };
        reply.monitors.iter().map(|m| IRect::new(m.x as i32, m.y as i32, m.width as i32, m.height as i32)).collect()
    }

    fn atom(conn: &RustConnection, name: &str) -> Option<u32> {
        Some(conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom)
    }

    fn prop_windows(conn: &RustConnection, w: Window, name: &str) -> Vec<Window> {
        let Some(a) = atom(conn, name) else { return Vec::new() };
        conn.get_property(false, w, a, AtomEnum::WINDOW, 0, 4096)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect()))
            .unwrap_or_default()
    }

    fn title(conn: &RustConnection, w: Window) -> String {
        let (Some(name), Some(utf8)) = (atom(conn, "_NET_WM_NAME"), atom(conn, "UTF8_STRING")) else {
            return String::new();
        };
        conn.get_property(false, w, name, utf8, 0, 1024)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.value).into_owned())
            .unwrap_or_default()
    }

    /// Geometria externa (incluindo decoração) em coordenadas da raiz.
    fn frame_rect(conn: &RustConnection, root: Window, w: Window) -> Option<IRect> {
        let g = conn.get_geometry(w).ok()?.reply().ok()?;
        let t = conn.translate_coordinates(w, root, 0, 0).ok()?.reply().ok()?;
        let (mut x, mut y, mut wd, mut ht) = (t.dst_x as i32, t.dst_y as i32, g.width as i32, g.height as i32);
        if let Some(a) = atom(conn, "_NET_FRAME_EXTENTS") {
            if let Some(ext) = conn
                .get_property(false, w, a, AtomEnum::CARDINAL, 0, 4)
                .ok()
                .and_then(|c| c.reply().ok())
                .and_then(|r| r.value32().map(|v| v.collect::<Vec<u32>>()))
            {
                if ext.len() == 4 {
                    let (l, r, t, b) = (ext[0] as i32, ext[1] as i32, ext[2] as i32, ext[3] as i32);
                    x -= l;
                    y -= t;
                    wd += l + r;
                    ht += t + b;
                }
            }
        }
        (wd > 0 && ht > 0).then(|| IRect::new(x, y, wd, ht))
    }

    /// Janelas de nível superior, da frente para trás.
    pub fn windows() -> Vec<WindowInfo> {
        let Ok((conn, root)) = connect() else { return Vec::new() };
        let mut list = prop_windows(&conn, root, "_NET_CLIENT_LIST_STACKING");
        list.reverse();
        let hidden = atom(&conn, "_NET_WM_STATE_HIDDEN");
        let state = atom(&conn, "_NET_WM_STATE");
        list.into_iter()
            .filter(|&w| {
                let (Some(st), Some(h)) = (state, hidden) else { return true };
                !conn
                    .get_property(false, w, st, AtomEnum::ATOM, 0, 64)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .and_then(|r| r.value32().map(|mut v| v.any(|a| a == h)))
                    .unwrap_or(false)
            })
            .filter_map(|w| {
                let t = title(&conn, w);
                if t.is_empty() {
                    return None;
                }
                frame_rect(&conn, root, w).map(|rect| WindowInfo { title: t, rect })
            })
            .collect()
    }

    pub fn active_window() -> Option<(String, IRect)> {
        let (conn, root) = connect().ok()?;
        let w = *prop_windows(&conn, root, "_NET_ACTIVE_WINDOW").first()?;
        if w == 0 {
            return None;
        }
        frame_rect(&conn, root, w).map(|r| (title(&conn, w), r))
    }
}

// ───────────────────────── Wayland (portal) ─────────────────────────

mod portal {
    use anyhow::{anyhow, bail, Context, Result};
    use image::RgbaImage;
    use std::collections::HashMap;
    use zbus::zvariant::{OwnedValue, Value};

    /// Pede uma captura de tela inteira ao portal (sem diálogo quando o usuário já autorizou).
    pub fn screenshot(interactive: bool) -> Result<RgbaImage> {
        let conn = zbus::blocking::Connection::session().context("D-Bus de sessão indisponível")?;
        let sender = conn
            .unique_name()
            .ok_or_else(|| anyhow!("sem nome no D-Bus"))?
            .trim_start_matches(':')
            .replace('.', "_");
        let token = format!("pineshot{}", std::process::id() ^ (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)));
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");

        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.portal.Request")?
            .member("Response")?
            .path(path.as_str())?
            .build();
        let mut signals = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, Some(4))?;

        let mut opts: HashMap<&str, Value> = HashMap::new();
        opts.insert("handle_token", Value::from(token.as_str()));
        opts.insert("interactive", Value::from(interactive));
        let proxy = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Screenshot",
        )?;
        let _: zbus::zvariant::OwnedObjectPath =
            proxy.call("Screenshot", &("", opts)).context("o portal de captura recusou o pedido")?;

        let msg = signals
            .next()
            .ok_or_else(|| anyhow!("o portal não respondeu"))?
            .context("resposta do portal")?;
        let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
        match code {
            0 => {}
            1 => bail!("captura cancelada"),
            _ => bail!("o portal negou a captura (código {code})"),
        }
        let uri: String = results
            .get("uri")
            .ok_or_else(|| anyhow!("o portal não devolveu a imagem"))?
            .try_clone()?
            .try_into()?;
        let file = uri.strip_prefix("file://").ok_or_else(|| anyhow!("URI inesperada: {uri}"))?;
        let file = percent_decode(file);
        let img = image::open(&file).with_context(|| format!("abrir {file}"))?.to_rgba8();
        // O GNOME salva a captura do portal em Imagens/Capturas de tela: remove a cópia.
        let _ = std::fs::remove_file(&file);
        Ok(img)
    }

    fn percent_decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' && i + 2 < b.len() {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
            out.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}

/// Última captura do portal (reutilizada logo em seguida por virtual_screen + capture_rect).
static LAST: Mutex<Option<(Instant, std::sync::Arc<RgbaImage>)>> = Mutex::new(None);

fn wayland_full() -> Result<std::sync::Arc<RgbaImage>> {
    let mut last = LAST.lock().unwrap();
    if let Some((t, img)) = last.as_ref() {
        if t.elapsed() < Duration::from_secs(3) {
            return Ok(img.clone());
        }
    }
    let img = std::sync::Arc::new(portal::screenshot(false)?);
    *last = Some((Instant::now(), img.clone()));
    Ok(img)
}

// ───────────────────────── API comum ─────────────────────────

/// Área de trabalho virtual (todos os monitores).
pub fn virtual_screen() -> IRect {
    if is_wayland() {
        if let Ok(img) = wayland_full() {
            return IRect::new(0, 0, img.width() as i32, img.height() as i32);
        }
        return IRect::new(0, 0, 1920, 1080);
    }
    x11::root_rect().unwrap_or(IRect::new(0, 0, 1920, 1080))
}

pub fn cursor_pos() -> (i32, i32) {
    if is_wayland() {
        let vs = virtual_screen();
        return (vs.w / 2, vs.h / 2);
    }
    x11::cursor().unwrap_or((0, 0))
}

/// Captura um retângulo da tela (pixels físicos).
pub fn capture_rect(r: IRect, _include_cursor: bool) -> Result<RgbaImage> {
    if r.w <= 0 || r.h <= 0 {
        bail!("área de captura vazia");
    }
    if is_wayland() {
        let full = wayland_full()?;
        // Consome a captura: a próxima vez pede uma nova ao portal.
        *LAST.lock().unwrap() = None;
        let vs = IRect::new(0, 0, full.width() as i32, full.height() as i32);
        let c = r.intersect(&vs).ok_or_else(|| anyhow!("área fora da tela"))?;
        return Ok(image::imageops::crop_imm(full.as_ref(), c.x as u32, c.y as u32, c.w as u32, c.h as u32).to_image());
    }
    let mut buf = x11::capture_bgra(r)?;
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    RgbaImage::from_raw(r.w as u32, r.h as u32, buf).context("buffer inválido")
}

/// Captura em BGRA de cima para baixo (usada na gravação; só X11).
pub fn capture_bgra(r: IRect, _include_cursor: bool) -> Result<Vec<u8>> {
    if is_wayland() {
        bail!("gravação de tela ainda não é suportada no Wayland — entre numa sessão \"GNOME no Xorg\" para gravar");
    }
    let mut buf = x11::capture_bgra(r)?;
    for px in buf.chunks_exact_mut(4) {
        px[3] = 255;
    }
    Ok(buf)
}

/// Retângulos de todos os monitores.
pub fn monitors() -> Vec<IRect> {
    let list = if is_wayland() { Vec::new() } else { x11::monitors() };
    if list.is_empty() {
        vec![virtual_screen()]
    } else {
        list
    }
}

/// Monitor sob o cursor do mouse.
pub fn monitor_at_cursor() -> IRect {
    let (x, y) = cursor_pos();
    monitors().into_iter().find(|m| m.contains(x, y)).unwrap_or_else(virtual_screen)
}

/// Janelas visíveis de nível superior, da frente para trás.
pub fn visible_windows() -> Vec<WindowInfo> {
    if is_wayland() {
        Vec::new()
    } else {
        x11::windows()
    }
}

/// Retângulo da janela em primeiro plano.
pub fn foreground_window_rect() -> Option<(String, IRect)> {
    if is_wayland() {
        None
    } else {
        x11::active_window()
    }
}
