//! Extracción y limpieza ultrarrápida de texto desde PDF, imágenes (OCR) y archivos de texto.

use image::imageops::FilterType;
use image::{GrayImage, Luma};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread;
use tempfile::NamedTempFile;

pub const MIN_PDF_PAGE_CHARS: usize = 25;
pub const MIN_OCR_SIDE_PX: u32 = 1200;

pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tiff", "tif", "gif"];
pub const TEXT_EXTENSIONS: &[&str] = &["txt", "md", "rst", "csv", "log"];
pub const PDF_EXTENSIONS: &[&str] = &["pdf"];

fn hyphen_break_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"([a-záéíóúüñA-ZÁÉÍÓÚÜÑ]{2,})-\s*\n\s*([a-záéíóúüñ]{2,})")
            .expect("hyphen regex")
    })
}

fn page_number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^\s*(?:[-–—]?\s*\d{1,4}\s*[-–—]?|p(?:ág|ágina)\.?\s*\d{1,4})\s*$")
            .expect("page number regex")
    })
}

fn bullet_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*([•●▪▸◦*–—-]|\d+[.)])\s+").expect("bullet regex"))
}

fn heading_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[.!?:;…»”)\]]$").expect("heading end regex"))
}

fn multi_space_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[ \t]{2,}").expect("multi space regex"))
}

fn multi_newline_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\n{3,}").expect("multi newline regex"))
}

fn percent_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d)\s*%").expect("percent regex"))
}

fn celsius_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d)\s*°C\b").expect("celsius regex"))
}

fn fahrenheit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d)\s*°F\b").expect("fahrenheit regex"))
}

fn url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(?:https?://|www\.)\S+").expect("url regex"))
}

fn leading_bullet_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*[•●▪▸◦]\s*").expect("leading bullet regex"))
}

pub fn configure_hidden_command(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Limpia texto procedente de PDF u OCR para que la lectura sea fluida y natural.
pub fn clean_extracted_text(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }

    // Normalizar saltos de línea, ligaduras y caracteres invisibles
    let normalized = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{000c}', "\n\n")
        .replace('ﬁ', "fi")
        .replace('ﬂ', "fl")
        .replace('ﬀ', "ff")
        .replace('ﬃ', "ffi")
        .replace('ﬄ', "ffl")
        .replace(['\u{00ad}', '\u{200b}', '\u{feff}'], "");

    let cleaned = hyphen_break_re().replace_all(&normalized, "$1$2");

    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<String> = Vec::new();

    let flush_current = |paragraphs: &mut Vec<String>, current: &mut Vec<String>| {
        if !current.is_empty() {
            let joined = current.join(" ");
            let collapsed = multi_space_re().replace_all(&joined, " ");
            let trimmed = collapsed.trim();
            if !trimmed.is_empty() {
                paragraphs.push(trimmed.to_string());
            }
            current.clear();
        }
    };

    for raw_line in cleaned.split('\n') {
        let collapsed = multi_space_re().replace_all(raw_line, " ");
        let line = collapsed.trim();
        if line.is_empty() {
            flush_current(&mut paragraphs, &mut current);
            continue;
        }
        if page_number_re().is_match(line) {
            continue;
        }
        if bullet_line_re().is_match(line) {
            flush_current(&mut paragraphs, &mut current);
            let replaced = bullet_line_re().replace(line, "• ");
            current.push(replaced.into_owned());
            continue;
        }
        if let Some(prev) = current.last() {
            let is_all_upper = prev.chars().any(|c| c.is_alphabetic())
                && prev
                    .chars()
                    .filter(|c| c.is_alphabetic())
                    .all(|c| c.is_uppercase());
            if prev.chars().count() < 65 && !heading_end_re().is_match(prev) && is_all_upper {
                flush_current(&mut paragraphs, &mut current);
            }
        }
        current.push(line.to_string());
    }

    flush_current(&mut paragraphs, &mut current);
    let joined = paragraphs.join("\n\n");
    multi_newline_re()
        .replace_all(&joined, "\n\n")
        .trim()
        .to_string()
}

/// Expande símbolos frecuentes para mejorar la pronunciación del sintetizador.
pub fn normalize_for_speech(text: &str) -> String {
    let cleaned = clean_extracted_text(text);
    expand_speech_symbols(&cleaned)
}

/// Prepara un bloque de texto para síntesis sin alterar los offsets del editor.
pub fn prepare_speech_block(text: &str) -> String {
    let no_bullet = leading_bullet_re().replace(text, "");
    let expanded = expand_speech_symbols(&no_bullet);
    // Evitar saltos de línea internos en el JSON de Piper
    expanded.replace(['\r', '\n'], " ")
}

fn expand_speech_symbols(text: &str) -> String {
    let s = percent_re().replace_all(text, "$1 por ciento");
    let s = celsius_re().replace_all(&s, "$1 grados Celsius");
    let s = fahrenheit_re().replace_all(&s, "$1 grados Fahrenheit");
    url_re().replace_all(&s, "enlace web").into_owned()
}

/// Localiza el binario `tesseract` en PATH o rutas habituales de Windows/Linux.
pub fn find_tesseract() -> Option<PathBuf> {
    if let Some(p) = which_in_path(if cfg!(windows) { "tesseract.exe" } else { "tesseract" }) {
        return Some(p);
    }
    #[cfg(windows)]
    {
        let candidates = [
            r"C:\Program Files\Tesseract-OCR\tesseract.exe",
            r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe",
        ];
        for c in candidates {
            let p = PathBuf::from(c);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn which_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Preprocesa una imagen en Rust puro (escala de grises, escalado Lanczos, autocontraste, nitidez)
/// antes de pasarla a Tesseract OCR.
pub fn preprocess_image_for_ocr(image_path: &Path) -> Result<NamedTempFile, String> {
    let img = image::open(image_path).map_err(|e| format!("No se pudo abrir la imagen: {e}"))?;
    let mut gray: GrayImage = img.to_luma8();

    let (w, h) = gray.dimensions();
    let max_side = w.max(h);
    if max_side > 0 && max_side < MIN_OCR_SIDE_PX {
        let scale = (MIN_OCR_SIDE_PX as f32 / max_side as f32).min(2.5);
        let new_w = ((w as f32 * scale).round() as u32).max(1);
        let new_h = ((h as f32 * scale).round() as u32).max(1);
        gray = image::imageops::resize(&gray, new_w, new_h, FilterType::Lanczos3);
    }

    // Autocontraste con recorte del 1% en ambos extremos
    autocontrast_in_place(&mut gray);
    // Realce ligero de nitidez (unsharp mask)
    gray = image::imageops::unsharpen(&gray, 1.0, 4);

    let temp = NamedTempFile::with_suffix(".png")
        .map_err(|e| format!("No se pudo crear archivo temporal OCR: {e}"))?;
    gray.save_with_format(temp.path(), image::ImageFormat::Png)
        .map_err(|e| format!("No se pudo guardar imagen preprocesada: {e}"))?;
    Ok(temp)
}

fn autocontrast_in_place(img: &mut GrayImage) {
    let mut hist = [0u64; 256];
    for p in img.pixels() {
        hist[p.0[0] as usize] += 1;
    }
    let total: u64 = (img.width() as u64) * (img.height() as u64);
    if total == 0 {
        return;
    }
    let cutoff = total / 100;
    let mut acc = 0u64;
    let mut lo = 0u8;
    for (i, &c) in hist.iter().enumerate() {
        acc += c;
        if acc > cutoff {
            lo = i as u8;
            break;
        }
    }
    acc = 0;
    let mut hi = 255u8;
    for (i, &c) in hist.iter().enumerate().rev() {
        acc += c;
        if acc > cutoff {
            hi = i as u8;
            break;
        }
    }
    if hi <= lo {
        return;
    }
    let span = (hi - lo) as f32;
    for p in img.pixels_mut() {
        let v = p.0[0];
        let stretched = if v <= lo {
            0
        } else if v >= hi {
            255
        } else {
            (((v - lo) as f32 / span) * 255.0).round() as u8
        };
        *p = Luma([stretched]);
    }
}

/// Extrae texto de una imagen mediante Tesseract OCR con preprocesado nativo en Rust.
pub fn extract_text_from_image(image_path: &Path, lang: &str) -> Result<String, String> {
    if !image_path.is_file() {
        return Err(format!("No se encontró la imagen: {}", image_path.display()));
    }
    let tesseract = find_tesseract().ok_or_else(|| {
        "Tesseract OCR no está instalado en el sistema (instálalo para leer fotos o PDFs escaneados)."
            .to_string()
    })?;

    let preprocessed = preprocess_image_for_ocr(image_path).ok();
    let target = preprocessed
        .as_ref()
        .map(|f| f.path().to_path_buf())
        .unwrap_or_else(|| image_path.to_path_buf());

    let run_tess = |use_lang: Option<&str>| -> Result<std::process::Output, String> {
        let mut cmd = Command::new(&tesseract);
        cmd.arg(&target).arg("stdout");
        if let Some(l) = use_lang {
            cmd.arg("-l").arg(l).arg("--psm").arg("3");
        }
        configure_hidden_command(&mut cmd);
        cmd.output()
            .map_err(|e| format!("Error al ejecutar Tesseract: {e}"))
    };

    let mut output = run_tess(Some(lang))?;
    if !output.status.success() && lang.contains("spa") {
        output = run_tess(None)?;
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "Error de OCR: {}",
            if stderr.is_empty() {
                "falló tesseract".to_string()
            } else {
                stderr
            }
        ));
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    Ok(clean_extracted_text(&raw))
}

fn pdf_page_count_poppler(pdf_path: &Path) -> Option<usize> {
    let pdfinfo = which_in_path(if cfg!(windows) { "pdfinfo.exe" } else { "pdfinfo" })?;
    let mut cmd = Command::new(pdfinfo);
    cmd.arg(pdf_path);
    configure_hidden_command(&mut cmd);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("Pages:") {
            if let Ok(n) = rest.trim().parse::<usize>() {
                return Some(n);
            }
        }
    }
    None
}

fn ocr_pdf_page(pdf_path: &Path, page: usize, lang: &str) -> Option<String> {
    let pdftoppm = which_in_path(if cfg!(windows) { "pdftoppm.exe" } else { "pdftoppm" })?;
    find_tesseract()?;

    let tmpdir = tempfile::Builder::new()
        .prefix("readerfast_pdfocr_")
        .tempdir()
        .ok()?;
    let prefix = tmpdir.path().join("page");
    let mut cmd = Command::new(pdftoppm);
    cmd.args(["-r", "200", "-png", "-f", &page.to_string(), "-l", &page.to_string()])
        .arg(pdf_path)
        .arg(&prefix);
    configure_hidden_command(&mut cmd);
    let _ = cmd.output();

    let mut images: Vec<PathBuf> = fs::read_dir(tmpdir.path())
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    images.sort();
    let first = images.first()?;
    extract_text_from_image(first, lang).ok()
}

/// Extrae texto de un PDF: usa extracción nativa en Rust (`pdf-extract`) ultrarrápida
/// (cero dependencias externas en Windows y Linux), y si es un PDF escaneado recurre a OCR.
pub fn extract_text_from_pdf<F>(pdf_path: &Path, mut on_progress: F, lang: &str) -> Result<String, String>
where
    F: FnMut(String),
{
    if !pdf_path.is_file() {
        return Err(format!("No se encontró el PDF: {}", pdf_path.display()));
    }

    on_progress("Extrayendo texto del PDF…".to_string());

    // 1. Camino ultrarrápido nativo en Rust (funciona en Windows y Linux sin poppler)
    if let Ok(raw) = pdf_extract::extract_text(pdf_path) {
        let cleaned = clean_extracted_text(&raw);
        if cleaned.chars().count() >= MIN_PDF_PAGE_CHARS {
            return Ok(cleaned);
        }
    }

    // 2. Fallback con Poppler (`pdftotext`) + OCR por página si está escaneado
    let pdftotext = which_in_path(if cfg!(windows) { "pdftotext.exe" } else { "pdftotext" });
    if let Some(pdftotext_bin) = pdftotext {
        if let Some(total_pages) = pdf_page_count_poppler(pdf_path) {
            if total_pages > 0 {
                let mut pages_text = Vec::new();
                for page in 1..=total_pages {
                    on_progress(format!("Leyendo PDF (página {page} de {total_pages})…"));
                    let mut cmd = Command::new(&pdftotext_bin);
                    cmd.args([
                        "-f",
                        &page.to_string(),
                        "-l",
                        &page.to_string(),
                        "-enc",
                        "UTF-8",
                    ])
                    .arg(pdf_path)
                    .arg("-");
                    configure_hidden_command(&mut cmd);
                    let mut page_text = cmd
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                        .map(|o| clean_extracted_text(&String::from_utf8_lossy(&o.stdout)))
                        .unwrap_or_default();

                    if page_text.chars().count() < MIN_PDF_PAGE_CHARS {
                        on_progress(format!("OCR en página escaneada {page} de {total_pages}…"));
                        if let Some(ocr_text) = ocr_pdf_page(pdf_path, page, lang) {
                            if !ocr_text.is_empty() {
                                page_text = ocr_text;
                            }
                        }
                    }
                    if !page_text.is_empty() {
                        pages_text.push(page_text);
                    }
                }
                let joined = pages_text.join("\n\n").trim().to_string();
                if !joined.is_empty() {
                    return Ok(joined);
                }
            }
        } else {
            let mut cmd = Command::new(&pdftotext_bin);
            cmd.args(["-enc", "UTF-8"]).arg(pdf_path).arg("-");
            configure_hidden_command(&mut cmd);
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let text = clean_extracted_text(&String::from_utf8_lossy(&out.stdout));
                    if text.chars().count() >= MIN_PDF_PAGE_CHARS {
                        return Ok(text);
                    }
                }
            }
            on_progress("Aplicando OCR al PDF escaneado…".to_string());
            if let Some(ocr) = ocr_pdf_page(pdf_path, 1, lang) {
                if !ocr.is_empty() {
                    return Ok(ocr);
                }
            }
        }
    } else if let Some(ocr) = ocr_pdf_page(pdf_path, 1, lang) {
        if !ocr.is_empty() {
            return Ok(ocr);
        }
    }

    Err("No se detectó texto en el PDF. Si es un PDF escaneado, instala Tesseract OCR y Poppler.".to_string())
}

/// Extrae y limpia texto desde PDF, imagen o archivo de texto plano.
pub fn extract_text_from_file<F>(file_path: &Path, mut on_progress: F) -> Result<String, String>
where
    F: FnMut(String),
{
    if !file_path.is_file() {
        return Err(format!("El archivo no existe: {}", file_path.display()));
    }
    let ext = file_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    let name = file_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("documento");

    if PDF_EXTENSIONS.contains(&ext.as_str()) {
        return extract_text_from_pdf(file_path, on_progress, "spa+eng");
    }
    if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        on_progress(format!("Reconociendo texto en {name} (OCR)…"));
        return extract_text_from_image(file_path, "spa+eng");
    }
    if TEXT_EXTENSIONS.contains(&ext.as_str()) || ext.is_empty() {
        on_progress(format!("Cargando {name}…"));
        let bytes = fs::read(file_path).map_err(|e| format!("No se pudo leer {name}: {e}"))?;
        let raw = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(err) => {
                // Fallback Latin-1 (ISO-8859-1)
                err.into_bytes().into_iter().map(|b| b as char).collect()
            }
        };
        return Ok(clean_extracted_text(&raw));
    }

    Err(format!(
        "Formato no soportado (.{ext}). Usa PDF, imagen o archivo de texto."
    ))
}

#[derive(Debug, Clone)]
pub enum ImportEvent {
    Progress(String),
    Done { text: String, source_name: String },
    Error(String),
}

/// Lanza la importación de un archivo en un hilo secundario sin bloquear la UI.
pub fn spawn_import_file(file_path: PathBuf, tx: crossbeam_channel::Sender<ImportEvent>) {
    let name = file_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("documento")
        .to_string();
    let _ = tx.send(ImportEvent::Progress(format!("Abriendo {name}…")));

    thread::Builder::new()
        .name("doc-importer".to_string())
        .spawn(move || {
            let tx_prog = tx.clone();
            match extract_text_from_file(&file_path, move |msg| {
                let _ = tx_prog.send(ImportEvent::Progress(msg));
            }) {
                Ok(text) if !text.trim().is_empty() => {
                    let _ = tx.send(ImportEvent::Done {
                        text,
                        source_name: name,
                    });
                }
                Ok(_) => {
                    let _ = tx.send(ImportEvent::Error(format!(
                        "No se detectó texto en «{name}»."
                    )));
                }
                Err(err) => {
                    let _ = tx.send(ImportEvent::Error(err));
                }
            }
        })
        .ok();
}

/// Lanza OCR sobre una imagen RGBA procedente del portapapeles en un hilo secundario.
pub fn spawn_import_rgba_image(
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    tx: crossbeam_channel::Sender<ImportEvent>,
) {
    let _ = tx.send(ImportEvent::Progress(
        "Reconociendo texto de la imagen pegada (OCR)…".to_string(),
    ));
    thread::Builder::new()
        .name("clipboard-ocr".to_string())
        .spawn(move || {
            let Some(img) = image::RgbaImage::from_raw(width as u32, height as u32, rgba) else {
                let _ = tx.send(ImportEvent::Error(
                    "Imagen del portapapeles inválida.".to_string(),
                ));
                return;
            };
            let temp = match NamedTempFile::with_suffix(".png") {
                Ok(t) => t,
                Err(e) => {
                    let _ = tx.send(ImportEvent::Error(format!("Error temporal OCR: {e}")));
                    return;
                }
            };
            if let Err(e) = img.save_with_format(temp.path(), image::ImageFormat::Png) {
                let _ = tx.send(ImportEvent::Error(format!(
                    "No se pudo procesar la imagen del portapapeles: {e}"
                )));
                return;
            }
            match extract_text_from_image(temp.path(), "spa+eng") {
                Ok(text) if !text.trim().is_empty() => {
                    let _ = tx.send(ImportEvent::Done {
                        text,
                        source_name: "Imagen del portapapeles".to_string(),
                    });
                }
                Ok(_) => {
                    let _ = tx.send(ImportEvent::Error(
                        "No se detectó texto en la imagen del portapapeles.".to_string(),
                    ));
                }
                Err(err) => {
                    let _ = tx.send(ImportEvent::Error(err));
                }
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_extracted_text_joins_hyphenated_words_and_lines() {
        let raw = "CAPÍTULO UNO\n\
                   Este es un docu-\n\
                   mento extraído de un PDF con lí-\n\
                   neas cortadas.\n\
                      12   \n\n\
                   Segundo párrafo con   espacios   dobles\n\
                   y continuación en la misma frase.\n";
        let cleaned = clean_extracted_text(raw);
        assert!(cleaned.contains("documento extraído"), "got: {cleaned}");
        assert!(cleaned.contains("líneas cortadas."), "got: {cleaned}");
        assert!(
            cleaned.contains("\n\nSegundo párrafo con espacios dobles y continuación"),
            "got: {cleaned}"
        );
        assert!(!cleaned.contains("\n12\n"), "got: {cleaned}");
    }

    #[test]
    fn normalize_for_speech_expands_symbols() {
        let speech = normalize_for_speech("Subió un 25% a 22 °C en https://ejemplo.com.");
        assert!(speech.contains("25 por ciento"));
        assert!(speech.contains("22 grados Celsius"));
        assert!(speech.contains("enlace web"));
    }

    #[test]
    fn prepare_speech_block_cleans_bullets_and_percentages() {
        let spoken = prepare_speech_block("• Crecimiento del 15% anual.");
        assert!(!spoken.starts_with('•'));
        assert!(spoken.contains("15 por ciento"));
    }

    #[test]
    fn extract_text_from_txt_file() {
        let tmp = NamedTempFile::with_suffix(".txt").unwrap();
        fs::write(tmp.path(), "Hola mundo-\nnuevo.\n\nOtra línea.").unwrap();
        let extracted = extract_text_from_file(tmp.path(), |_| {}).unwrap();
        assert!(extracted.contains("Hola mundonuevo."));
        assert!(extracted.contains("Otra línea."));
    }
}
