//! Captura de tela via GDI (Win32), enumeração de monitores e janelas.

use anyhow::{bail, Result};
use image::RgbaImage;
use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, POINT, RECT, TRUE},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
            EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject,
            BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HDC, HMONITOR,
            MONITORINFO, SRCCOPY,
        },
    },
    UI::WindowsAndMessaging::{
        DrawIconEx, EnumWindows, GetCursorInfo, GetCursorPos, GetForegroundWindow, GetIconInfo,
        GetSystemMetrics, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsIconic,
        IsWindowVisible, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, ICONINFO, SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    },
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
    fn from_win(r: RECT) -> Self {
        Self { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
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

/// Área de trabalho virtual (todos os monitores).
pub fn virtual_screen() -> IRect {
    unsafe {
        IRect::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

pub fn cursor_pos() -> (i32, i32) {
    unsafe {
        let mut p: POINT = zeroed();
        GetCursorPos(&mut p);
        (p.x, p.y)
    }
}

/// Captura um retângulo da tela (pixels físicos).
pub fn capture_rect(r: IRect, include_cursor: bool) -> Result<RgbaImage> {
    let mut buf = capture_bgra(r, include_cursor)?;
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2); // BGRA -> RGBA
        px[3] = 255;
    }
    RgbaImage::from_raw(r.w as u32, r.h as u32, buf).ok_or_else(|| anyhow::anyhow!("buffer inválido"))
}

/// Captura em BGRA de cima para baixo (formato usado pelo codificador de vídeo).
pub fn capture_bgra(r: IRect, include_cursor: bool) -> Result<Vec<u8>> {
    if r.w <= 0 || r.h <= 0 {
        bail!("área de captura vazia");
    }
    unsafe {
        let screen = GetDC(null_mut());
        let mem: HDC = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, r.w, r.h);
        let old = SelectObject(mem, bmp);
        BitBlt(mem, 0, 0, r.w, r.h, screen, r.x, r.y, SRCCOPY | CAPTUREBLT);

        if include_cursor {
            draw_cursor(mem, r.x, r.y);
        }

        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = r.w;
        bmi.bmiHeader.biHeight = -r.h; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut buf = vec![0u8; (r.w as usize) * (r.h as usize) * 4];
        let lines = GetDIBits(mem, bmp, 0, r.h as u32, buf.as_mut_ptr().cast(), &mut bmi, DIB_RGB_COLORS);

        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);

        if lines == 0 {
            bail!("GetDIBits falhou");
        }
        Ok(buf)
    }
}

unsafe fn draw_cursor(hdc: HDC, origin_x: i32, origin_y: i32) {
    let mut ci: CURSORINFO = zeroed();
    ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
    if GetCursorInfo(&mut ci) == 0 || ci.flags & CURSOR_SHOWING == 0 || ci.hCursor.is_null() {
        return;
    }
    let mut ii: ICONINFO = zeroed();
    let (hx, hy) = if GetIconInfo(ci.hCursor, &mut ii) != 0 {
        if !ii.hbmMask.is_null() {
            DeleteObject(ii.hbmMask);
        }
        if !ii.hbmColor.is_null() {
            DeleteObject(ii.hbmColor);
        }
        (ii.xHotspot as i32, ii.yHotspot as i32)
    } else {
        (0, 0)
    };
    DrawIconEx(
        hdc,
        ci.ptScreenPos.x - origin_x - hx,
        ci.ptScreenPos.y - origin_y - hy,
        ci.hCursor,
        0,
        0,
        0,
        null_mut(),
        DI_NORMAL,
    );
}

unsafe extern "system" fn monitor_cb(hmon: HMONITOR, _hdc: HDC, _r: *mut RECT, data: LPARAM) -> BOOL {
    let list = &mut *(data as *mut Vec<IRect>);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != 0 {
        list.push(IRect::from_win(mi.rcMonitor));
    }
    TRUE
}

/// Retângulos de todos os monitores.
pub fn monitors() -> Vec<IRect> {
    let mut list: Vec<IRect> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(monitor_cb), &mut list as *mut _ as LPARAM);
    }
    if list.is_empty() {
        list.push(virtual_screen());
    }
    list
}

/// Monitor sob o cursor do mouse.
pub fn monitor_at_cursor() -> IRect {
    let (x, y) = cursor_pos();
    monitors().into_iter().find(|m| m.contains(x, y)).unwrap_or_else(virtual_screen)
}

unsafe fn window_bounds(hwnd: HWND) -> Option<IRect> {
    let mut r: RECT = zeroed();
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as _,
        (&mut r as *mut RECT).cast(),
        std::mem::size_of::<RECT>() as u32,
    );
    if hr != 0 && GetWindowRect(hwnd, &mut r) == 0 {
        return None;
    }
    let ir = IRect::from_win(r);
    (ir.w > 0 && ir.h > 0).then_some(ir)
}

unsafe fn window_title(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

unsafe extern "system" fn window_cb(hwnd: HWND, data: LPARAM) -> BOOL {
    let list = &mut *(data as *mut Vec<WindowInfo>);
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return TRUE;
    }
    let mut cloaked: u32 = 0;
    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as _, (&mut cloaked as *mut u32).cast(), 4);
    if cloaked != 0 {
        return TRUE;
    }
    let title = window_title(hwnd);
    if title.is_empty() {
        return TRUE;
    }
    if let Some(rect) = window_bounds(hwnd) {
        list.push(WindowInfo { title, rect });
    }
    TRUE
}

/// Janelas visíveis de nível superior, da frente para trás (ordem Z).
pub fn visible_windows() -> Vec<WindowInfo> {
    let mut list: Vec<WindowInfo> = Vec::new();
    unsafe {
        EnumWindows(Some(window_cb), &mut list as *mut _ as LPARAM);
    }
    list
}

/// Retângulo da janela em primeiro plano.
pub fn foreground_window_rect() -> Option<(String, IRect)> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        window_bounds(hwnd).map(|r| (window_title(hwnd), r))
    }
}
