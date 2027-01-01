//! Interfaz gráfica profesional multiplataforma (Windows y Linux) en Rust con egui/eframe.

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
use crate::icons::{icon_button, pro_progress_bar, VectorIcon};
use crate::integration::{
    capture_selected_text, spawn_ipc_server, ExternalCommand, HotkeyBridge,
};
use crate::player::{Player, PlayerEvent, PlayerState, NANOSECONDS};
use crate::segmenter::{compute_text_stats, segment_text, Segment, TextStats};
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, ScrollArea,
    Stroke, TextEdit, TextFormat, Vec2, ViewportCommand, WindowLevel,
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

        spawn_ipc_server(ipc_tx);
        let hotkeys = HotkeyBridge::try_register();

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
            source_label: "Arrastra aquí un PDF, foto o texto · Atajo global: Ctrl+Alt+R"
                .to_string(),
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
        self.source_label =
            "Arrastra aquí un PDF, foto o texto · Atajo global: Ctrl+Alt+R".to_string();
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
        // 0. Detección periódica del tema del sistema (claro/oscuro en Windows y Linux)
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

        // 1. Atajos globales del sistema (Ctrl+Alt+R / Ctrl+Alt+S)
        if let Some(ref hk) = self.hotkeys {
            if let Some(cmd) = hk.poll() {
                self.handle_external_command(cmd, ctx);
            }
        }

        // 2. Comandos desde IPC local (extensión de navegador, clic derecho, CLI)
        while let Ok(cmd) = self.ipc_rx.try_recv() {
            self.handle_external_command(cmd, ctx);
        }

        // 3. Modo "Auto-leer al copiar" (Ctrl+C en cualquier app)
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

        // 4. Diálogo de archivos
        while let Ok(picked) = self.file_pick_rx.try_recv() {
            if let Some(path) = picked {
                self.load_file(path);
            }
        }

        // 5. Instalación de Piper / descarga de voces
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

        // 6. Importador PDF / OCR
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

        // 7. Motor Piper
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

        // 8. Reproductor de audio
        while let Ok(ev) = self.player_rx.try_recv() {
            match ev {
                PlayerEvent::Finished => self.finish_reading(),
                PlayerEvent::Error(err) => {
                    self.stop_reading();
                    self.show_toast(err, true);
                }
            }
        }

        // 9. Sincronización por muestra del resaltado de frases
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

        // 10. Expiración automática del toast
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
            ExternalCommand::TogglePlayPause => {
                self.toggle_play_pause();
            }
            ExternalCommand::Stop => {
                self.stop_reading();
            }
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
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(Vec2::new(380.0, 118.0)));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(490.0, 136.0)));
            } else {
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(Vec2::new(620.0, 460.0)));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(980.0, 700.0)));
            }
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        let mut visuals = match self.resolved_theme() {
            ResolvedTheme::Light => {
                let mut v = egui::Visuals::light();
                v.panel_fill = Color32::from_rgb(245, 247, 250);
                v.extreme_bg_color = Color32::WHITE;
                v.faint_bg_color = Color32::from_rgb(236, 240, 246);
                v.selection.bg_fill = Color32::from_rgb(41, 118, 224);
                v
            }
            ResolvedTheme::Dark => {
                let mut v = egui::Visuals::dark();
                v.panel_fill = Color32::from_rgb(26, 29, 36);
                v.extreme_bg_color = Color32::from_rgb(19, 21, 27);
                v.faint_bg_color = Color32::from_rgb(35, 39, 48);
                v.window_fill = Color32::from_rgb(30, 34, 42);
                v.selection.bg_fill = Color32::from_rgb(56, 139, 253);
                v
            }
            ResolvedTheme::Sepia => {
                let mut v = egui::Visuals::light();
                v.panel_fill = Color32::from_rgb(237, 228, 211);
                v.extreme_bg_color = Color32::from_rgb(247, 240, 227);
                v.faint_bg_color = Color32::from_rgb(228, 217, 198);
                v.override_text_color = Some(Color32::from_rgb(56, 44, 31));
                v.selection.bg_fill = Color32::from_rgb(176, 118, 52);
                v
            }
        };
        visuals.window_corner_radius = CornerRadius::same(12);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(8);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(8);
        visuals.widgets.active.corner_radius = CornerRadius::same(8);
        ctx.set_visuals(visuals);
    }

    fn palette(&self) -> UiPalette {
        match self.resolved_theme() {
            ResolvedTheme::Light => UiPalette {
                accent: Color32::from_rgb(41, 118, 224),
                card_bg: Color32::WHITE,
                text: Color32::from_rgb(28, 33, 42),
                muted: Color32::from_rgb(106, 115, 129),
                highlight: Color32::from_rgba_unmultiplied(41, 118, 224, 62),
                border: Color32::from_rgb(220, 225, 234),
                btn_bg: Color32::from_rgb(232, 237, 244),
                btn_fg: Color32::from_rgb(38, 45, 56),
                track_bg: Color32::from_rgb(224, 230, 239),
            },
            ResolvedTheme::Dark => UiPalette {
                accent: Color32::from_rgb(56, 139, 253),
                card_bg: Color32::from_rgb(20, 22, 28),
                text: Color32::from_rgb(234, 238, 245),
                muted: Color32::from_rgb(142, 150, 166),
                highlight: Color32::from_rgba_unmultiplied(56, 139, 253, 86),
                border: Color32::from_rgb(48, 53, 65),
                btn_bg: Color32::from_rgb(42, 47, 58),
                btn_fg: Color32::from_rgb(228, 233, 242),
                track_bg: Color32::from_rgb(46, 51, 63),
            },
            ResolvedTheme::Sepia => UiPalette {
                accent: Color32::from_rgb(176, 112, 42),
                card_bg: Color32::from_rgb(248, 241, 228),
                text: Color32::from_rgb(56, 44, 31),
                muted: Color32::from_rgb(122, 104, 83),
                highlight: Color32::from_rgba_unmultiplied(212, 150, 62, 78),
                border: Color32::from_rgb(212, 198, 174),
                btn_bg: Color32::from_rgb(226, 214, 193),
                btn_fg: Color32::from_rgb(58, 45, 31),
                track_bg: Color32::from_rgb(218, 206, 184),
            },
        }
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

    fn draw_top_bar(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let state = self.player_state();
        let has_text = !self.text.trim().is_empty();

        egui::TopBottomPanel::top("header_bar")
            .frame(
                Frame::default()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(14, 9))
                    .stroke(Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| {
                // Fila 1: Marca + estado | Voz + toggles pro + Diseño
                let subtitle_copy = self.subtitle.clone();
                let player_ready = self.player.is_some();
                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(RichText::new("ReaderFast").strong().size(15.5));

                            let dot_color = match state {
                                PlayerState::Playing => pal.accent,
                                PlayerState::Paused => Color32::from_rgb(230, 155, 36),
                                PlayerState::Idle => {
                                    if player_ready {
                                        Color32::from_rgb(46, 170, 82)
                                    } else {
                                        pal.muted
                                    }
                                }
                            };
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.0, dot_color);
                            ui.label(RichText::new(&subtitle_copy).color(pal.muted).size(12.0));
                        });
                    },
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;

                            // Selector de voz instalada
                            if !self.voices.is_empty() {
                                let current_label = self
                                    .voices
                                    .get(self.selected_voice_idx)
                                    .map(|v| v.label.as_str())
                                    .unwrap_or("Voz");
                                let prev_idx = self.selected_voice_idx;
                                egui::ComboBox::from_id_salt("voice_selector")
                                    .selected_text(current_label)
                                    .width(205.0)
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
                            } else if ui
                                .add_enabled(!self.installing, egui::Button::new("Instalar voz"))
                                .clicked()
                            {
                                self.start_setup(Some(DEFAULT_VOICE_ID.to_string()));
                            }

                            if ui
                                .button("Voces +")
                                .on_hover_text("Descargar más voces neuronales en español, inglés, portugués y francés")
                                .clicked()
                            {
                                self.show_voices_window = true;
                            }

                            // Botón modo flotante Mini
                            if icon_button(
                                ui,
                                VectorIcon::MiniMode,
                                Vec2::new(28.0, 26.0),
                                pal.btn_bg,
                                pal.btn_fg,
                                7,
                                true,
                                "Cambiar a Mini reproductor flotante (siempre encima de otras apps)",
                            )
                            .clicked()
                            {
                                self.config.mini_mode = true;
                                self.save_config();
                            }

                            // Menú Diseño (Tema + Fuente + Siempre visible)
                            ui.menu_button("Diseño", |ui| {
                                ui.set_min_width(240.0);
                                ui.label(RichText::new("Tema de lectura").strong());
                                ui.horizontal(|ui| {
                                    for (mode, label) in [
                                        (ThemeMode::System, "Sistema"),
                                        (ThemeMode::Light, "Claro"),
                                        (ThemeMode::Dark, "Oscuro"),
                                        (ThemeMode::Sepia, "Sepia"),
                                    ] {
                                        if ui
                                            .selectable_label(self.config.theme == mode, label)
                                            .clicked()
                                        {
                                            self.config.theme = mode;
                                            if mode == ThemeMode::System {
                                                self.system_is_dark = detect_system_dark_mode();
                                            }
                                            self.save_config();
                                        }
                                    }
                                });

                                ui.add_space(6.0);
                                ui.label(RichText::new("Tamaño de texto").strong());
                                ui.horizontal(|ui| {
                                    if ui.button("A−").clicked() {
                                        self.config.font_pt =
                                            (self.config.font_pt - 1.5).clamp(11.0, 28.0);
                                        self.save_config();
                                    }
                                    if ui.button("Normal").clicked() {
                                        self.config.font_pt = 16.0;
                                        self.save_config();
                                    }
                                    if ui.button("A+").clicked() {
                                        self.config.font_pt =
                                            (self.config.font_pt + 1.5).clamp(11.0, 28.0);
                                        self.save_config();
                                    }
                                    ui.label(
                                        RichText::new(format!("{} pt", self.config.font_pt.round()))
                                            .weak(),
                                    );
                                });

                                ui.separator();
                                if ui
                                    .checkbox(
                                        &mut self.config.always_on_top,
                                        "Mantener ventana siempre encima",
                                    )
                                    .changed()
                                {
                                    self.save_config();
                                }
                                if ui.button("Cómo leer desde otras apps…").clicked() {
                                    self.show_integration_window = true;
                                    ui.close_menu();
                                }
                            });
                        });
                    },
                );

                ui.add_space(6.0);

                // Fila 2: Acciones de documento + Lectura desde cualquier app
                let importing = self.importing;
                let auto_read = self.config.auto_read_clipboard;
                let mut do_open = false;
                let mut do_paste = false;
                let mut do_read_sel = false;
                let mut do_clean = false;
                let mut do_clear = false;
                let mut do_toggle_auto = false;
                let mut do_show_integ = false;

                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if ui
                                .add_enabled(
                                    !importing,
                                    egui::Button::new("Abrir PDF / Foto")
                                        .min_size(Vec2::new(0.0, 26.0)),
                                )
                                .on_hover_text("Abrir PDF, foto (OCR) o documento de texto (Ctrl+O)")
                                .clicked()
                            {
                                do_open = true;
                            }

                            if ui
                                .add_enabled(
                                    !importing,
                                    egui::Button::new("Pegar").min_size(Vec2::new(0.0, 26.0)),
                                )
                                .on_hover_text("Pegar imagen del portapapeles (OCR) o texto limpio")
                                .clicked()
                            {
                                do_paste = true;
                            }

                            if ui
                                .add_enabled(
                                    !importing && player_ready,
                                    egui::Button::new("Leer selección")
                                        .min_size(Vec2::new(0.0, 26.0)),
                                )
                                .on_hover_text(
                                    "Lee el texto seleccionado o copiado al instante (también con Ctrl+Alt+R en cualquier app)",
                                )
                                .clicked()
                            {
                                do_read_sel = true;
                            }

                            if ui
                                .add_enabled(
                                    has_text && state == PlayerState::Idle && !importing,
                                    egui::Button::new("Limpiar").min_size(Vec2::new(0.0, 26.0)),
                                )
                                .on_hover_text("Limpiar saltos y guiones de PDF/OCR")
                                .clicked()
                            {
                                do_clean = true;
                            }

                            if ui
                                .add_enabled(
                                    has_text && !importing,
                                    egui::Button::new("Vaciar").min_size(Vec2::new(0.0, 26.0)),
                                )
                                .on_hover_text("Vaciar el área de lectura")
                                .clicked()
                            {
                                do_clear = true;
                            }
                        });
                    },
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;

                            let btn = egui::Button::new(
                                RichText::new(if auto_read {
                                    "Auto-leer Ctrl+C: ON"
                                } else {
                                    "Auto-leer Ctrl+C"
                                })
                                .color(if auto_read { Color32::WHITE } else { pal.btn_fg })
                                .size(12.0),
                            )
                            .fill(if auto_read { pal.accent } else { pal.btn_bg })
                            .corner_radius(CornerRadius::same(13))
                            .min_size(Vec2::new(0.0, 26.0));

                            if ui
                                .add(btn)
                                .on_hover_text(
                                    "Cuando está activo, cada vez que copies texto con Ctrl+C en CUALQUIER app (navegador, PDF, Word…), ReaderFast lo lee al instante.",
                                )
                                .clicked()
                            {
                                do_toggle_auto = true;
                            }

                            if ui
                                .button("Integración")
                                .on_hover_text("Atajos globales, menú contextual y extensión para navegador")
                                .clicked()
                            {
                                do_show_integ = true;
                            }
                        });
                    },
                );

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
                if do_show_integ {
                    self.show_integration_window = true;
                }
            });
    }

    fn draw_bottom_player_bar(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        egui::TopBottomPanel::bottom("player_bar")
            .frame(
                Frame::default()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| {
                self.draw_player_contents(ui, &pal, false);
            });
    }

    fn draw_player_contents(&mut self, ui: &mut egui::Ui, pal: &UiPalette, compact: bool) {
        // 1. Barra de progreso profesional sin artefacto circular en 0%
        let (fraction, progress_text, seekable) = if let Some(ref reading) = self.reading {
            let total = reading.segments.len().max(1);
            let cur = (reading.current_segment + 1).min(total);
            let frac = (cur as f32 / total as f32).clamp(0.0, 1.0);
            (
                frac,
                format!(
                    "Frase {cur} de {total} · {}%",
                    (frac * 100.0).round() as u32
                ),
                true,
            )
        } else if self.installing {
            (self.install_progress, self.install_message.clone(), false)
        } else if self.stats.words > 0 {
            (0.0, "Listo para leer".to_string(), false)
        } else {
            (0.0, "Sin texto".to_string(), false)
        };

        if let Some(clicked_frac) = pro_progress_bar(
            ui,
            fraction,
            &progress_text,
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

        ui.add_space(if compact { 6.0 } else { 8.0 });

        let state = self.player_state();
        let has_text = !self.text.trim().is_empty();
        let ready = self.player.is_some()
            && !self.importing
            && !self.switching_voice
            && !self.installing;

        // 2. Fila de controles responsiva (NUNCA se solapa en ningún ancho)
        let avail_w = ui.available_width();
        let stacked = avail_w < 430.0;

        if stacked {
            // Ancho muy estrecho: transporte centrado arriba, velocidad + volumen abajo
            ui.vertical_centered(|ui| {
                self.draw_transport_group(ui, pal, state, ready, has_text);
            });
            ui.add_space(6.0);
            let (row_rect, _) =
                ui.allocate_exact_size(Vec2::new(avail_w, 28.0), egui::Sense::hover());
            let left_r = Rect::from_min_size(row_rect.min, Vec2::new(110.0, 28.0));
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(left_r)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| self.draw_speed_control(ui, state),
            );
            let right_r = Rect::from_min_size(
                egui::Pos2::new((row_rect.right() - 165.0).max(left_r.right() + 4.0), row_rect.top()),
                Vec2::new(165.0, 28.0),
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(right_r)
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| self.draw_volume_control(ui, pal),
            );
        } else {
            // Diseño horizontal limpio con 3 zonas calculadas sin superposición
            let row_h = 36.0;
            let (full_rect, _) =
                ui.allocate_exact_size(Vec2::new(avail_w, row_h), egui::Sense::hover());

            // Izquierda: Velocidad
            let left_rect = Rect::from_min_size(full_rect.min, Vec2::new(120.0, row_h));
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| self.draw_speed_control(ui, state),
            );

            // Centro: Transporte (ancho compacto ~216px, siempre centrado)
            let transport_w = 224.0;
            let center_x = full_rect.center().x - transport_w * 0.5;
            let center_rect = Rect::from_min_size(
                egui::Pos2::new(center_x.max(left_rect.right() + 6.0), full_rect.top()),
                Vec2::new(transport_w, row_h),
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(center_rect)
                    .layout(Layout::centered_and_justified(
                        egui::Direction::LeftToRight,
                    )),
                |ui| self.draw_transport_group(ui, pal, state, ready, has_text),
            );

            // Derecha: Volumen
            let right_w = 165.0;
            let right_rect = Rect::from_min_size(
                egui::Pos2::new(
                    (full_rect.right() - right_w).max(center_rect.right() + 6.0),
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
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let prev = self.config.speed_idx;
            egui::ComboBox::from_id_salt("speed_selector")
                .selected_text(SPEED_PRESETS[self.config.speed_idx].0)
                .width(68.0)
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
        });
    }

    fn draw_transport_group(
        &mut self,
        ui: &mut egui::Ui,
        pal: &UiPalette,
        state: PlayerState,
        ready: bool,
        has_text: bool,
    ) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            // Frase anterior
            if icon_button(
                ui,
                VectorIcon::Prev,
                Vec2::splat(32.0),
                pal.btn_bg,
                pal.btn_fg,
                16,
                state != PlayerState::Idle && self.reading.is_some(),
                "Frase anterior (←)",
            )
            .clicked()
            {
                self.skip_segment(-1);
            }

            // Botón principal Play / Pausar (unificado, limpio y moderno)
            let is_playing = state == PlayerState::Playing;
            let primary_icon = if is_playing {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            };
            let primary_tip = if is_playing {
                "Pausar (Espacio)"
            } else if state == PlayerState::Paused {
                "Reanudar (Espacio)"
            } else {
                "Reproducir"
            };
            let can_primary = if is_playing {
                true
            } else {
                ready && has_text
            };

            if icon_button(
                ui,
                primary_icon,
                Vec2::new(48.0, 34.0),
                pal.accent,
                Color32::WHITE,
                17,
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

            // Detener
            if icon_button(
                ui,
                VectorIcon::Stop,
                Vec2::splat(32.0),
                pal.btn_bg,
                pal.btn_fg,
                16,
                state != PlayerState::Idle,
                "Detener (Esc)",
            )
            .clicked()
            {
                self.stop_reading();
            }

            // Frase siguiente
            if icon_button(
                ui,
                VectorIcon::Next,
                Vec2::splat(32.0),
                pal.btn_bg,
                pal.btn_fg,
                16,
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
        ui.spacing_mut().item_spacing.x = 6.0;
        let vol_pct = (self.config.volume * 100.0).round() as i32;
        ui.label(
            RichText::new(format!("{vol_pct:>3}%"))
                .color(pal.muted)
                .size(12.0)
                .monospace(),
        );

        ui.spacing_mut().slider_width = 78.0;
        let resp = ui.add(
            egui::Slider::new(&mut self.config.volume, 0.0..=1.0)
                .show_value(false)
                .step_by(0.05),
        );
        if resp.changed() {
            if self.config.volume > 0.05 {
                self.last_volume_nonzero = self.config.volume;
            }
            if let Some(ref p) = self.player {
                p.set_volume(self.config.volume);
            }
            self.save_config();
        }

        let vol_icon = if self.config.volume <= 0.01 {
            VectorIcon::VolumeMuted
        } else if self.config.volume < 0.5 {
            VectorIcon::VolumeLow
        } else {
            VectorIcon::VolumeHigh
        };
        if icon_button(
            ui,
            vol_icon,
            Vec2::splat(26.0),
            Color32::TRANSPARENT,
            pal.btn_fg,
            6,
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

    fn draw_mini_player_window(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        egui::CentralPanel::default()
            .frame(
                Frame::default()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                // Cabecera mini: texto actual o estado + controles rápidos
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
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let active = self.config.auto_read_clipboard;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Ctrl+C")
                                            .size(11.0)
                                            .color(if active { Color32::WHITE } else { pal.btn_fg }),
                                    )
                                    .fill(if active { pal.accent } else { pal.btn_bg })
                                    .corner_radius(CornerRadius::same(10)),
                                )
                                .on_hover_text("Auto-leer al copiar (Ctrl+C) en cualquier app")
                                .clicked()
                            {
                                self.config.auto_read_clipboard = !self.config.auto_read_clipboard;
                                self.save_config();
                            }

                            if icon_button(
                                ui,
                                VectorIcon::ExpandMode,
                                Vec2::splat(24.0),
                                pal.btn_bg,
                                pal.btn_fg,
                                6,
                                true,
                                "Volver a la vista completa",
                            )
                            .clicked()
                            {
                                self.config.mini_mode = false;
                                self.save_config();
                            }
                        });
                    },
                );

                ui.add_space(6.0);
                self.draw_player_contents(ui, &pal, true);
            });
    }

    fn draw_center_reader(&mut self, ctx: &egui::Context, file_hovering: bool) {
        let pal = self.palette();
        let is_reading = self.reading.is_some();

        egui::CentralPanel::default()
            .frame(
                Frame::default()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin {
                        left: 16,
                        right: 16,
                        top: 10,
                        bottom: 6,
                    }),
            )
            .show(ctx, |ui| {
                if self.needs_setup && !self.installing {
                    Frame::default()
                        .fill(pal.accent.gamma_multiply(0.14))
                        .stroke(Stroke::new(1.0_f32, pal.accent))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            egui::Sides::new().show(
                                ui,
                                |ui| {
                                    ui.label(
                                        "Falta el motor Piper o una voz instalada para leer en voz alta.",
                                    );
                                },
                                |ui| {
                                    if ui
                                        .button("Instalar automáticamente (Español)")
                                        .clicked()
                                    {
                                        self.start_setup(Some(DEFAULT_VOICE_ID.to_string()));
                                    }
                                },
                            );
                        });
                    ui.add_space(8.0);
                }

                let avail_height = (ui.available_height() - 26.0).max(150.0);
                let stroke = if file_hovering {
                    Stroke::new(2.0_f32, pal.accent)
                } else {
                    Stroke::new(1.0_f32, pal.border)
                };

                Frame::default()
                    .fill(pal.card_bg)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(22, 18))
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

                ui.add_space(4.0);

                egui::Sides::new().show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            if self.importing || self.installing || self.switching_voice {
                                ui.spinner();
                            }
                            ui.label(RichText::new(&self.source_label).color(pal.muted).size(12.0));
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
                ui.spacing_mut().item_spacing.y = 6.0;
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

                    let resp = ui.add(egui::Label::new(job).wrap().sense(egui::Sense::click()));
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

    fn draw_voices_window(&mut self, ctx: &egui::Context) {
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
            .default_width(520.0)
            .default_height(420.0)
            .show(ctx, |ui| {
                ui.label("Voces locales de alta naturalidad (funcionan 100% sin conexión tras descargarlas):");
                ui.add_space(6.0);

                // Pestañas de idioma
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.voice_tab,
                        VoiceLangGroup::Spanish,
                        "Español (6)",
                    );
                    ui.selectable_value(
                        &mut self.voice_tab,
                        VoiceLangGroup::English,
                        "Inglés (5)",
                    );
                    ui.selectable_value(
                        &mut self.voice_tab,
                        VoiceLangGroup::Other,
                        "Portugués / Francés (2)",
                    );
                });
                ui.separator();

                ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for entry in VOICE_CATALOG.iter().filter(|v| v.group == self.voice_tab) {
                            let installed_idx =
                                self.voices.iter().position(|v| v.id == entry.id);
                            let is_active = installed_idx == Some(self.selected_voice_idx);

                            egui::Sides::new().show(
                                ui,
                                |ui| {
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(entry.label).strong());
                                        ui.label(
                                            RichText::new(format!(
                                                "{} · {} · Calidad {}",
                                                entry.region, entry.gender, entry.quality
                                            ))
                                            .weak()
                                            .size(11.5),
                                        );
                                    });
                                },
                                |ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(idx) = installed_idx {
                                            if is_active {
                                                ui.label(
                                                    RichText::new("Activa")
                                                        .color(Color32::from_rgb(46, 170, 82))
                                                        .strong(),
                                                );
                                            } else if ui.button("Usar").clicked() {
                                                action_use = Some(idx);
                                            }
                                            if self.voices.len() > 1
                                                && ui
                                                    .add_enabled(
                                                        !self.installing,
                                                        egui::Button::new("Eliminar"),
                                                    )
                                                    .clicked()
                                            {
                                                action_delete = Some(entry.id.to_string());
                                            }
                                        } else if ui
                                            .add_enabled(
                                                !self.installing,
                                                egui::Button::new("Descargar"),
                                            )
                                            .clicked()
                                        {
                                            action_download = Some(entry.id.to_string());
                                        }
                                    });
                                },
                            );
                            ui.separator();
                        }
                    });

                if self.installing {
                    ui.add_space(6.0);
                    let pal = self.palette();
                    pro_progress_bar(
                        ui,
                        self.install_progress,
                        &self.install_message,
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

    fn draw_integration_window(&mut self, ctx: &egui::Context) {
        if !self.show_integration_window {
            return;
        }
        let mut open = self.show_integration_window;
        egui::Window::new("Leer desde cualquier documento o app")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(500.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("1. Atajo global en cualquier programa (Windows y Linux)")
                        .strong(),
                );
                ui.label(
                    "Selecciona texto en Word, PDF, navegador, VS Code o cualquier app y pulsa:",
                );
                ui.label(RichText::new("  • Ctrl + Alt + R  →  Leer el texto seleccionado").monospace());
                ui.label(RichText::new("  • Ctrl + Alt + S  →  Pausar / Reanudar lectura").monospace());

                ui.add_space(8.0);
                ui.label(RichText::new("2. Modo Auto-leer al copiar (Ctrl+C)").strong());
                ui.label(
                    "Activa el botón «Auto-leer Ctrl+C» en la barra superior: cualquier texto que copies en cualquier programa se leerá al instante.",
                );

                ui.add_space(8.0);
                ui.label(
                    RichText::new("3. Clic derecho en navegadores (Vivaldi / Chrome / Edge)")
                        .strong(),
                );
                ui.label(
                    "Carga la carpeta «browser-extension» del repositorio en chrome://extensions (Modo desarrollador → Cargar descomprimida). Al seleccionar texto en cualquier web y hacer clic derecho aparecerá «Leer con ReaderFast».",
                );

                ui.add_space(8.0);
                ui.label(RichText::new("4. Clic derecho en archivos (PDF, fotos, TXT)").strong());
                ui.label(
                    "Tanto el instalador de Windows como el de Linux añaden «Leer con ReaderFast» al menú contextual de archivos.",
                );
            });
        self.show_integration_window = open;
    }

    fn draw_toast(&self, ctx: &egui::Context) {
        let Some(ref toast) = self.toast else {
            return;
        };
        let bg = if toast.is_error {
            Color32::from_rgb(192, 57, 43)
        } else {
            Color32::from_rgb(36, 42, 54)
        };
        egui::Area::new(egui::Id::new("toast_overlay"))
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 14.0))
            .interactable(false)
            .show(ctx, |ui| {
                Frame::default()
                    .fill(bg)
                    .corner_radius(CornerRadius::same(18))
                    .inner_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(&toast.message).color(Color32::WHITE).size(12.5));
                    });
            });
    }
}

struct UiPalette {
    accent: Color32,
    card_bg: Color32,
    text: Color32,
    muted: Color32,
    highlight: Color32,
    border: Color32,
    btn_bg: Color32,
    btn_fg: Color32,
    track_bg: Color32,
}

use eframe::egui::Rect;

impl eframe::App for ReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events(ctx);
        self.sync_window_modes(ctx);
        self.apply_theme(ctx);
        self.handle_shortcuts(ctx);
        let file_hovering = self.handle_file_drops(ctx);

        if self.config.mini_mode {
            self.draw_mini_player_window(ctx);
        } else {
            self.draw_top_bar(ctx);
            self.draw_bottom_player_bar(ctx);
            self.draw_center_reader(ctx, file_hovering);
        }
        self.draw_voices_window(ctx);
        self.draw_integration_window(ctx);
        self.draw_toast(ctx);

        // Mantener responsivos atajos globales, IPC, auto-leer y resaltado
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
