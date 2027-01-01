//! Integración con el sistema operativo y otras aplicaciones:
//! - Servidor local IPC/HTTP en `127.0.0.1:47831` (extensión de navegador + instancia única).
//! - Captura de texto seleccionado en cualquier app (Linux PRIMARY/Clipboard y Windows Ctrl+C).
//! - Atajos globales del sistema (`Ctrl+Alt+R` leer selección, `Ctrl+Alt+S` pausar/detener).
//! - Modo de lectura automática al copiar (`Ctrl+C`).

use crate::extractor::configure_hidden_command;
use crossbeam_channel::Sender;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;

pub const IPC_PORT: u16 = 47831;
pub const IPC_ADDR: &str = "127.0.0.1:47831";

#[derive(Debug, Clone)]
pub enum ExternalCommand {
    ReadText { text: String, source: String },
    OpenFile(PathBuf),
    Focus,
    TogglePlayPause,
    Stop,
}

#[derive(Debug, Serialize, Deserialize)]
struct ReadPayload {
    text: String,
    #[serde(default)]
    source: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenPayload {
    path: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ControlPayload {
    action: String,
}

/// Captura el texto seleccionado actualmente en cualquier aplicación.
/// - En Linux lee primero la selección PRIMARY de X11/Wayland (sin necesitar Ctrl+C) y si está vacía usa el portapapeles.
/// - En Windows envía Ctrl+C a la ventana activa y lee el texto del portapapeles.
pub fn capture_selected_text(send_copy_shortcut: bool) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let _ = send_copy_shortcut;
        // 1. Intentar selección PRIMARY en X11 (`xclip` / `xsel`) o Wayland (`wl-paste -p`)
        for (bin, args) in [
            ("xclip", &["-o", "-selection", "primary"][..]),
            ("xsel", &["-o", "-p"][..]),
            ("wl-paste", &["-p", "--no-newline"][..]),
        ] {
            let mut cmd = Command::new(bin);
            cmd.args(args);
            configure_hidden_command(&mut cmd);
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
        // 2. Fallback: portapapeles normal
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(s) = cb.get_text() {
                let trimmed = s.trim().to_string();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
        }
        None
    }

    #[cfg(target_os = "windows")]
    {
        if send_copy_shortcut {
            send_windows_ctrl_c();
            thread::sleep(Duration::from_millis(120));
        }
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(s) = cb.get_text() {
                let trimmed = s.trim().to_string();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
        }
        None
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = send_copy_shortcut;
        arboard::Clipboard::new()
            .ok()
            .and_then(|mut cb| cb.get_text().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}

#[cfg(target_os = "windows")]
fn send_windows_ctrl_c() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_C, VK_CONTROL,
        VK_MENU,
    };

    unsafe fn key_event(vk: u16, key_up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    unsafe {
        // Soltar Alt (por si vino del atajo Ctrl+Alt+R), pulsar Ctrl+C y soltar
        let inputs = [
            key_event(VK_MENU, true),
            key_event(VK_CONTROL, false),
            key_event(VK_C, false),
            key_event(VK_C, true),
            key_event(VK_CONTROL, true),
        ];
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}

/// Intenta reenviar texto o archivo a una instancia ya abierta de ReaderFast (respuesta <150ms).
pub fn try_forward_read_text(text: &str, source: &str) -> bool {
    let payload = serde_json::to_string(&ReadPayload {
        text: text.to_string(),
        source: Some(source.to_string()),
    })
    .unwrap_or_default();
    post_local_ipc("/read", &payload)
}

pub fn try_forward_open_file(path: &std::path::Path) -> bool {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let payload = serde_json::to_string(&OpenPayload {
        path: abs.to_string_lossy().to_string(),
    })
    .unwrap_or_default();
    post_local_ipc("/open", &payload)
}

pub fn try_forward_focus() -> bool {
    post_local_ipc("/focus", "{}")
}

fn post_local_ipc(endpoint: &str, json_body: &str) -> bool {
    let Ok(addr) = IPC_ADDR.parse() else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));

    let req = format!(
        "POST {endpoint} HTTP/1.1\r\nHost: {IPC_ADDR}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        json_body.len(),
        json_body
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 64];
    matches!(stream.read(&mut buf), Ok(n) if n > 0 && std::str::from_utf8(&buf[..n]).unwrap_or("").contains("200"))
}

/// Inicia el servidor HTTP/IPC local (`127.0.0.1:47831`) en segundo plano.
/// Devuelve `true` si esta instancia obtuvo el puerto (instancia primaria).
pub fn spawn_ipc_server(tx: Sender<ExternalCommand>) -> bool {
    let Ok(listener) = TcpListener::bind(IPC_ADDR) else {
        log::warn!("Puerto IPC {IPC_ADDR} ya en uso por otra instancia.");
        return false;
    };
    thread::Builder::new()
        .name("readerfast-ipc".to_string())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx_clone = tx.clone();
                thread::spawn(move || handle_http_client(stream, tx_clone));
            }
        })
        .is_ok()
}

fn handle_http_client(mut stream: TcpStream, tx: Sender<ExternalCommand>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut raw = Vec::with_capacity(4096);
    let mut buf = [0u8; 4096];

    // Leer encabezados + cuerpo según Content-Length
    let mut header_end = None;
    let mut content_len = 0usize;
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some(pos) = find_subsequence(&raw, b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let headers = String::from_utf8_lossy(&raw[..pos]);
                        for line in headers.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(h_end) = header_end {
                    if raw.len() >= h_end + content_len {
                        break;
                    }
                }
                if raw.len() > 2 * 1024 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let Some(h_end) = header_end else {
        return;
    };
    let head = String::from_utf8_lossy(&raw[..h_end]);
    let first_line = head.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    let body_bytes = &raw[h_end..(h_end + content_len).min(raw.len())];
    let body = String::from_utf8_lossy(body_bytes).to_string();

    if method == "OPTIONS" {
        write_http_response(&mut stream, "204 No Content", "");
        return;
    }

    match (method, path) {
        ("GET", "/health") => {
            write_http_response(
                &mut stream,
                "200 OK",
                r#"{"ok":true,"app":"readerfast","version":"1.1.0"}"#,
            );
        }
        ("POST", "/read") => {
            let (text, source) = if let Ok(p) = serde_json::from_str::<ReadPayload>(&body) {
                (
                    p.text,
                    p.source.unwrap_or_else(|| "Selección externa".to_string()),
                )
            } else {
                (body, "Selección externa".to_string())
            };
            if !text.trim().is_empty() {
                let _ = tx.send(ExternalCommand::ReadText { text, source });
                write_http_response(&mut stream, "200 OK", r#"{"ok":true}"#);
            } else {
                write_http_response(&mut stream, "400 Bad Request", r#"{"ok":false,"error":"empty"}"#);
            }
        }
        ("POST", "/open") => {
            if let Ok(p) = serde_json::from_str::<OpenPayload>(&body) {
                let _ = tx.send(ExternalCommand::OpenFile(PathBuf::from(p.path)));
                write_http_response(&mut stream, "200 OK", r#"{"ok":true}"#);
            } else {
                write_http_response(&mut stream, "400 Bad Request", r#"{"ok":false}"#);
            }
        }
        ("POST", "/focus") => {
            let _ = tx.send(ExternalCommand::Focus);
            write_http_response(&mut stream, "200 OK", r#"{"ok":true}"#);
        }
        ("POST", "/control") => {
            if let Ok(p) = serde_json::from_str::<ControlPayload>(&body) {
                match p.action.as_str() {
                    "stop" => {
                        let _ = tx.send(ExternalCommand::Stop);
                    }
                    _ => {
                        let _ = tx.send(ExternalCommand::TogglePlayPause);
                    }
                }
                write_http_response(&mut stream, "200 OK", r#"{"ok":true}"#);
            } else {
                write_http_response(&mut stream, "400 Bad Request", r#"{"ok":false}"#);
            }
        }
        _ => {
            write_http_response(&mut stream, "404 Not Found", r#"{"ok":false}"#);
        }
    }
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn write_http_response(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

/// Gestor de atajos globales del sistema:
/// - `Ctrl+Alt+R`: leer inmediatamente el texto seleccionado en cualquier app
/// - `Ctrl+Alt+S`: pausar / detener la lectura desde cualquier app
pub struct HotkeyBridge {
    _manager: GlobalHotKeyManager,
    read_id: u32,
    stop_id: u32,
}

impl HotkeyBridge {
    pub fn try_register() -> Option<Self> {
        let manager = GlobalHotKeyManager::new().ok()?;
        let read_hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyR);
        let stop_hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyS);
        let read_id = read_hk.id();
        let stop_id = stop_hk.id();
        let _ = manager.register(read_hk);
        let _ = manager.register(stop_hk);
        Some(Self {
            _manager: manager,
            read_id,
            stop_id,
        })
    }

    pub fn poll(&self) -> Option<ExternalCommand> {
        let rx = GlobalHotKeyEvent::receiver();
        while let Ok(ev) = rx.try_recv() {
            if ev.state != HotKeyState::Pressed {
                continue;
            }
            if ev.id == self.read_id {
                if let Some(text) = capture_selected_text(true) {
                    return Some(ExternalCommand::ReadText {
                        text,
                        source: "Selección global (Ctrl+Alt+R)".to_string(),
                    });
                }
            } else if ev.id == self.stop_id {
                return Some(ExternalCommand::TogglePlayPause);
            }
        }
        None
    }
}
