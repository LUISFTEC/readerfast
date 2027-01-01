//! Interfaz gráfica profesional Studio Pro (Windows y Linux) en Rust con egui/eframe.

use crate::assets::{
    default_model_path, delete_installed_voice, find_piper_binary, list_available_voices,
    spawn_ensure_runtime_and_voice, SetupEvent, VoiceInfo, VoiceLangGroup, DEFAULT_VOICE_ID,
    VOICE_CATALOG,
};
use crate::config::{detect_system_dark_mode, AppConfig, ThemeMode};
use crate::engine::{EngineEvent, PiperEngine};
use crate::extractor::{
    clean_extracted_text, spawn_import_file, spawn_import_rgba_image, ImportEvent,
};
use crate::icons::{
    circle_icon_button, pill_button, studio_progress_bar, studio_volume_slider, ButtonStyle,
    IconKind,
};
use crate::integration::{
    capture_selected_text, spawn_ipc_server, ExternalCommand, HotkeyBridge,
};
use crate::player::{Player, PlayerEvent, PlayerState, NANOSECONDS};
use crate::segmenter::{compute_text_stats, segment_text, Segment, TextStats};
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, ScrollArea,
    Shadow, Stroke, TextEdit, TextFormat, Vec2, ViewportCommand, WindowLevel,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SPEED_PRESETS: &[(&str, f32)] = &[
    ("0.75×", 0.75),
    ("0.90×", 0.90),
    ("1.00×", 1.00),
    ("1.15×", 1.15),
    ("1.25×", 1.25),
    ("1.50×", 1.50),
    ("1.75×", 1.75),
];

#[derive(Debug, Clone)]
pub enum StartupAction {
    None,
    OpenFile(PathBuf),
    ReadText { text: String, source: String },
}

#[derive(Debug, Clone)]
struct TimelineEntry {
    start_ns: u64,
    byte_start: usize,
    byte_end: usize,
    seg_idx: usize,
}

struct ReadingSession {
    session: u64,
    segments: Vec<Segment>,
    timeline: Arc<Mutex<Vec<TimelineEntry>>>,
    timeline_idx: Option<usize>,
    current_segment: usize,
    highlighted: Option<(usize, usize)>,
    scroll_to_highlight: bool,
}

struct Toast {
    message: String,
    created: Instant,
    is_error: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResolvedTheme {
    Light,
    Dark,
    Sepia,
}

struct UiPalette {
    canvas: Color32,
    bar_bg: Color32,
    card_bg: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    accent_hover: Color32,
    accent_active: Color32,
    accent_glow: Color32,
    highlight: Color32,
    border: Color32,
    track_bg: Color32,
    knob_fill: Color32,
    pill_bg: Color32,
    pill_hover: Color32,
    pill_active: Color32,
    pill_border: Color32,
    pill_border_hover: Color32,
    ghost_hover: Color32,
    ghost_active: Color32,
    danger_hover: Color32,
    danger_fg: Color32,
    success: Color32,
    shadow: Shadow,
}

impl UiPalette {
    fn primary_btn(&self) -> ButtonStyle {
        ButtonStyle {
            bg: self.accent,
            bg_hover: self.accent_hover,
            bg_active: self.accent_active,
            border: Color32::TRANSPARENT,
            border_hover: Color32::TRANSPARENT,
            fg: Color32::WHITE,
            glow: Some(self.accent_glow),
        }
    }

    fn secondary_pill(&self) -> ButtonStyle {
        ButtonStyle {
            bg: self.pill_bg,
            bg_hover: self.pill_hover,
            bg_active: self.pill_active,
            border: self.pill_border,
            border_hover: self.pill_border_hover,
            fg: self.text,
            glow: None,
        }
    }

    fn ghost_btn(&self) -> ButtonStyle {
        ButtonStyle {
            bg: Color32::TRANSPARENT,
            bg_hover: self.ghost_hover,
            bg_active: self.ghost_active,
            border: Color32::TRANSPARENT,
            border_hover: self.pill_border,
            fg: self.text,
            glow: None,
        }
    }

    fn stop_btn(&self) -> ButtonStyle {
        ButtonStyle {
            bg: self.pill_bg,
            bg_hover: self.danger_hover,
            bg_active: self.danger_hover,
            border: self.pill_border,
            border_hover: self.danger_fg.gamma_multiply(0.55),
            fg: self.text,
            glow: None,
        }
    }

    fn active_toggle(&self) -> ButtonStyle {
        ButtonStyle {
            bg: self.accent,
            bg_hover: self.accent_hover,
            bg_active: self.accent_active,
            border: Color32::TRANSPARENT,
            border_hover: Color32::TRANSPARENT,
            fg: Color32::WHITE,
            glow: Some(self.accent_glow),
        }
    }
}

pub struct ReaderApp {
    config: AppConfig,
    system_is_dark: bool,
    last_theme_check: Instant,
    applied_always_on_top: bool,
    applied_mini_mode: bool,

    text: String,
    stats: TextStats,
    source_label: String,
    subtitle: String,
    last_volume_nonzero: f32,

    voices: Vec<VoiceInfo>,
    selected_voice_idx: usize,
    voice_tab: VoiceLangGroup,
    switching_voice: bool,
    importing: bool,
    installing: bool,
    install_progress: f32,
    install_message: String,
    needs_setup: bool,
    show_voices_window: bool,
    show_integration_window: bool,
    show_design_window: bool,

    engine: PiperEngine,
    engine_rx: Receiver<EngineEvent>,
    player: Option<Arc<Player>>,
    player_tx: Sender<PlayerEvent>,
    player_rx: Receiver<PlayerEvent>,
    sample_rate: u32,

    import_tx: Sender<ImportEvent>,
    import_rx: Receiver<ImportEvent>,
    setup_tx: Sender<SetupEvent>,
    setup_rx: Receiver<SetupEvent>,
    file_pick_tx: Sender<Option<PathBuf>>,
    file_pick_rx: Receiver<Option<PathBuf>>,

    ipc_rx: Receiver<ExternalCommand>,
    hotkeys: Option<HotkeyBridge>,
    last_clipboard_check: Instant,
    last_clipboard_text: Option<String>,
    pending_auto_play: bool,

    all_segments: Vec<Segment>,
    reading: Option<ReadingSession>,
    toast: Option<Toast>,
}

impl ReaderApp {
    pub fn new(startup: StartupAction) -> Self {
        let mut config = AppConfig::load();
        config.speed_idx = config.speed_idx.min(SPEED_PRESETS.len() - 1);
        config.font_pt = config.font_pt.clamp(11.0, 28.0);
        config.volume = config.volume.clamp(0.0, 1.0);

        let (engine_tx, engine_rx) = unbounded();
        let (player_tx, player_rx) = unbounded();
        let (import_tx, import_rx) = unbounded();
        let (setup_tx, setup_rx) = unbounded();
        let (file_pick_tx, file_pick_rx) = unbounded();
        let (ipc_tx, ipc_rx) = unbounded();

        let is_primary =
            std::env::var_os("READERFAST_STANDALONE").is_none() && spawn_ipc_server(ipc_tx);
        let hotkeys = if is_primary {
            HotkeyBridge::try_register()
        } else {
            None
        };

        let mut engine = PiperEngine::new(engine_tx);
        engine.set_speed(SPEED_PRESETS[config.speed_idx].1);

        let voices = list_available_voices();
        let selected_voice_idx = config
            .voice_id
            .as_deref()
            .and_then(|id| voices.iter().position(|v| v.id == id))
            .unwrap_or(0);

        let has_piper = find_piper_binary().is_some();
        let needs_setup = !has_piper || voices.is_empty();
        let system_is_dark = detect_system_dark_mode();

        let initial_clip = arboard::Clipboard::new()
            .ok()
            .and_then(|mut cb| cb.get_text().ok());

        let mut app = Self {
            last_volume_nonzero: if config.volume > 0.05 {
                config.volume
            } else {
                1.0
            },
            config,
            system_is_dark,
            last_theme_check: Instant::now(),
            applied_always_on_top: false,
            applied_mini_mode: false,

            text: String::new(),
            stats: compute_text_stats("", 1.0),
            source_label: "Arrastra un PDF, foto o texto · Atajo global: Ctrl+Alt+R".to_string(),
            subtitle: if needs_setup {
                "Instalación inicial".to_string()
            } else {
                "Cargando voz…".to_string()
            },

            voices,
            selected_voice_idx,
            voice_tab: VoiceLangGroup::Spanish,
            switching_voice: !needs_setup,
            importing: false,
            installing: false,
            install_progress: 0.0,
            install_message: String::new(),
            needs_setup,
            show_voices_window: false,
            show_integration_window: false,
            show_design_window: false,

            engine,
            engine_rx,
            player: None,
            player_tx,
            player_rx,
            sample_rate: 22050,

            import_tx,
            import_rx,
            setup_tx,
            setup_rx,
            file_pick_tx,
            file_pick_rx,

            ipc_rx,
            hotkeys,
            last_clipboard_check: Instant::now(),
            last_clipboard_text: initial_clip,
            pending_auto_play: false,

            all_segments: Vec::new(),
            reading: None,
            toast: None,
        };

        if !needs_setup {
            let model = app
                .voices
                .get(app.selected_voice_idx)
                .map(|v| v.path.clone())
                .unwrap_or_else(default_model_path);
            app.engine.load(model);
        } else {
            app.start_setup(Some(DEFAULT_VOICE_ID.to_string()));
        }

        match startup {
            StartupAction::None => {}
            StartupAction::OpenFile(path) => app.load_file(path),
            StartupAction::ReadText { text, source } => {
                app.receive_external_text(text, source, true);
            }
        }

        app
    }

    fn save_config(&self) {
        self.config.save();
    }

    fn resolved_theme(&self) -> ResolvedTheme {
        match self.config.theme {
            ThemeMode::System => {
                if self.system_is_dark {
                    ResolvedTheme::Dark
                } else {
                    ResolvedTheme::Light
                }
            }
            ThemeMode::Light => ResolvedTheme::Light,
            ThemeMode::Dark => ResolvedTheme::Dark,
            ThemeMode::Sepia => ResolvedTheme::Sepia,
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            message: msg.into(),
            created: Instant::now(),
            is_error,
        });
    }

    fn player_state(&self) -> PlayerState {
        self.player
            .as_ref()
            .map(|p| p.state())
            .unwrap_or(PlayerState::Idle)
    }

    fn update_stats(&mut self) {
        self.stats = compute_text_stats(&self.text, self.engine.speed());
    }

    fn start_setup(&mut self, voice_id: Option<String>) {
        if self.installing {
            return;
        }
        self.installing = true;
        self.install_progress = 0.02;
        self.install_message = "Preparando motor de voz y modelos…".to_string();
        self.subtitle = "Descargando voz…".to_string();
        spawn_ensure_runtime_and_voice(voice_id, self.setup_tx.clone());
    }

    fn load_file(&mut self, path: PathBuf) {
        if self.player_state() != PlayerState::Idle {
            self.stop_reading();
        }
        self.importing = true;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("documento")
            .to_string();
        self.source_label = format!("Procesando {name}…");
        spawn_import_file(path, self.import_tx.clone());
    }

    fn receive_external_text(&mut self, raw: String, source: String, auto_play: bool) {
        let cleaned = clean_extracted_text(&raw);
        if cleaned.trim().is_empty() {
            return;
        }
        if self.player_state() != PlayerState::Idle {
            self.stop_reading();
        }
        self.text = cleaned;
        self.update_stats();
        self.source_label = format!("Fuente: {source}");
        self.show_toast(format!("Leyendo: {source}"), false);
        if auto_play {
            if self.player.is_some() && !self.switching_voice && !self.installing {
                self.play_or_resume();
            } else {
                self.pending_auto_play = true;
            }
        }
    }

    fn open_file_dialog(&mut self) {
        let tx = self.file_pick_tx.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("Abrir documento o imagen para leer")
                .add_filter(
                    "Documentos e imágenes (PDF, PNG, JPG, TXT)",
                    &[
                        "pdf", "png", "jpg", "jpeg", "webp", "bmp", "tiff", "tif", "txt", "md",
                        "rst",
                    ],
                )
                .add_filter("Documentos PDF", &["pdf"])
                .add_filter(
                    "Fotos e imágenes (OCR)",
                    &["png", "jpg", "jpeg", "webp", "bmp", "tiff", "tif"],
                )
                .add_filter("Archivos de texto", &["txt", "md", "rst", "csv", "log"])
                .pick_file();
            let _ = tx.send(picked);
        });
    }

    fn smart_paste(&mut self) {
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            self.show_toast("No se pudo acceder al portapapeles", true);
            return;
        };
        if let Ok(img) = clipboard.get_image() {
            if self.player_state() != PlayerState::Idle {
                self.stop_reading();
            }
            self.importing = true;
            self.source_label = "Reconociendo texto de la imagen pegada (OCR)…".to_string();
            spawn_import_rgba_image(
                img.width,
                img.height,
                img.bytes.into_owned(),
                self.import_tx.clone(),
            );
            return;
        }
        if let Ok(txt) = clipboard.get_text() {
            if !txt.trim().is_empty() {
                self.last_clipboard_text = Some(txt.clone());
                let cleaned = clean_extracted_text(&txt);
                self.text = cleaned;
                self.update_stats();
                self.source_label = "Texto pegado y limpiado del portapapeles".to_string();
                self.show_toast("Texto pegado y optimizado para lectura", false);
                return;
            }
        }
        self.show_toast("El portapapeles no contiene imagen ni texto", false);
    }

    fn read_current_selection_now(&mut self) {
        if let Some(sel) = capture_selected_text(false) {
            self.receive_external_text(sel, "Selección actual".to_string(), true);
        } else {
            self.show_toast(
                "No se detectó texto seleccionado ni en el portapapeles",
                false,
            );
        }
    }

    fn clean_current_text(&mut self) {
        if self.text.trim().is_empty() {
            return;
        }
        self.text = clean_extracted_text(&self.text);
        self.update_stats();
        self.show_toast("Texto limpiado para lectura continua", false);
    }

    fn clear_text(&mut self) {
        if self.player_state() != PlayerState::Idle {
            self.stop_reading();
        }
        self.text.clear();
        self.all_segments.clear();
        self.update_stats();
        self.source_label = "Arrastra un PDF, foto o texto · Atajo global: Ctrl+Alt+R".to_string();
    }

    fn play_or_resume(&mut self) {
        let Some(ref player) = self.player else {
            return;
        };
        if player.state() == PlayerState::Paused {
            player.resume();
            self.refresh_subtitle();
            return;
        }
        let segments = segment_text(&self.text);
        if segments.is_empty() {
            return;
        }
        self.all_segments = segments.clone();
        self.start_reading(segments, 0);
    }

    fn start_reading(&mut self, segments_to_play: Vec<Segment>, base_index: usize) {
        let Some(ref player) = self.player else {
            return;
        };
        let player_arc = Arc::clone(player);
        let session = player_arc.begin();
        if player_arc.state() == PlayerState::Idle {
            return;
        }
        if self.all_segments.is_empty() {
            self.all_segments = segments_to_play.clone();
        }

        let timeline = Arc::new(Mutex::new(Vec::<TimelineEntry>::new()));
        let written_ns = Arc::new(Mutex::new(player_arc.lead_silence_ns));
        let rate = self.sample_rate.max(8000) as u64;
        let last_idx = segments_to_play.len().saturating_sub(1);

        let initial_hl = segments_to_play.first().map(|s| (s.start, s.end));
        self.reading = Some(ReadingSession {
            session,
            segments: self.all_segments.clone(),
            timeline: Arc::clone(&timeline),
            timeline_idx: None,
            current_segment: base_index,
            highlighted: initial_hl,
            scroll_to_highlight: true,
        });

        for (i, segment) in segments_to_play.into_iter().enumerate() {
            let abs_idx = base_index + i;
            let p_chunk = Arc::clone(&player_arc);
            let tl_chunk = Arc::clone(&timeline);
            let wn_chunk = Arc::clone(&written_ns);
            let seg_start = segment.start;
            let seg_end = segment.end;

            let p_end = Arc::clone(&player_arc);
            let is_last = i == last_idx;

            self.engine.speak(
                segment.text,
                move |samples| {
                    let mut wn = wn_chunk.lock().unwrap();
                    let start_ns = *wn;
                    let dur_ns = (samples.len() as u64) * NANOSECONDS / rate;
                    *wn += dur_ns;
                    drop(wn);

                    tl_chunk.lock().unwrap().push(TimelineEntry {
                        start_ns,
                        byte_start: seg_start,
                        byte_end: seg_end,
                        seg_idx: abs_idx,
                    });
                    p_chunk.push(samples, session)
                },
                move || {
                    if is_last {
                        let _ = p_end.end_of_stream(session);
                    }
                },
            );
        }

        self.refresh_subtitle();
    }

    fn restart_from_segment(&mut self, seg_index: usize) {
        if self.player.is_none() {
            return;
        }
        if self.all_segments.is_empty() {
            self.all_segments = segment_text(&self.text);
        }
        if self.all_segments.is_empty() {
            return;
        }
        let target = seg_index.min(self.all_segments.len() - 1);
        self.engine.cancel();
        if let Some(ref p) = self.player {
            p.stop();
        }
        let slice = self.all_segments[target..].to_vec();
        self.start_reading(slice, target);
    }

    fn skip_segment(&mut self, delta: isize) {
        let Some(ref reading) = self.reading else {
            return;
        };
        if self.all_segments.is_empty() {
            return;
        }
        let max_idx = (self.all_segments.len() - 1) as isize;
        let target = (reading.current_segment as isize + delta).clamp(0, max_idx) as usize;
        self.restart_from_segment(target);
    }

    fn pause_reading(&mut self) {
        if let Some(ref p) = self.player {
            p.pause();
        }
        self.refresh_subtitle();
    }

    fn toggle_play_pause(&mut self) {
        match self.player_state() {
            PlayerState::Playing => self.pause_reading(),
            PlayerState::Paused | PlayerState::Idle => self.play_or_resume(),
        }
    }

    fn stop_reading(&mut self) {
        self.engine.cancel();
        if let Some(ref p) = self.player {
            p.stop();
        }
        self.finish_reading();
    }

    fn finish_reading(&mut self) {
        self.reading = None;
        self.refresh_subtitle();
    }

    fn select_voice_by_index(&mut self, idx: usize) {
        if idx >= self.voices.len() {
            return;
        }
        self.selected_voice_idx = idx;
        if self.player_state() != PlayerState::Idle {
            self.stop_reading();
        }
        let voice = self.voices[idx].clone();
        self.config.voice_id = Some(voice.id.clone());
        self.save_config();
        self.switching_voice = true;
        self.subtitle = format!("Cargando {}…", voice.label);
        self.engine.switch_voice(voice.path);
    }

    fn refresh_subtitle(&mut self) {
        if self.installing || self.importing || self.switching_voice {
            return;
        }
        if self.player.is_none() {
            self.subtitle = if self.needs_setup {
                "Instalación pendiente".to_string()
            } else {
                "Voz no disponible".to_string()
            };
            return;
        }
        self.subtitle = match self.player_state() {
            PlayerState::Idle => "Lista".to_string(),
            PlayerState::Playing => format!("Reproduciendo · {:.2}×", self.engine.speed()),
            PlayerState::Paused => "En pausa".to_string(),
        };
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        if self.config.theme == ThemeMode::System
            && self.last_theme_check.elapsed() > Duration::from_secs(2)
        {
            self.last_theme_check = Instant::now();
            self.system_is_dark = match ctx.system_theme() {
                Some(egui::Theme::Dark) => true,
                Some(egui::Theme::Light) => false,
                None => detect_system_dark_mode(),
            };
        }

        if let Some(ref hk) = self.hotkeys {
            if let Some(cmd) = hk.poll() {
                self.handle_external_command(cmd, ctx);
            }
        }

        while let Ok(cmd) = self.ipc_rx.try_recv() {
            self.handle_external_command(cmd, ctx);
        }

        if self.config.auto_read_clipboard
            && self.last_clipboard_check.elapsed() > Duration::from_millis(400)
        {
            self.last_clipboard_check = Instant::now();
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(txt) = cb.get_text() {
                    let trimmed = txt.trim().to_string();
                    if !trimmed.is_empty() && self.last_clipboard_text.as_deref() != Some(&trimmed)
                    {
                        self.last_clipboard_text = Some(trimmed.clone());
                        self.receive_external_text(
                            trimmed,
                            "Portapapeles automático (Ctrl+C)".to_string(),
                            true,
                        );
                    }
                }
            }
        }

        while let Ok(picked) = self.file_pick_rx.try_recv() {
            if let Some(path) = picked {
                self.load_file(path);
            }
        }

        while let Ok(ev) = self.setup_rx.try_recv() {
            match ev {
                SetupEvent::Progress { message, fraction } => {
                    self.install_message = message.clone();
                    self.install_progress = fraction;
                    self.subtitle = message;
                }
                SetupEvent::Done { message, voice_id } => {
                    self.installing = false;
                    self.install_progress = 1.0;
                    self.voices = list_available_voices();
                    self.needs_setup = find_piper_binary().is_none() || self.voices.is_empty();
                    self.show_toast(message, false);
                    if !self.needs_setup && !self.voices.is_empty() {
                        let target_idx = voice_id
                            .as_deref()
                            .and_then(|id| self.voices.iter().position(|v| v.id == id))
                            .unwrap_or_else(|| {
                                self.selected_voice_idx.min(self.voices.len() - 1)
                            });
                        self.select_voice_by_index(target_idx);
                    }
                }
                SetupEvent::Error(err) => {
                    self.installing = false;
                    self.subtitle = "Error en descarga".to_string();
                    self.show_toast(err, true);
                }
            }
        }

        while let Ok(ev) = self.import_rx.try_recv() {
            match ev {
                ImportEvent::Progress(msg) => {
                    self.source_label = msg.clone();
                    self.subtitle = msg;
                }
                ImportEvent::Done { text, source_name } => {
                    self.importing = false;
                    self.text = text;
                    self.update_stats();
                    self.source_label = format!("Fuente: {source_name}");
                    self.show_toast(format!("Cargado: {source_name}"), false);
                    self.refresh_subtitle();
                }
                ImportEvent::Error(err) => {
                    self.importing = false;
                    self.source_label = "No se pudo importar el documento".to_string();
                    self.show_toast(err, true);
                    self.refresh_subtitle();
                }
            }
        }

        while let Ok(ev) = self.engine_rx.try_recv() {
            match ev {
                EngineEvent::VoiceReady { sample_rate, .. } => {
                    self.switching_voice = false;
                    self.sample_rate = sample_rate;
                    self.needs_setup = false;
                    match Player::new(sample_rate, self.player_tx.clone()) {
                        Ok(p) => {
                            p.set_volume(self.config.volume);
                            self.player = Some(Arc::new(p));
                            self.refresh_subtitle();
                            if self.pending_auto_play {
                                self.pending_auto_play = false;
                                self.play_or_resume();
                            }
                        }
                        Err(err) => {
                            self.player = None;
                            self.subtitle = "Audio no disponible".to_string();
                            self.show_toast(err, true);
                        }
                    }
                }
                EngineEvent::VoiceError(err) => {
                    self.switching_voice = false;
                    self.subtitle = "Voz no disponible".to_string();
                    self.show_toast(err, true);
                }
                EngineEvent::SynthesisError(err) => {
                    self.stop_reading();
                    self.show_toast(err, true);
                }
            }
        }

        while let Ok(ev) = self.player_rx.try_recv() {
            match ev {
                PlayerEvent::Finished => self.finish_reading(),
                PlayerEvent::Error(err) => {
                    self.stop_reading();
                    self.show_toast(err, true);
                }
            }
        }

        if let (Some(ref mut reading), Some(ref player)) = (&mut self.reading, &self.player) {
            let pos = player.position_ns();
            let tl = reading.timeline.lock().unwrap();
            let mut idx = reading.timeline_idx;
            let next_start = idx.map(|i| i + 1).unwrap_or(0);
            for (k, entry) in tl.iter().enumerate().skip(next_start) {
                if entry.start_ns <= pos {
                    idx = Some(k);
                } else {
                    break;
                }
            }
            if idx != reading.timeline_idx {
                if let Some(i) = idx {
                    let entry = &tl[i];
                    let new_hl = (entry.byte_start, entry.byte_end);
                    reading.timeline_idx = Some(i);
                    reading.current_segment = entry.seg_idx;
                    if reading.highlighted != Some(new_hl) {
                        reading.highlighted = Some(new_hl);
                        reading.scroll_to_highlight = true;
                    }
                }
            }
            let _ = reading.session;
        }

        if let Some(ref toast) = self.toast {
            if toast.created.elapsed() > Duration::from_secs(4) {
                self.toast = None;
            }
        }
    }

    fn handle_external_command(&mut self, cmd: ExternalCommand, ctx: &egui::Context) {
        match cmd {
            ExternalCommand::ReadText { text, source } => {
                self.receive_external_text(text, source, true);
            }
            ExternalCommand::OpenFile(path) => {
                self.load_file(path);
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            ExternalCommand::Focus => {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
            ExternalCommand::TogglePlayPause => self.toggle_play_pause(),
            ExternalCommand::Stop => self.stop_reading(),
        }
    }

    fn sync_window_modes(&mut self, ctx: &egui::Context) {
        let want_top = self.config.always_on_top || self.config.mini_mode;
        if want_top != self.applied_always_on_top {
            self.applied_always_on_top = want_top;
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if want_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            }));
        }

        if self.config.mini_mode != self.applied_mini_mode {
            self.applied_mini_mode = self.config.mini_mode;
            if self.config.mini_mode {
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(Vec2::new(400.0, 126.0)));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(500.0, 144.0)));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(Vec2::new(660.0, 480.0)));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(1000.0, 710.0)));
            }
        }
    }

    fn palette(&self) -> UiPalette {
        match self.resolved_theme() {
            ResolvedTheme::Dark => UiPalette {
                canvas: Color32::from_rgb(18, 20, 26),
                bar_bg: Color32::from_rgb(24, 27, 35),
                card_bg: Color32::from_rgb(26, 30, 39),
                text: Color32::from_rgb(236, 240, 248),
                muted: Color32::from_rgb(142, 152, 170),
                accent: Color32::from_rgb(76, 141, 255),
                accent_hover: Color32::from_rgb(100, 158, 255),
                accent_active: Color32::from_rgb(56, 118, 232),
                accent_glow: Color32::from_rgba_unmultiplied(76, 141, 255, 58),
                highlight: Color32::from_rgba_unmultiplied(76, 141, 255, 76),
                border: Color32::from_rgb(41, 46, 58),
                track_bg: Color32::from_rgb(46, 52, 66),
                knob_fill: Color32::WHITE,
                pill_bg: Color32::from_rgb(34, 38, 49),
                pill_hover: Color32::from_rgb(44, 50, 64),
                pill_active: Color32::from_rgb(30, 34, 44),
                pill_border: Color32::from_rgb(52, 59, 75),
                pill_border_hover: Color32::from_rgb(78, 88, 112),
                ghost_hover: Color32::from_rgb(38, 43, 56),
                ghost_active: Color32::from_rgb(32, 36, 47),
                danger_hover: Color32::from_rgba_unmultiplied(239, 68, 68, 48),
                danger_fg: Color32::from_rgb(248, 113, 113),
                success: Color32::from_rgb(52, 211, 153),
                shadow: Shadow {
                    offset: [0, 4],
                    blur: 16,
                    spread: 0,
                    color: Color32::from_black_alpha(70),
                },
            },
            ResolvedTheme::Light => UiPalette {
                canvas: Color32::from_rgb(242, 245, 250),
                bar_bg: Color32::WHITE,
                card_bg: Color32::WHITE,
                text: Color32::from_rgb(22, 28, 39),
                muted: Color32::from_rgb(100, 112, 130),
                accent: Color32::from_rgb(37, 99, 235),
                accent_hover: Color32::from_rgb(29, 78, 216),
                accent_active: Color32::from_rgb(30, 64, 175),
                accent_glow: Color32::from_rgba_unmultiplied(37, 99, 235, 48),
                highlight: Color32::from_rgba_unmultiplied(37, 99, 235, 46),
                border: Color32::from_rgb(224, 230, 240),
                track_bg: Color32::from_rgb(221, 228, 238),
                knob_fill: Color32::WHITE,
                pill_bg: Color32::from_rgb(246, 248, 252),
                pill_hover: Color32::from_rgb(235, 240, 248),
                pill_active: Color32::from_rgb(226, 232, 242),
                pill_border: Color32::from_rgb(214, 221, 233),
                pill_border_hover: Color32::from_rgb(176, 189, 210),
                ghost_hover: Color32::from_rgb(237, 241, 248),
                ghost_active: Color32::from_rgb(226, 233, 244),
                danger_hover: Color32::from_rgba_unmultiplied(220, 38, 38, 28),
                danger_fg: Color32::from_rgb(220, 38, 38),
                success: Color32::from_rgb(22, 163, 74),
                shadow: Shadow {
                    offset: [0, 3],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(15, 23, 42, 16),
                },
            },
            ResolvedTheme::Sepia => UiPalette {
                canvas: Color32::from_rgb(237, 229, 213),
                bar_bg: Color32::from_rgb(245, 238, 224),
                card_bg: Color32::from_rgb(250, 244, 232),
                text: Color32::from_rgb(56, 44, 31),
                muted: Color32::from_rgb(124, 105, 84),
                accent: Color32::from_rgb(180, 83, 9),
                accent_hover: Color32::from_rgb(156, 70, 8),
                accent_active: Color32::from_rgb(132, 58, 7),
                accent_glow: Color32::from_rgba_unmultiplied(180, 83, 9, 44),
                highlight: Color32::from_rgba_unmultiplied(217, 119, 6, 56),
                border: Color32::from_rgb(214, 200, 176),
                track_bg: Color32::from_rgb(218, 205, 182),
                knob_fill: Color32::from_rgb(255, 251, 243),
                pill_bg: Color32::from_rgb(238, 229, 211),
                pill_hover: Color32::from_rgb(229, 218, 197),
                pill_active: Color32::from_rgb(220, 208, 185),
                pill_border: Color32::from_rgb(204, 189, 162),
                pill_border_hover: Color32::from_rgb(176, 156, 126),
                ghost_hover: Color32::from_rgb(232, 221, 201),
                ghost_active: Color32::from_rgb(224, 212, 190),
                danger_hover: Color32::from_rgba_unmultiplied(185, 28, 28, 28),
                danger_fg: Color32::from_rgb(185, 28, 28),
                success: Color32::from_rgb(21, 128, 61),
                shadow: Shadow {
                    offset: [0, 3],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(68, 48, 24, 18),
                },
            },
        }
    }

    fn apply_theme(&self, ctx: &egui::Context, pal: &UiPalette) {
        let mut visuals = match self.resolved_theme() {
            ResolvedTheme::Dark => egui::Visuals::dark(),
            ResolvedTheme::Light | ResolvedTheme::Sepia => egui::Visuals::light(),
        };

        visuals.panel_fill = pal.canvas;
        visuals.window_fill = pal.bar_bg;
        visuals.extreme_bg_color = pal.card_bg;
        visuals.faint_bg_color = pal.pill_bg;
        visuals.override_text_color = Some(pal.text);
        visuals.selection.bg_fill = pal.accent;
        visuals.window_corner_radius = CornerRadius::same(14);
        visuals.window_stroke = Stroke::new(1.0_f32, pal.border);
        visuals.window_shadow = pal.shadow;
        visuals.popup_shadow = pal.shadow;

        // Estilizar widgets estándar de egui (ComboBox, checkboxes, menús) para que combinen perfecto
        let r = CornerRadius::same(9);
        visuals.widgets.noninteractive.bg_fill = pal.bar_bg;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text);
        visuals.widgets.noninteractive.corner_radius = r;

        visuals.widgets.inactive.bg_fill = pal.pill_bg;
        visuals.widgets.inactive.weak_bg_fill = pal.pill_bg;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.pill_border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text);
        visuals.widgets.inactive.corner_radius = r;

        visuals.widgets.hovered.bg_fill = pal.pill_hover;
        visuals.widgets.hovered.weak_bg_fill = pal.pill_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.pill_border_hover);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, pal.text);
        visuals.widgets.hovered.corner_radius = r;
        visuals.widgets.hovered.expansion = 0.0;

        visuals.widgets.active.bg_fill = pal.pill_active;
        visuals.widgets.active.weak_bg_fill = pal.pill_active;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.accent);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, pal.text);
        visuals.widgets.active.corner_radius = r;
        visuals.widgets.active.expansion = 0.0;

        visuals.widgets.open.bg_fill = pal.pill_hover;
        visuals.widgets.open.weak_bg_fill = pal.pill_hover;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, pal.accent);
        visuals.widgets.open.corner_radius = r;

        ctx.set_visuals(visuals);
        ctx.style_mut(|style| {
            style.spacing.button_padding = Vec2::new(11.0, 6.0);
            style.spacing.item_spacing = Vec2::new(7.0, 6.0);
            style.spacing.interact_size.y = 30.0;
            style.spacing.combo_height = 260.0;
        });
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let state = self.player_state();
        ctx.input(|i| {
            if i.modifiers.ctrl && i.key_pressed(egui::Key::O) && !self.importing {
                self.open_file_dialog();
            }
            if i.key_pressed(egui::Key::Escape) && state != PlayerState::Idle {
                self.stop_reading();
            }
            if state != PlayerState::Idle {
                if i.key_pressed(egui::Key::Space) {
                    self.toggle_play_pause();
                } else if i.key_pressed(egui::Key::ArrowLeft) {
                    self.skip_segment(-1);
                } else if i.key_pressed(egui::Key::ArrowRight) {
                    self.skip_segment(1);
                }
            }
        });
    }

    fn handle_file_drops(&mut self, ctx: &egui::Context) -> bool {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.into_iter().next() {
            if !self.importing {
                self.load_file(first);
            }
        }
        hovering
    }

    fn draw_top_bar(&mut self, ctx: &egui::Context, pal: &UiPalette) {
        let state = self.player_state();
        let has_text = !self.text.trim().is_empty();
        let player_ready = self.player.is_some();
        let importing = self.importing;
        let installing = self.installing;
        let auto_read = self.config.auto_read_clipboard;
        let subtitle_copy = self.subtitle.clone();

        let mut do_open = false;
        let mut do_paste = false;
        let mut do_read_sel = false;
        let mut do_clean = false;
        let mut do_clear = false;
        let mut do_toggle_auto = false;
        let mut do_show_voices = false;
        let mut do_show_integ = false;
        let mut do_show_design = false;
        let mut do_mini = false;
        let mut do_install_default = false;

        egui::TopBottomPanel::top("header_bar")
            .frame(
                Frame::default()
                    .fill(pal.bar_bg)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| {
                // Fila 1: Identidad + píldora de estado | Selector de voz + controles pro
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            ui.label(
                                RichText::new("ReaderFast")
                                    .color(pal.text)
                                    .strong()
                                    .size(16.0),
                            );

                            // Píldora de estado elegante
                            let dot_color = match state {
                                PlayerState::Playing => pal.accent,
                                PlayerState::Paused => Color32::from_rgb(245, 158, 11),
                                PlayerState::Idle => {
                                    if player_ready {
                                        pal.success
                                    } else {
                                        pal.muted
                                    }
                                }
                            };
                            Frame::default()
                                .fill(pal.pill_bg)
                                .stroke(Stroke::new(1.0_f32, pal.pill_border))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(9, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (dot_r, _) = ui.allocate_exact_size(
                                            Vec2::splat(7.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(dot_r.center(), 3.5, dot_color);
                                        ui.label(
                                            RichText::new(&subtitle_copy)
                                                .color(pal.muted)
                                                .size(11.5),
                                        );
                                    });
                                });
                        });
                    },
                    |ui| {
                        // Nota: el lado derecho de egui::Sides fluye de derecha a izquierda,
                        // así que el orden visual final (izq -> der) será:
                        // [Selector Voz] [Voces] [Mini] [Diseño]
                        ui.spacing_mut().item_spacing.x = 7.0;

                        if pill_button(
                            ui,
                            Some(IconKind::Theme),
                            "Diseño",
                            30.0,
                            if self.show_design_window {
                                pal.active_toggle()
                            } else {
                                pal.secondary_pill()
                            },
                            true,
                            "Tema (Sistema / Claro / Oscuro / Sepia) y tamaño de letra",
                        )
                        .clicked()
                        {
                            do_show_design = true;
                        }

                        if pill_button(
                            ui,
                            Some(IconKind::MiniMode),
                            "Mini",
                            30.0,
                            pal.secondary_pill(),
                            true,
                            "Cambiar a Mini reproductor flotante siempre visible",
                        )
                        .clicked()
                        {
                            do_mini = true;
                        }

                        if pill_button(
                            ui,
                            Some(IconKind::Voices),
                            "Voces",
                            30.0,
                            pal.secondary_pill(),
                            true,
                            "Explorar y descargar 13 voces neuronales",
                        )
                        .clicked()
                        {
                            do_show_voices = true;
                        }

                        if !self.voices.is_empty() {
                            let current_label = self
                                .voices
                                .get(self.selected_voice_idx)
                                .map(|v| v.label.as_str())
                                .unwrap_or("Voz");
                            let prev_idx = self.selected_voice_idx;
                            egui::ComboBox::from_id_salt("voice_selector")
                                .selected_text(RichText::new(current_label).size(12.5))
                                .width(220.0)
                                .show_ui(ui, |ui| {
                                    for (i, voice) in self.voices.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut self.selected_voice_idx,
                                            i,
                                            &voice.label,
                                        );
                                    }
                                });
                            if self.selected_voice_idx != prev_idx {
                                self.select_voice_by_index(self.selected_voice_idx);
                            }
                        } else if pill_button(
                            ui,
                            Some(IconKind::Voices),
                            "Instalar voz",
                            30.0,
                            pal.primary_btn(),
                            !installing,
                            "Descargar motor Piper y voz en español",
                        )
                        .clicked()
                        {
                            do_install_default = true;
                        }
                    },
                );

                ui.add_space(8.0);

                // Fila 2: Barra de acciones estilizada con iconos vectoriales limpios
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;

                            if pill_button(
                                ui,
                                Some(IconKind::FolderOpen),
                                "Abrir PDF / Foto",
                                30.0,
                                pal.secondary_pill(),
                                !importing,
                                "Abrir PDF, foto (OCR) o documento de texto (Ctrl+O)",
                            )
                            .clicked()
                            {
                                do_open = true;
                            }

                            if pill_button(
                                ui,
                                Some(IconKind::Clipboard),
                                "Pegar",
                                30.0,
                                pal.ghost_btn(),
                                !importing,
                                "Pegar imagen del portapapeles (OCR) o texto limpio",
                            )
                            .clicked()
                            {
                                do_paste = true;
                            }

                            if pill_button(
                                ui,
                                Some(IconKind::Selection),
                                "Leer selección",
                                30.0,
                                pal.ghost_btn(),
                                !importing && player_ready,
                                "Lee el texto seleccionado o copiado al instante (atajo global: Ctrl+Alt+R)",
                            )
                            .clicked()
                            {
                                do_read_sel = true;
                            }

                            if pill_button(
                                ui,
                                Some(IconKind::Sparkles),
                                "Limpiar",
                                30.0,
                                pal.ghost_btn(),
                                has_text && state == PlayerState::Idle && !importing,
                                "Limpiar saltos y guiones de PDF/OCR",
                            )
                            .clicked()
                            {
                                do_clean = true;
                            }

                            if pill_button(
                                ui,
                                Some(IconKind::Trash),
                                "Vaciar",
                                30.0,
                                pal.ghost_btn(),
                                has_text && !importing,
                                "Vaciar el área de lectura",
                            )
                            .clicked()
                            {
                                do_clear = true;
                            }
                        });
                    },
                    |ui| {
                        // Orden derecha -> izquierda: Integración en el extremo derecho, Auto-leer a su izquierda
                        ui.spacing_mut().item_spacing.x = 6.0;

                        if pill_button(
                            ui,
                            Some(IconKind::Plug),
                            "Integración",
                            30.0,
                            pal.ghost_btn(),
                            true,
                            "Atajos globales, clic derecho en archivos y extensión de navegador",
                        )
                        .clicked()
                        {
                            do_show_integ = true;
                        }

                        if pill_button(
                            ui,
                            Some(IconKind::AutoCopy),
                            if auto_read {
                                "Auto-leer Ctrl+C · ON"
                            } else {
                                "Auto-leer Ctrl+C"
                            },
                            30.0,
                            if auto_read {
                                pal.active_toggle()
                            } else {
                                pal.secondary_pill()
                            },
                            true,
                            "Al activarlo, cualquier texto que copies con Ctrl+C en otra app se leerá al instante",
                        )
                        .clicked()
                        {
                            do_toggle_auto = true;
                        }
                    },
                );
            });

        if do_install_default {
            self.start_setup(Some(DEFAULT_VOICE_ID.to_string()));
        }
        if do_show_voices {
            self.show_voices_window = !self.show_voices_window;
        }
        if do_show_design {
            self.show_design_window = !self.show_design_window;
        }
        if do_show_integ {
            self.show_integration_window = !self.show_integration_window;
        }
        if do_mini {
            self.config.mini_mode = true;
            self.save_config();
        }
        if do_open {
            self.open_file_dialog();
        }
        if do_paste {
            self.smart_paste();
        }
        if do_read_sel {
            self.read_current_selection_now();
        }
        if do_clean {
            self.clean_current_text();
        }
        if do_clear {
            self.clear_text();
        }
        if do_toggle_auto {
            self.config.auto_read_clipboard = !self.config.auto_read_clipboard;
            if self.config.auto_read_clipboard {
                self.last_clipboard_text = arboard::Clipboard::new()
                    .ok()
                    .and_then(|mut cb| cb.get_text().ok())
                    .map(|s| s.trim().to_string());
                self.show_toast(
                    "Auto-leer activado: copia texto (Ctrl+C) en cualquier app",
                    false,
                );
            }
            self.save_config();
        }
    }

    fn draw_bottom_player_bar(&mut self, ctx: &egui::Context, pal: &UiPalette) {
        egui::TopBottomPanel::bottom("player_bar")
            .frame(
                Frame::default()
                    .fill(pal.bar_bg)
                    .inner_margin(Margin::symmetric(20, 12))
                    .stroke(Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| {
                self.draw_player_contents(ui, pal, false);
            });
    }

    fn draw_player_contents(&mut self, ui: &mut egui::Ui, pal: &UiPalette, compact: bool) {
        let (fraction, left_lbl, right_lbl, seekable) = if let Some(ref reading) = self.reading {
            let total = reading.segments.len().max(1);
            let cur = (reading.current_segment + 1).min(total);
            let frac = (cur as f32 / total as f32).clamp(0.0, 1.0);
            (
                frac,
                format!("Frase {cur} de {total}"),
                format!("{}%", (frac * 100.0).round() as u32),
                true,
            )
        } else if self.installing {
            (
                self.install_progress,
                self.install_message.clone(),
                format!("{}%", (self.install_progress * 100.0).round() as u32),
                false,
            )
        } else if self.stats.words > 0 {
            (
                0.0,
                "Listo para leer".to_string(),
                self.stats.eta_label.clone(),
                false,
            )
        } else {
            (0.0, "Sin texto".to_string(), String::new(), false)
        };

        if let Some(clicked_frac) = studio_progress_bar(
            ui,
            fraction,
            &left_lbl,
            &right_lbl,
            pal.accent,
            pal.track_bg,
            pal.muted,
            seekable,
        ) {
            if !self.all_segments.is_empty() {
                let target = ((clicked_frac * self.all_segments.len() as f32).floor() as usize)
                    .min(self.all_segments.len() - 1);
                self.restart_from_segment(target);
            }
        }

        ui.add_space(if compact { 6.0 } else { 10.0 });

        let state = self.player_state();
        let has_text = !self.text.trim().is_empty();
        let ready = self.player.is_some()
            && !self.importing
            && !self.switching_voice
            && !self.installing;

        let avail_w = ui.available_width();
        let stacked = avail_w < 460.0;

        if stacked {
            ui.vertical_centered(|ui| {
                self.draw_transport_group(ui, pal, state, ready, has_text, compact);
            });
            ui.add_space(6.0);
            let (row_rect, _) =
                ui.allocate_exact_size(Vec2::new(avail_w, 30.0), egui::Sense::hover());
            let left_r = Rect::from_min_size(row_rect.min, Vec2::new(115.0, 30.0));
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(left_r)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| self.draw_speed_control(ui, state),
            );
            let right_r = Rect::from_min_size(
                egui::Pos2::new(
                    (row_rect.right() - 175.0).max(left_r.right() + 6.0),
                    row_rect.top(),
                ),
                Vec2::new(175.0, 30.0),
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(right_r)
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| self.draw_volume_control(ui, pal),
            );
        } else {
            let row_h = if compact { 38.0 } else { 46.0 };
            let (full_rect, _) =
                ui.allocate_exact_size(Vec2::new(avail_w, row_h), egui::Sense::hover());

            // Izquierda: Velocidad
            let left_rect = Rect::from_min_size(full_rect.min, Vec2::new(125.0, row_h));
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| self.draw_speed_control(ui, state),
            );

            // Centro: Controles circulares Studio Pro perfectamente centrados
            let transport_w = 210.0;
            let center_x = full_rect.center().x - transport_w * 0.5;
            let center_rect = Rect::from_min_size(
                egui::Pos2::new(center_x.max(left_rect.right() + 8.0), full_rect.top()),
                Vec2::new(transport_w, row_h),
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(center_rect)
                    .layout(Layout::centered_and_justified(
                        egui::Direction::LeftToRight,
                    )),
                |ui| self.draw_transport_group(ui, pal, state, ready, has_text, compact),
            );

            // Derecha: Volumen con ondas curvas y slider moderno
            let right_w = 178.0;
            let right_rect = Rect::from_min_size(
                egui::Pos2::new(
                    (full_rect.right() - right_w).max(center_rect.right() + 8.0),
                    full_rect.top(),
                ),
                Vec2::new(right_w, row_h),
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| self.draw_volume_control(ui, pal),
            );
        }
    }

    fn draw_speed_control(&mut self, ui: &mut egui::Ui, state: PlayerState) {
        let prev = self.config.speed_idx;
        egui::ComboBox::from_id_salt("speed_selector")
            .selected_text(RichText::new(SPEED_PRESETS[self.config.speed_idx].0).size(12.5))
            .width(74.0)
            .show_ui(ui, |ui| {
                for (i, (label, _)) in SPEED_PRESETS.iter().enumerate() {
                    ui.selectable_value(&mut self.config.speed_idx, i, *label);
                }
            });
        if self.config.speed_idx != prev {
            let speed = SPEED_PRESETS[self.config.speed_idx].1;
            self.engine.set_speed(speed);
            self.update_stats();
            self.save_config();
            if self.reading.is_some() && state == PlayerState::Playing {
                let cur = self.reading.as_ref().unwrap().current_segment;
                self.restart_from_segment(cur);
            }
        }
    }

    fn draw_transport_group(
        &mut self,
        ui: &mut egui::Ui,
        pal: &UiPalette,
        state: PlayerState,
        ready: bool,
        has_text: bool,
        compact: bool,
    ) {
        let main_d = if compact { 36.0 } else { 44.0 };
        let side_d = if compact { 30.0 } else { 34.0 };

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;

            if circle_icon_button(
                ui,
                IconKind::Prev,
                side_d,
                pal.ghost_btn(),
                state != PlayerState::Idle && self.reading.is_some(),
                "Frase anterior (←)",
            )
            .clicked()
            {
                self.skip_segment(-1);
            }

            let is_playing = state == PlayerState::Playing;
            let primary_icon = if is_playing {
                IconKind::Pause
            } else {
                IconKind::Play
            };
            let primary_tip = if is_playing {
                "Pausar (Espacio)"
            } else if state == PlayerState::Paused {
                "Reanudar (Espacio)"
            } else {
                "Reproducir"
            };
            let can_primary = is_playing || (ready && has_text);

            if circle_icon_button(
                ui,
                primary_icon,
                main_d,
                pal.primary_btn(),
                can_primary,
                primary_tip,
            )
            .clicked()
            {
                if is_playing {
                    self.pause_reading();
                } else {
                    self.play_or_resume();
                }
            }

            if circle_icon_button(
                ui,
                IconKind::Stop,
                side_d,
                pal.stop_btn(),
                state != PlayerState::Idle,
                "Detener (Esc)",
            )
            .clicked()
            {
                self.stop_reading();
            }

            if circle_icon_button(
                ui,
                IconKind::Next,
                side_d,
                pal.ghost_btn(),
                state != PlayerState::Idle && self.reading.is_some(),
                "Frase siguiente (→)",
            )
            .clicked()
            {
                self.skip_segment(1);
            }
        });
    }

    fn draw_volume_control(&mut self, ui: &mut egui::Ui, pal: &UiPalette) {
        ui.spacing_mut().item_spacing.x = 7.0;
        let vol_pct = (self.config.volume * 100.0).round() as i32;
        ui.label(
            RichText::new(format!("{vol_pct:>3}%"))
                .color(pal.muted)
                .size(11.5)
                .monospace(),
        );

        if studio_volume_slider(
            ui,
            &mut self.config.volume,
            92.0,
            pal.accent,
            pal.track_bg,
            pal.knob_fill,
        ) {
            if self.config.volume > 0.05 {
                self.last_volume_nonzero = self.config.volume;
            }
            if let Some(ref p) = self.player {
                p.set_volume(self.config.volume);
            }
            self.save_config();
        }

        let vol_icon = if self.config.volume <= 0.01 {
            IconKind::VolumeMuted
        } else if self.config.volume < 0.5 {
            IconKind::VolumeLow
        } else {
            IconKind::VolumeHigh
        };
        if circle_icon_button(
            ui,
            vol_icon,
            28.0,
            pal.ghost_btn(),
            true,
            "Silenciar / Restaurar volumen",
        )
        .clicked()
        {
            if self.config.volume > 0.01 {
                self.last_volume_nonzero = self.config.volume;
                self.config.volume = 0.0;
            } else {
                self.config.volume = self.last_volume_nonzero.max(0.5);
            }
            if let Some(ref p) = self.player {
                p.set_volume(self.config.volume);
            }
            self.save_config();
        }
    }

    fn draw_mini_player_window(&mut self, ctx: &egui::Context, pal: &UiPalette) {
        let preview = self
            .reading
            .as_ref()
            .and_then(|r| {
                r.highlighted
                    .and_then(|(a, b)| self.text.get(a..b))
                    .or_else(|| r.segments.get(r.current_segment).map(|s| s.text.as_str()))
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Mini ReaderFast · Ctrl+Alt+R lee selección".to_string());

        let auto_read = self.config.auto_read_clipboard;
        let mut do_toggle_auto = false;
        let mut do_expand = false;

        egui::CentralPanel::default()
            .frame(
                Frame::default()
                    .fill(pal.bar_bg)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ctx, |ui| {
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&preview).color(pal.text).size(12.5).strong(),
                            )
                            .truncate(),
                        );
                    },
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if pill_button(
                                ui,
                                Some(IconKind::AutoCopy),
                                "Ctrl+C",
                                26.0,
                                if auto_read {
                                    pal.active_toggle()
                                } else {
                                    pal.secondary_pill()
                                },
                                true,
                                "Auto-leer al copiar (Ctrl+C) en cualquier app",
                            )
                            .clicked()
                            {
                                do_toggle_auto = true;
                            }

                            if circle_icon_button(
                                ui,
                                IconKind::ExpandMode,
                                26.0,
                                pal.secondary_pill(),
                                true,
                                "Volver a la vista completa",
                            )
                            .clicked()
                            {
                                do_expand = true;
                            }
                        });
                    },
                );

                ui.add_space(6.0);
                self.draw_player_contents(ui, pal, true);
            });

        if do_toggle_auto {
            self.config.auto_read_clipboard = !self.config.auto_read_clipboard;
            self.save_config();
        }
        if do_expand {
            self.config.mini_mode = false;
            self.save_config();
        }
    }

    fn draw_center_reader(&mut self, ctx: &egui::Context, pal: &UiPalette, file_hovering: bool) {
        let is_reading = self.reading.is_some();

        egui::CentralPanel::default()
            .frame(
                Frame::default()
                    .fill(pal.canvas)
                    .inner_margin(Margin {
                        left: 18,
                        right: 18,
                        top: 14,
                        bottom: 8,
                    }),
            )
            .show(ctx, |ui| {
                if self.needs_setup && !self.installing {
                    let mut do_setup = false;
                    Frame::default()
                        .fill(pal.accent.gamma_multiply(0.14))
                        .stroke(Stroke::new(1.0_f32, pal.accent))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            egui::Sides::new().show(
                                ui,
                                |ui| {
                                    ui.label(
                                        "Falta el motor Piper o una voz instalada para leer en voz alta.",
                                    );
                                },
                                |ui| {
                                    if pill_button(
                                        ui,
                                        Some(IconKind::Voices),
                                        "Instalar voz en español",
                                        30.0,
                                        pal.primary_btn(),
                                        true,
                                        "",
                                    )
                                    .clicked()
                                    {
                                        do_setup = true;
                                    }
                                },
                            );
                        });
                    if do_setup {
                        self.start_setup(Some(DEFAULT_VOICE_ID.to_string()));
                    }
                    ui.add_space(10.0);
                }

                let avail_height = (ui.available_height() - 84.0).max(150.0);
                let stroke = if file_hovering {
                    Stroke::new(2.0_f32, pal.accent)
                } else {
                    Stroke::new(1.0_f32, pal.border)
                };

                Frame::default()
                    .fill(pal.card_bg)
                    .stroke(stroke)
                    .shadow(pal.shadow)
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::symmetric(26, 22))
                    .show(ui, |ui| {
                        ui.set_min_height(avail_height);
                        ui.set_max_height(avail_height);

                        if is_reading {
                            self.draw_highlighted_reader(ui, pal.text, pal.highlight);
                        } else {
                            ScrollArea::vertical()
                                .id_salt("editor_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let edit = TextEdit::multiline(&mut self.text)
                                        .font(FontId::proportional(self.config.font_pt))
                                        .text_color(pal.text)
                                        .frame(false)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(18)
                                        .hint_text(
                                            "Escribe o pega tu texto aquí, arrastra un PDF o foto, o pulsa Ctrl+Alt+R en cualquier aplicación…",
                                        );
                                    if ui.add(edit).changed() {
                                        self.update_stats();
                                    }
                                });
                        }
                    });

                ui.add_space(6.0);

                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            if self.importing || self.installing || self.switching_voice {
                                ui.spinner();
                            }
                            ui.label(
                                RichText::new(&self.source_label)
                                    .color(pal.muted)
                                    .size(12.0),
                            );
                        });
                    },
                    |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} palabras · {} frases · {}",
                                self.stats.words, self.stats.sentences, self.stats.eta_label
                            ))
                            .color(pal.muted)
                            .size(12.0),
                        );
                    },
                );
            });
    }

    fn draw_highlighted_reader(&mut self, ui: &mut egui::Ui, text_color: Color32, hl_bg: Color32) {
        let Some(ref mut reading) = self.reading else {
            return;
        };
        let font = FontId::proportional(self.config.font_pt);
        let hl = reading.highlighted;
        let should_scroll = reading.scroll_to_highlight;
        let segments_snapshot = reading.segments.clone();
        let mut clicked_seg: Option<usize> = None;

        ScrollArea::vertical()
            .id_salt("reader_active_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;
                for (idx, seg) in segments_snapshot.iter().enumerate() {
                    let is_current = hl == Some((seg.start, seg.end));
                    let mut job = egui::text::LayoutJob::default();
                    let fmt = TextFormat {
                        font_id: font.clone(),
                        color: text_color,
                        background: if is_current {
                            hl_bg
                        } else {
                            Color32::TRANSPARENT
                        },
                        ..Default::default()
                    };
                    let display_slice = self.text.get(seg.start..seg.end).unwrap_or(seg.text.trim());
                    job.append(display_slice, 0.0, fmt);

                    let resp = ui
                        .add(egui::Label::new(job).wrap().sense(egui::Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if is_current && should_scroll {
                        resp.scroll_to_me(Some(Align::Center));
                    }
                    if resp.clicked() {
                        clicked_seg = Some(idx);
                    }
                }
            });

        if let Some(ref mut reading) = self.reading {
            reading.scroll_to_highlight = false;
        }
        if let Some(seg_idx) = clicked_seg {
            self.restart_from_segment(seg_idx);
        }
    }

    fn draw_design_window(&mut self, ctx: &egui::Context, pal: &UiPalette) {
        if !self.show_design_window {
            return;
        }
        let mut open = self.show_design_window;
        egui::Window::new("Diseño y apariencia")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(340.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("Tema de lectura").strong().size(13.0));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for (mode, label) in [
                        (ThemeMode::System, "Sistema"),
                        (ThemeMode::Light, "Claro"),
                        (ThemeMode::Dark, "Oscuro"),
                        (ThemeMode::Sepia, "Sepia"),
                    ] {
                        let style = if self.config.theme == mode {
                            pal.active_toggle()
                        } else {
                            pal.secondary_pill()
                        };
                        if pill_button(ui, None, label, 30.0, style, true, "").clicked() {
                            self.config.theme = mode;
                            if mode == ThemeMode::System {
                                self.system_is_dark = detect_system_dark_mode();
                            }
                            self.save_config();
                        }
                    }
                });

                ui.add_space(12.0);
                ui.label(RichText::new("Tamaño de letra").strong().size(13.0));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if pill_button(ui, None, "A−", 30.0, pal.secondary_pill(), true, "").clicked() {
                        self.config.font_pt = (self.config.font_pt - 1.5).clamp(11.0, 28.0);
                        self.save_config();
                    }
                    if pill_button(ui, None, "Normal", 30.0, pal.secondary_pill(), true, "")
                        .clicked()
                    {
                        self.config.font_pt = 16.0;
                        self.save_config();
                    }
                    if pill_button(ui, None, "A+", 30.0, pal.secondary_pill(), true, "").clicked() {
                        self.config.font_pt = (self.config.font_pt + 1.5).clamp(11.0, 28.0);
                        self.save_config();
                    }
                    ui.label(
                        RichText::new(format!("{} pt", self.config.font_pt.round()))
                            .color(pal.muted),
                    );
                });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut self.config.always_on_top,
                        "Mantener ventana siempre encima",
                    )
                    .changed()
                {
                    self.save_config();
                }
            });
        self.show_design_window = open;
    }

    fn draw_voices_window(&mut self, ctx: &egui::Context, pal: &UiPalette) {
        if !self.show_voices_window {
            return;
        }
        let mut open = self.show_voices_window;
        let mut action_download: Option<String> = None;
        let mut action_use: Option<usize> = None;
        let mut action_delete: Option<String> = None;

        egui::Window::new("Catálogo de voces neuronales (13 voces)")
            .open(&mut open)
            .resizable(true)
            .collapsible(false)
            .default_width(540.0)
            .default_height(440.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Voces locales de alta naturalidad (100% sin conexión tras descargarlas):")
                        .color(pal.muted),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    for (grp, lbl) in [
                        (VoiceLangGroup::Spanish, "Español (6)"),
                        (VoiceLangGroup::English, "Inglés (5)"),
                        (VoiceLangGroup::Other, "Portugués / Francés (2)"),
                    ] {
                        let style = if self.voice_tab == grp {
                            pal.active_toggle()
                        } else {
                            pal.secondary_pill()
                        };
                        if pill_button(ui, None, lbl, 28.0, style, true, "").clicked() {
                            self.voice_tab = grp;
                        }
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                ScrollArea::vertical().max_height(290.0).show(ui, |ui| {
                    for entry in VOICE_CATALOG.iter().filter(|v| v.group == self.voice_tab) {
                        let installed_idx = self.voices.iter().position(|v| v.id == entry.id);
                        let is_active = installed_idx == Some(self.selected_voice_idx);

                        Frame::default()
                            .fill(pal.card_bg)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                egui::Sides::new().show(
                                    ui,
                                    |ui| {
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(entry.label).strong().size(13.5));
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} · {} · Calidad {}",
                                                    entry.region, entry.gender, entry.quality
                                                ))
                                                .color(pal.muted)
                                                .size(11.5),
                                            );
                                        });
                                    },
                                    |ui| {
                                        ui.horizontal(|ui| {
                                            if let Some(idx) = installed_idx {
                                                if is_active {
                                                    ui.label(
                                                        RichText::new("● Activa")
                                                            .color(pal.success)
                                                            .strong(),
                                                    );
                                                } else if pill_button(
                                                    ui,
                                                    None,
                                                    "Usar",
                                                    28.0,
                                                    pal.primary_btn(),
                                                    true,
                                                    "",
                                                )
                                                .clicked()
                                                {
                                                    action_use = Some(idx);
                                                }
                                                if self.voices.len() > 1
                                                    && pill_button(
                                                        ui,
                                                        Some(IconKind::Trash),
                                                        "",
                                                        28.0,
                                                        pal.stop_btn(),
                                                        !self.installing,
                                                        "Eliminar voz descargada",
                                                    )
                                                    .clicked()
                                                {
                                                    action_delete = Some(entry.id.to_string());
                                                }
                                            } else if pill_button(
                                                ui,
                                                None,
                                                "Descargar",
                                                28.0,
                                                pal.secondary_pill(),
                                                !self.installing,
                                                "",
                                            )
                                            .clicked()
                                            {
                                                action_download = Some(entry.id.to_string());
                                            }
                                        });
                                    },
                                );
                            });
                        ui.add_space(5.0);
                    }
                });

                if self.installing {
                    ui.add_space(6.0);
                    studio_progress_bar(
                        ui,
                        self.install_progress,
                        &self.install_message,
                        &format!("{}%", (self.install_progress * 100.0).round() as u32),
                        pal.accent,
                        pal.track_bg,
                        pal.muted,
                        false,
                    );
                }
            });

        self.show_voices_window = open;
        if let Some(vid) = action_download {
            self.start_setup(Some(vid));
        }
        if let Some(idx) = action_use {
            self.select_voice_by_index(idx);
        }
        if let Some(vid) = action_delete {
            match delete_installed_voice(&vid) {
                Ok(()) => {
                    self.voices = list_available_voices();
                    self.selected_voice_idx =
                        self.selected_voice_idx.min(self.voices.len().saturating_sub(1));
                    self.show_toast("Voz eliminada", false);
                }
                Err(err) => self.show_toast(err, true),
            }
        }
    }

    fn draw_integration_window(&mut self, ctx: &egui::Context, pal: &UiPalette) {
        if !self.show_integration_window {
            return;
        }
        let mut open = self.show_integration_window;
        egui::Window::new("Leer desde cualquier documento o app")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(510.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("1. Atajo global en cualquier programa (Windows y Linux)")
                        .strong(),
                );
                ui.label(
                    RichText::new(
                        "Selecciona texto en Word, PDF, navegador, VS Code o cualquier app y pulsa:",
                    )
                    .color(pal.muted),
                );
                ui.label(
                    RichText::new("  • Ctrl + Alt + R  →  Leer el texto seleccionado").monospace(),
                );
                ui.label(
                    RichText::new("  • Ctrl + Alt + S  →  Pausar / Reanudar lectura").monospace(),
                );

                ui.add_space(10.0);
                ui.label(RichText::new("2. Modo Auto-leer al copiar (Ctrl+C)").strong());
                ui.label(
                    RichText::new(
                        "Activa «Auto-leer Ctrl+C» arriba: cualquier texto que copies en otra app se lee al instante.",
                    )
                    .color(pal.muted),
                );

                ui.add_space(10.0);
                ui.label(
                    RichText::new("3. Clic derecho en navegadores (Vivaldi / Chrome / Edge)")
                        .strong(),
                );
                ui.label(
                    RichText::new(
                        "Carga la carpeta «browser-extension» en chrome://extensions (Modo desarrollador → Cargar descomprimida) para tener «Leer con ReaderFast» en el clic derecho web.",
                    )
                    .color(pal.muted),
                );

                ui.add_space(10.0);
                ui.label(RichText::new("4. Clic derecho en archivos (PDF, fotos, TXT)").strong());
                ui.label(
                    RichText::new(
                        "Los instaladores de Windows y Linux añaden «Leer con ReaderFast» al clic derecho en archivos.",
                    )
                    .color(pal.muted),
                );
            });
        self.show_integration_window = open;
    }

    fn draw_toast(&self, ctx: &egui::Context, pal: &UiPalette) {
        let Some(ref toast) = self.toast else {
            return;
        };
        let bg = if toast.is_error {
            Color32::from_rgb(200, 46, 46)
        } else {
            Color32::from_rgb(26, 32, 44)
        };
        egui::Area::new(egui::Id::new("toast_overlay"))
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -112.0))
            .interactable(false)
            .show(ctx, |ui| {
                Frame::default()
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .shadow(pal.shadow)
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(&toast.message)
                                .color(Color32::WHITE)
                                .size(12.5),
                        );
                    });
            });
    }
}

impl eframe::App for ReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events(ctx);
        self.sync_window_modes(ctx);
        let pal = self.palette();
        self.apply_theme(ctx, &pal);
        self.handle_shortcuts(ctx);
        let file_hovering = self.handle_file_drops(ctx);

        if self.config.mini_mode {
            self.draw_mini_player_window(ctx, &pal);
        } else {
            self.draw_top_bar(ctx, &pal);
            self.draw_bottom_player_bar(ctx, &pal);
            self.draw_center_reader(ctx, &pal, file_hovering);
        }
        self.draw_design_window(ctx, &pal);
        self.draw_voices_window(ctx, &pal);
        self.draw_integration_window(ctx, &pal);
        self.draw_toast(ctx, &pal);

        let poll_ms = if self.reading.is_some()
            || self.importing
            || self.installing
            || self.switching_voice
            || self.toast.is_some()
        {
            50
        } else {
            150
        };
        ctx.request_repaint_after(Duration::from_millis(poll_ms));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_config();
        self.engine.cancel();
        if let Some(ref p) = self.player {
            p.stop();
        }
        self.engine.close();
    }
}
