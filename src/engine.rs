//! Motor Piper TTS nativo en hilo dedicado: proceso Piper residente en memoria
//! (carga el modelo ONNX una sola vez, síntesis ~17x más rápida que tiempo real),
//! cambio de voz, control de velocidad y cancelación instantánea.

use crate::assets::find_piper_binary;
use crate::extractor::{configure_hidden_command, prepare_speech_block};
use crossbeam_channel::{unbounded, Sender};
use regex::Regex;
use serde::Serialize;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use tempfile::TempDir;

pub const MAX_BLOCK_CHARS: usize = 1000;

fn paragraph_break_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\n\s*\n").expect("paragraph break regex"))
}

fn sentence_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"[.!?…]["'»”)\]]*\s+"#).expect("sentence end regex"))
}

fn whitespace_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").expect("whitespace regex"))
}

/// Divide sin perder un solo carácter: `split_blocks(t).concat() == t`.
pub fn split_blocks(text: &str, max_chars: usize) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }

    // Separar párrafos conservando los separadores exactamente
    let mut paragraphs = Vec::new();
    let mut last = 0usize;
    for m in paragraph_break_re().find_iter(text) {
        paragraphs.push(&text[last..m.end()]);
        last = m.end();
    }
    if last < text.len() {
        paragraphs.push(&text[last..]);
    }

    let mut blocks = Vec::new();
    for mut paragraph in paragraphs {
        while paragraph.chars().count() > max_chars {
            let byte_limit = char_idx_to_byte(paragraph, max_chars);
            let cut = find_cut(&paragraph[..byte_limit]);
            blocks.push(paragraph[..cut].to_string());
            paragraph = &paragraph[cut..];
        }
        if !paragraph.is_empty() {
            blocks.push(paragraph.to_string());
        }
    }
    blocks
}

fn char_idx_to_byte(s: &str, max_chars: usize) -> usize {
    s.char_indices()
        .nth(max_chars)
        .map(|(idx, _)| idx)
        .unwrap_or(s.len())
}

fn find_cut(window: &str) -> usize {
    if let Some(m) = sentence_end_re().find_iter(window).last() {
        return m.end();
    }
    if let Some(m) = whitespace_re().find_iter(window).last() {
        return m.end();
    }
    window.len()
}

/// Lee la frecuencia de muestreo (`sample_rate`) y `length_scale` base desde `<voice>.onnx.json`.
pub fn read_voice_config(model_path: &Path) -> Result<(u32, f32), String> {
    let json_path = PathBuf::from(format!("{}.json", model_path.display()));
    let content = fs::read_to_string(&json_path)
        .map_err(|e| format!("No se pudo leer configuración de voz ({}): {e}", json_path.display()))?;
    let val: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| format!("JSON de voz inválido: {e}"))?;
    let sample_rate = val
        .pointer("/audio/sample_rate")
        .and_then(|v| v.as_u64())
        .unwrap_or(22050) as u32;
    let length_scale = val
        .pointer("/inference/length_scale")
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0) as f32;
    Ok((sample_rate, if length_scale > 0.0 { length_scale } else { 1.0 }))
}

/// Parsea un archivo WAV PCM 16-bit mono en muestras `Vec<i16>` y `sample_rate`.
pub fn parse_wav_pcm(bytes: &[u8]) -> Result<(u32, Vec<i16>), String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("Archivo WAV inválido generado por Piper".to_string());
    }
    let mut offset = 12usize;
    let mut sample_rate = 22050u32;
    while offset + 8 <= bytes.len() {
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .map_err(|_| "Encabezado WAV corrupto".to_string())?,
        ) as usize;
        offset += 8;
        if chunk_id == b"fmt " && offset + 16 <= bytes.len() {
            sample_rate = u32::from_le_bytes(
                bytes[offset + 4..offset + 8]
                    .try_into()
                    .map_err(|_| "Chunk fmt inválido".to_string())?,
            );
        } else if chunk_id == b"data" {
            let end = (offset + chunk_size).min(bytes.len());
            let pcm_bytes = &bytes[offset..end];
            let mut samples = Vec::with_capacity(pcm_bytes.len() / 2);
            for pair in pcm_bytes.chunks_exact(2) {
                samples.push(i16::from_le_bytes([pair[0], pair[1]]));
            }
            return Ok((sample_rate, samples));
        }
        offset = offset.saturating_add(chunk_size + (chunk_size % 2));
    }
    Err("No se encontró el bloque de datos PCM en el WAV".to_string())
}

#[derive(Serialize)]
struct PiperInput<'a> {
    text: &'a str,
    output_file: &'a str,
}

struct PiperProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    model_path: PathBuf,
    length_scale: f32,
    sample_rate: u32,
    counter: u64,
    tmpdir: TempDir,
}

impl PiperProcess {
    fn spawn(model_path: &Path, speed: f32) -> Result<Self, String> {
        if !model_path.is_file() {
            return Err(format!("Modelo de voz no encontrado: {}", model_path.display()));
        }
        let piper_bin = find_piper_binary().ok_or_else(|| {
            "Motor Piper no encontrado. Pulsa «Instalar motor/voz» para descargarlo automáticamente."
                .to_string()
        })?;

        let (sample_rate, base_length_scale) = read_voice_config(model_path)?;
        let effective_length_scale = base_length_scale / speed.clamp(0.5, 2.0);
        let tmpdir = tempfile::Builder::new()
            .prefix("readerfast_tts_")
            .tempdir()
            .map_err(|e| format!("No se pudo crear directorio temporal TTS: {e}"))?;

        let mut cmd = Command::new(&piper_bin);
        cmd.arg("--model")
            .arg(model_path)
            .arg("--length_scale")
            .arg(format!("{effective_length_scale:.4}"))
            .arg("--json-input")
            .arg("--quiet")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        if let Some(piper_dir) = piper_bin.parent() {
            let espeak_data = piper_dir.join("espeak-ng-data");
            if espeak_data.is_dir() {
                cmd.arg("--espeak_data").arg(&espeak_data);
            }
            #[cfg(target_os = "linux")]
            {
                let mut ld = piper_dir.as_os_str().to_os_string();
                if let Some(existing) = std::env::var_os("LD_LIBRARY_PATH") {
                    if !existing.is_empty() {
                        ld.push(":");
                        ld.push(existing);
                    }
                }
                cmd.env("LD_LIBRARY_PATH", ld);
            }
        }
        configure_hidden_command(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("No se pudo iniciar Piper ({}): {e}", piper_bin.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "No se pudo abrir stdin de Piper".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "No se pudo abrir stdout de Piper".to_string())?;

        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            model_path: model_path.to_path_buf(),
            length_scale: effective_length_scale,
            sample_rate,
            counter: 0,
            tmpdir,
        })
    }

    fn synthesize_block(&mut self, text: &str) -> Result<Vec<i16>, String> {
        self.counter += 1;
        let wav_path = self.tmpdir.path().join(format!("seg_{}.wav", self.counter));
        let wav_str = wav_path.to_string_lossy().to_string();

        let payload = PiperInput {
            text,
            output_file: &wav_str,
        };
        let mut line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        line.push('\n');

        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("Error enviando texto a Piper: {e}"))?;

        let mut response = String::new();
        let n = self
            .stdout
            .read_line(&mut response)
            .map_err(|e| format!("Error leyendo respuesta de Piper: {e}"))?;
        if n == 0 {
            return Err("El proceso Piper terminó inesperadamente".to_string());
        }

        let wav_bytes = fs::read(&wav_path)
            .map_err(|e| format!("No se pudo leer el audio generado por Piper: {e}"))?;
        let _ = fs::remove_file(&wav_path);

        let (_rate, samples) = parse_wav_pcm(&wav_bytes)?;
        Ok(samples)
    }
}

impl Drop for PiperProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    VoiceReady { sample_rate: u32, model_path: PathBuf },
    VoiceError(String),
    SynthesisError(String),
}

pub type ChunkCallback = Box<dyn FnMut(Vec<i16>) -> bool + Send>;
pub type EndCallback = Box<dyn FnOnce() + Send>;

enum EngineCmd {
    Load {
        model_path: PathBuf,
        speed: f32,
    },
    Speak {
        text: String,
        generation: u64,
        speed: f32,
        on_chunk: ChunkCallback,
        on_end: EndCallback,
    },
    Shutdown,
}

pub struct PiperEngine {
    cmd_tx: Sender<EngineCmd>,
    generation: Arc<AtomicU64>,
    speed: f32,
    worker: Option<JoinHandle<()>>,
}

impl PiperEngine {
    pub fn new(event_tx: Sender<EngineEvent>) -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<EngineCmd>();
        let generation = Arc::new(AtomicU64::new(0));
        let gen_worker = Arc::clone(&generation);

        let worker = thread::Builder::new()
            .name("piper-engine".to_string())
            .spawn(move || {
                let mut proc: Option<PiperProcess> = None;
                let mut last_error: Option<String> = None;
                let mut current_model: Option<PathBuf> = None;

                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        EngineCmd::Shutdown => break,
                        EngineCmd::Load { model_path, speed } => {
                            proc = None;
                            current_model = Some(model_path.clone());
                            match PiperProcess::spawn(&model_path, speed) {
                                Ok(p) => {
                                    let sr = p.sample_rate;
                                    proc = Some(p);
                                    last_error = None;
                                    let _ = event_tx.send(EngineEvent::VoiceReady {
                                        sample_rate: sr,
                                        model_path,
                                    });
                                }
                                Err(err) => {
                                    last_error = Some(err.clone());
                                    let _ = event_tx.send(EngineEvent::VoiceError(err));
                                }
                            }
                        }
                        EngineCmd::Speak {
                            text,
                            generation: job_gen,
                            speed,
                            mut on_chunk,
                            on_end,
                        } => {
                            if job_gen != gen_worker.load(Ordering::Acquire) {
                                continue;
                            }
                            if let Some(ref err) = last_error {
                                let _ = event_tx.send(EngineEvent::SynthesisError(err.clone()));
                                continue;
                            }

                            // Asegurar que Piper esté corriendo con la velocidad pedida
                            let need_respawn = match (&proc, &current_model) {
                                (Some(p), Some(m)) => {
                                    let base = read_voice_config(m).map(|(_, l)| l).unwrap_or(1.0);
                                    let desired_ls = base / speed.clamp(0.5, 2.0);
                                    p.model_path != *m || (p.length_scale - desired_ls).abs() > 0.01
                                }
                                (None, Some(_)) => true,
                                _ => false,
                            };
                            if need_respawn {
                                if let Some(ref m) = current_model {
                                    proc = None;
                                    match PiperProcess::spawn(m, speed) {
                                        Ok(p) => proc = Some(p),
                                        Err(err) => {
                                            let _ = event_tx
                                                .send(EngineEvent::SynthesisError(err));
                                            continue;
                                        }
                                    }
                                }
                            }

                            let Some(ref mut active_proc) = proc else {
                                let _ = event_tx.send(EngineEvent::SynthesisError(
                                    "No hay ninguna voz cargada.".to_string(),
                                ));
                                continue;
                            };

                            let mut aborted = false;
                            for block in split_blocks(&text, MAX_BLOCK_CHARS) {
                                if job_gen != gen_worker.load(Ordering::Acquire) {
                                    aborted = true;
                                    break;
                                }
                                if block.trim().is_empty() {
                                    continue;
                                }
                                let spoken = prepare_speech_block(&block);
                                if spoken.trim().is_empty() {
                                    continue;
                                }
                                match active_proc.synthesize_block(&spoken) {
                                    Ok(samples) => {
                                        if job_gen != gen_worker.load(Ordering::Acquire) {
                                            aborted = true;
                                            break;
                                        }
                                        if !samples.is_empty() && !on_chunk(samples) {
                                            aborted = true;
                                            break;
                                        }
                                    }
                                    Err(err) => {
                                        // Si el proceso murió, descartarlo para reintentar limpio
                                        proc = None;
                                        let _ = event_tx.send(EngineEvent::SynthesisError(format!(
                                            "Error de síntesis: {err}"
                                        )));
                                        aborted = true;
                                        break;
                                    }
                                }
                            }

                            if !aborted && job_gen == gen_worker.load(Ordering::Acquire) {
                                on_end();
                            }
                        }
                    }
                }
            })
            .expect("spawn piper engine thread");

        Self {
            cmd_tx,
            generation,
            speed: 1.0,
            worker: Some(worker),
        }
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed.clamp(0.5, 2.0);
    }

    pub fn load(&self, model_path: PathBuf) {
        self.cancel();
        let _ = self.cmd_tx.send(EngineCmd::Load {
            model_path,
            speed: self.speed,
        });
    }

    pub fn switch_voice(&self, model_path: PathBuf) {
        self.load(model_path);
    }

    pub fn speak<F, E>(&self, text: String, on_chunk: F, on_end: E)
    where
        F: FnMut(Vec<i16>) -> bool + Send + 'static,
        E: FnOnce() + Send + 'static,
    {
        let gen = self.generation.load(Ordering::Acquire);
        let _ = self.cmd_tx.send(EngineCmd::Speak {
            text,
            generation: gen,
            speed: self.speed,
            on_chunk: Box::new(on_chunk),
            on_end: Box::new(on_end),
        });
    }

    pub fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn close(&mut self) {
        self.cancel();
        let _ = self.cmd_tx.send(EngineCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PiperEngine {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_blocks_preserves_every_character() {
        let cases = [
            "".to_string(),
            "   \n\n ".to_string(),
            "Una frase.".to_string(),
            "Uno.\n\nDos.\n\n\nTres.\n".to_string(),
            "El Dr. García llegó. ".repeat(500),
            "x".repeat(3500),
            "palabra ".repeat(1000),
        ];
        for text in cases {
            let blocks = split_blocks(&text, MAX_BLOCK_CHARS);
            assert_eq!(blocks.concat(), text);
            assert!(blocks.iter().all(|b| b.chars().count() <= MAX_BLOCK_CHARS));
        }
    }
}
