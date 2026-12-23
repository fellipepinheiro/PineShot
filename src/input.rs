//! Entrada simulada para a captura com rolagem: roda do mouse, posição do cursor e tecla Esc.

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::{
        Foundation::POINT,
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, SendInput, INPUT, INPUT_MOUSE, MOUSEEVENTF_WHEEL, VK_ESCAPE},
            WindowsAndMessaging::{GetAncestor, SetCursorPos, SetForegroundWindow, WindowFromPoint, GA_ROOT},
        },
    };

    pub fn move_cursor(x: i32, y: i32) {
        unsafe {
            SetCursorPos(x, y);
        }
    }

    /// Traz para a frente a janela sob o ponto.
    pub fn focus_at(x: i32, y: i32) {
        unsafe {
            let hwnd = WindowFromPoint(POINT { x, y });
            if !hwnd.is_null() {
                SetForegroundWindow(GetAncestor(hwnd, GA_ROOT));
            }
        }
    }

    pub fn scroll_down(notches: u32) {
        unsafe {
            let mut i: INPUT = std::mem::zeroed();
            i.r#type = INPUT_MOUSE;
            i.Anonymous.mi.dwFlags = MOUSEEVENTF_WHEEL;
            i.Anonymous.mi.mouseData = (-120 * notches as i32) as _;
            SendInput(1, &i, std::mem::size_of::<INPUT>() as i32);
        }
    }

    /// Esc pressionado agora ou desde a última consulta.
    pub fn esc_pressed() -> bool {
        unsafe { GetAsyncKeyState(VK_ESCAPE as i32) != 0 }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use x11rb::{
        connection::Connection,
        protocol::{xproto::ConnectionExt as _, xtest::ConnectionExt as _},
    };

    pub fn move_cursor(x: i32, y: i32) {
        if let Ok((c, s)) = x11rb::connect(None) {
            let root = c.setup().roots[s].root;
            let _ = c.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, x as i16, y as i16);
            let _ = c.flush();
            let _ = c.get_input_focus().map(|r| r.reply()); // garante o processamento antes de fechar
        }
    }

    pub fn focus_at(_x: i32, _y: i32) {} // no X11 a roda já vai para a janela sob o cursor

    pub fn scroll_down(notches: u32) {
        if let Ok((c, s)) = x11rb::connect(None) {
            let root = c.setup().roots[s].root;
            for _ in 0..notches {
                let _ = c.xtest_fake_input(4, 5, 0, root, 0, 0, 0); // ButtonPress, botão 5
                let _ = c.xtest_fake_input(5, 5, 0, root, 0, 0, 0); // ButtonRelease
            }
            let _ = c.flush();
            let _ = c.get_input_focus().map(|r| r.reply());
        }
    }

    pub fn esc_pressed() -> bool {
        const ESC: usize = 9; // código evdev do Esc no X.Org
        x11rb::connect(None)
            .ok()
            .and_then(|(c, _)| c.query_keymap().ok().and_then(|r| r.reply().ok()))
            .map(|r| r.keys[ESC / 8] & (1 << (ESC % 8)) != 0)
            .unwrap_or(false)
    }
}

pub use imp::*;
