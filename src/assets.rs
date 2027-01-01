//! Gestión multiplataforma (Windows y Linux) de rutas, catálogo ampliado de voces Piper
//! y descarga/gestión automática del motor Piper C++ y modelos neuronales.

use directories::ProjectDirs;
use md5::{Digest, Md5};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::thread;

pub const DEFAULT_VOICE_ID: &str = "es_MX-claude-high";

#[cfg(target_os = "windows")]
pub const PIPER_RELEASE_URL: &str =
    "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip";

#[cfg(not(target_os = "windows"))]
pub const PIPER_RELEASE_URL: &str =
    "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_linux_x86_64.tar.gz";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceLangGroup {
    Spanish,
    English,
    Other,
}

#[derive(Debug, Clone)]
pub struct CatalogVoice {
    pub id: &'static str,
    pub label: &'static str,
    pub region: &'static str,
    pub quality: &'static str,
    pub gender: &'static str,
    pub group: VoiceLangGroup,
    pub base_url: &'static str,
    pub onnx_md5: Option<&'static str>,
    pub json_md5: Option<&'static str>,
}

pub const VOICE_CATALOG: &[CatalogVoice] = &[
    // --- Español (6 voces neuronales verificadas) ---
    CatalogVoice {
        id: "es_MX-claude-high",
        label: "Español (México) · Claude",
        region: "México",
        quality: "Alta",
        gender: "Femenina",
        group: VoiceLangGroup::Spanish,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/es/es_MX/claude/high",
        onnx_md5: Some("cb1966e0ff20ca3aa010f6c9a0ce296a"),
        json_md5: Some("36882201922fabb409f18d284af3eddd"),
    },
    CatalogVoice {
        id: "es_MX-ald-medium",
        label: "Español (México) · Ald",
        region: "México",
        quality: "Media",
        gender: "Masculina",
        group: VoiceLangGroup::Spanish,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/es/es_MX/ald/medium",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "es_AR-daniela-high",
        label: "Español (Argentina) · Daniela",
        region: "Argentina",
        quality: "Alta",
        gender: "Femenina",
        group: VoiceLangGroup::Spanish,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/es/es_AR/daniela/high",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "es_ES-davefx-medium",
        label: "Español (España) · Davefx",
        region: "España",
        quality: "Media",
        gender: "Masculina",
        group: VoiceLangGroup::Spanish,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/es/es_ES/davefx/medium",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "es_ES-sharvard-medium",
        label: "Español (España) · Sharvard",
        region: "España",
        quality: "Media",
        gender: "Neutral",
        group: VoiceLangGroup::Spanish,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/es/es_ES/sharvard/medium",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "es_ES-carlfm-medium",
        label: "Español (España) · Carlfm",
        region: "España",
        quality: "Media",
        gender: "Masculina",
        group: VoiceLangGroup::Spanish,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/es/es_ES/carlfm/medium",
        onnx_md5: None,
        json_md5: None,
    },
    // --- Inglés (5 voces neuronales verificadas) ---
    CatalogVoice {
        id: "en_US-lessac-high",
        label: "English (US) · Lessac",
        region: "EE. UU.",
        quality: "Alta",
        gender: "Femenina",
        group: VoiceLangGroup::English,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/lessac/high",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "en_US-ryan-high",
        label: "English (US) · Ryan",
        region: "EE. UU.",
        quality: "Alta",
        gender: "Masculina",
        group: VoiceLangGroup::English,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/ryan/high",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "en_US-amy-medium",
        label: "English (US) · Amy",
        region: "EE. UU.",
        quality: "Media",
        gender: "Femenina",
        group: VoiceLangGroup::English,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/amy/medium",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "en_US-lessac-medium",
        label: "English (US) · Lessac Fast",
        region: "EE. UU.",
        quality: "Media",
        gender: "Femenina",
        group: VoiceLangGroup::English,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/lessac/medium",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "en_GB-alba-medium",
        label: "English (UK) · Alba",
        region: "Reino Unido",
        quality: "Media",
        gender: "Femenina",
        group: VoiceLangGroup::English,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_GB/alba/medium",
        onnx_md5: None,
        json_md5: None,
    },
    // --- Otros idiomas (2 voces neuronales verificadas) ---
    CatalogVoice {
        id: "pt_BR-faber-medium",
        label: "Português (Brasil) · Faber",
        region: "Brasil",
        quality: "Media",
        gender: "Masculina",
        group: VoiceLangGroup::Other,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/pt/pt_BR/faber/medium",
        onnx_md5: None,
        json_md5: None,
    },
    CatalogVoice {
        id: "fr_FR-siwis-medium",
        label: "Français · Siwis",
        region: "Francia",
        quality: "Media",
        gender: "Femenina",
        group: VoiceLangGroup::Other,
        base_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/fr/fr_FR/siwis/medium",
        onnx_md5: None,
        json_md5: None,
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceInfo {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub enum SetupEvent {
    Progress { message: String, fraction: f32 },
    Done { message: String, voice_id: Option<String> },
    Error(String),
}

/// Directorio base de datos de ReaderFast en Linux (`~/.local/share/readerfast`)
/// y Windows (`%LOCALAPPDATA%\LUISFTEC\ReaderFast\data`).
pub fn app_data_dir() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("readerfast");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local/share/readerfast");
        }
    }
    if let Some(proj) = ProjectDirs::from("io.github.luifstec", "LUISFTEC", "ReaderFast") {
        return proj.data_local_dir().to_path_buf();
    }
    PathBuf::from("readerfast_data")
}

pub fn voices_dir() -> PathBuf {
    app_data_dir().join("voices")
}

pub fn piper_dir() -> PathBuf {
    app_data_dir().join("piper")
}

/// Directorios donde se buscan voces `.onnx`.
pub fn voice_search_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![voices_dir()];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.join("voices"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                dirs.push(PathBuf::from(xdg).join("luifstec-reader/voices"));
            }
        } else if let Ok(home) = std::env::var("HOME") {
            dirs.push(PathBuf::from(home).join(".local/share/luifstec-reader/voices"));
        }
    }
    dirs
}

pub fn voice_label_for_id(id: &str) -> String {
    if let Some(entry) = VOICE_CATALOG.iter().find(|v| v.id == id) {
        return format!("{} ({})", entry.label, entry.quality);
    }
    id.replace('_', " ").replace('-', " · ")
}

/// Lista las voces `.onnx` disponibles sin duplicados, con la voz por defecto primero.
pub fn list_available_voices() -> Vec<VoiceInfo> {
    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();

    for dir in voice_search_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("onnx"))
            .collect();
        paths.sort();

        for onnx_path in paths {
            let Some(stem) = onnx_path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !seen.insert(stem.to_string()) {
                continue;
            }
            let json_path = PathBuf::from(format!("{}.json", onnx_path.display()));
            if !json_path.is_file() {
                continue;
            }
            found.push(VoiceInfo {
                id: stem.to_string(),
                label: voice_label_for_id(stem),
                path: onnx_path,
            });
        }
    }

    found.sort_by(|a, b| {
        let pa = if a.id == DEFAULT_VOICE_ID { 0 } else { 1 };
        let pb = if b.id == DEFAULT_VOICE_ID { 0 } else { 1 };
        pa.cmp(&pb).then_with(|| a.label.cmp(&b.label))
    });
    found
}

/// Elimina una voz instalada del directorio del usuario.
pub fn delete_installed_voice(voice_id: &str) -> Result<(), String> {
    let mut removed = false;
    for dir in voice_search_dirs() {
        let onnx = dir.join(format!("{voice_id}.onnx"));
        let json = dir.join(format!("{voice_id}.onnx.json"));
        if onnx.is_file() {
            fs::remove_file(&onnx).map_err(|e| format!("No se pudo eliminar voz: {e}"))?;
            removed = true;
        }
        if json.is_file() {
            let _ = fs::remove_file(&json);
        }
    }
    if removed {
        Ok(())
    } else {
        Err("La voz seleccionada no se encontró para eliminar.".to_string())
    }
}

/// Busca el ejecutable real de Piper TTS (evita confundirlo con `/usr/bin/piper` de ratones).
pub fn find_piper_binary() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) { "piper.exe" } else { "piper" };
    let mut candidates = Vec::new();

    if let Ok(env_path) = std::env::var("READERFAST_PIPER") {
        candidates.push(PathBuf::from(env_path));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("piper").join(exe_name));
            candidates.push(parent.join(exe_name));
            #[cfg(target_os = "linux")]
            {
                candidates.push(PathBuf::from("/usr/lib/readerfast/piper").join(exe_name));
                candidates.push(PathBuf::from("/usr/local/lib/readerfast/piper").join(exe_name));
            }
        }
    }
    candidates.push(piper_dir().join(exe_name));

    candidates.into_iter().find(|p| p.is_file())
}

pub fn default_model_path() -> PathBuf {
    if let Some(v) = list_available_voices().into_iter().next() {
        return v.path;
    }
    voices_dir().join(format!("{DEFAULT_VOICE_ID}.onnx"))
}

fn download_file_with_progress<F>(url: &str, dest: &Path, mut on_progress: F) -> Result<(), String>
where
    F: FnMut(u64, Option<u64>),
{
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Error creando carpeta: {e}"))?;
    }
    let resp = ureq::get(url)
        .call()
        .map_err(|e| format!("Error de descarga ({url}): {e}"))?;
    let total = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok());

    let part_path = PathBuf::from(format!("{}.part", dest.display()));
    let mut reader = resp.into_reader();
    let mut file = File::create(&part_path).map_err(|e| format!("Error creando archivo: {e}"))?;
    let mut buf = [0u8; 65536];
    let mut downloaded = 0u64;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Error leyendo descarga: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Error escribiendo archivo: {e}"))?;
        downloaded += n as u64;
        on_progress(downloaded, total);
    }
    file.flush().map_err(|e| format!("Error al guardar: {e}"))?;
    drop(file);
    fs::rename(&part_path, dest).map_err(|e| format!("Error moviendo archivo: {e}"))?;
    Ok(())
}

fn file_md5_hex(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("No se pudo abrir para MD5: {e}"))?;
    let mut hasher = Md5::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

/// Descarga e instala el binario Piper TTS para la plataforma actual en `app_data_dir()/piper`.
pub fn install_piper_runtime<F>(mut on_progress: F) -> Result<PathBuf, String>
where
    F: FnMut(String, f32),
{
    let base = app_data_dir();
    fs::create_dir_all(&base).map_err(|e| format!("No se pudo crear directorio: {e}"))?;

    let archive_name = if cfg!(windows) {
        "piper_windows_amd64.zip"
    } else {
        "piper_linux_x86_64.tar.gz"
    };
    let archive_path = base.join(archive_name);

    on_progress("Descargando motor de voz Piper…".to_string(), 0.05);
    download_file_with_progress(PIPER_RELEASE_URL, &archive_path, |done, total| {
        let frac = total
            .filter(|&t| t > 0)
            .map(|t| (done as f32 / t as f32) * 0.75 + 0.05)
            .unwrap_or(0.35);
        let mb = done as f32 / (1024.0 * 1024.0);
        on_progress(format!("Descargando motor Piper ({mb:.1} MB)…"), frac);
    })?;

    on_progress("Extrayendo motor de voz Piper…".to_string(), 0.85);
    #[cfg(target_os = "windows")]
    {
        let file = File::open(&archive_path).map_err(|e| format!("Error abriendo zip: {e}"))?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|e| format!("Archivo zip inválido: {e}"))?;
        archive
            .extract(&base)
            .map_err(|e| format!("Error extrayendo Piper: {e}"))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let file = File::open(&archive_path).map_err(|e| format!("Error abriendo tar.gz: {e}"))?;
        let gz = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(gz);
        archive
            .unpack(&base)
            .map_err(|e| format!("Error extrayendo Piper: {e}"))?;
    }

    let _ = fs::remove_file(&archive_path);
    on_progress("Motor Piper listo".to_string(), 1.0);

    find_piper_binary()
        .ok_or_else(|| "Se extrajo Piper pero no se encontró el ejecutable.".to_string())
}

/// Descarga una voz del catálogo (`.onnx` y `.onnx.json`) en `voices_dir()`.
pub fn download_catalog_voice<F>(voice_id: &str, mut on_progress: F) -> Result<PathBuf, String>
where
    F: FnMut(String, f32),
{
    let entry = VOICE_CATALOG
        .iter()
        .find(|v| v.id == voice_id)
        .ok_or_else(|| format!("Voz desconocida en catálogo: {voice_id}"))?;

    let dir = voices_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("No se pudo crear carpeta de voces: {e}"))?;

    let json_dest = dir.join(format!("{}.onnx.json", entry.id));
    let onnx_dest = dir.join(format!("{}.onnx", entry.id));

    let json_url = format!("{}/{}.onnx.json", entry.base_url, entry.id);
    on_progress(format!("Descargando configuración de {}…", entry.label), 0.05);
    download_file_with_progress(&json_url, &json_dest, |_, _| {})?;
    if let Some(expected) = entry.json_md5 {
        let got = file_md5_hex(&json_dest)?;
        if got != expected {
            let _ = fs::remove_file(&json_dest);
            return Err("Error de integridad (MD5) en archivo .onnx.json".to_string());
        }
    }

    let onnx_url = format!("{}/{}.onnx", entry.base_url, entry.id);
    download_file_with_progress(&onnx_url, &onnx_dest, |done, total| {
        let frac = total
            .filter(|&t| t > 0)
            .map(|t| 0.1 + (done as f32 / t as f32) * 0.85)
            .unwrap_or(0.5);
        let mb = done as f32 / (1024.0 * 1024.0);
        on_progress(format!("Descargando {} ({mb:.1} MB)…", entry.label), frac);
    })?;
    if let Some(expected) = entry.onnx_md5 {
        on_progress("Verificando integridad de la voz…".to_string(), 0.96);
        let got = file_md5_hex(&onnx_dest)?;
        if got != expected {
            let _ = fs::remove_file(&onnx_dest);
            return Err("Error de integridad (MD5) en el modelo .onnx".to_string());
        }
    }

    on_progress(format!("Voz {} instalada", entry.label), 1.0);
    Ok(onnx_dest)
}

/// Instala en segundo plano Piper (si falta) y la voz solicitada (si falta).
pub fn spawn_ensure_runtime_and_voice(
    voice_id: Option<String>,
    tx: crossbeam_channel::Sender<SetupEvent>,
) {
    thread::Builder::new()
        .name("asset-installer".to_string())
        .spawn(move || {
            let need_piper = find_piper_binary().is_none();
            if need_piper {
                let tx_p = tx.clone();
                if let Err(err) = install_piper_runtime(move |message, fraction| {
                    let _ = tx_p.send(SetupEvent::Progress { message, fraction });
                }) {
                    let _ = tx.send(SetupEvent::Error(err));
                    return;
                }
            }

            let target_voice = voice_id.unwrap_or_else(|| DEFAULT_VOICE_ID.to_string());
            let already_has = list_available_voices()
                .iter()
                .any(|v| v.id == target_voice);

            if !already_has {
                let tx_v = tx.clone();
                if let Err(err) = download_catalog_voice(&target_voice, move |message, fraction| {
                    let _ = tx_v.send(SetupEvent::Progress { message, fraction });
                }) {
                    let _ = tx.send(SetupEvent::Error(err));
                    return;
                }
            }

            let _ = tx.send(SetupEvent::Done {
                message: format!("Voz {} lista para usar", voice_label_for_id(&target_voice)),
                voice_id: Some(target_voice),
            });
        })
        .ok();
}
