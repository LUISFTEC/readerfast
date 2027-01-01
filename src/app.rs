//! Interfaz gráfica nativa multiplataforma (Windows y Linux) en Rust con egui/eframe.

use crate::assets::{
    default_model_path, find_piper_binary, list_available_voices, spawn_ensure_runtime_and_voice,
    SetupEvent, VoiceInfo, DEFAULT_VOICE_ID, VOICE_CATALOG,
};
use crate::engine::{EngineEvent, PiperEngine};
use crate::extractor::{
    clean_extracted_text, spawn_import_file, spawn_import_rgba_image, ImportEvent,
};
use crate::player::{Player, PlayerEvent, PlayerState, NANOSECONDS};
use crate::segmenter::{compute_text_stats, segment_text, Segment, TextStats};
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, ScrollArea,
    Stroke, TextEdit, TextFormat, Vec2,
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
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemeMode {
    Light,
    Dark,
    Sepia,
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

pub struct ReaderApp {
    text: String,
    stats: TextStats,
    source_label: String,
    subtitle: String,
    theme: ThemeMode,
    font_pt: f32,
    speed_idx: usize,
    volume: f32,

    voices: Vec<VoiceInfo>,
    selected_voice_idx: usize,
    switching_voice: bool,
    importing: bool,
    installing: bool,
    install_progress: f32,
    install_message: String,
    needs_setup: bool,
    show_voices_window: bool,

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

    all_segments: Vec<Segment>,
    reading: Option<ReadingSession>,
    toast: Option<Toast>,
}

impl ReaderApp {
    pub fn new(initial_file: Option<PathBuf>) -> Self {
        let (engine_tx, engine_rx) = unbounded();
        let (player_tx, player_rx) = unbounded();
        let (import_tx, import_rx) = unbounded();
        let (setup_tx, setup_rx) = unbounded();
        let (file_pick_tx, file_pick_rx) = unbounded();

        let engine = PiperEngine::new(engine_tx);
        let voices = list_available_voices();
        let has_piper = find_piper_binary().is_some();
        let needs_setup = !has_piper || voices.is_empty();

        let mut app = Self {
            text: String::new(),
            stats: compute_text_stats("", 1.0),
            source_label: "Arrastra aquí un PDF, foto o texto, o escribe directamente".to_string(),
            subtitle: if needs_setup {
                "Configuración inicial pendiente".to_string()
            } else {
                "Cargando voz…".to_string()
            },
            theme: ThemeMode::Light,
            font_pt: 16.0,
            speed_idx: 2, // 1.00×
            volume: 1.0,

            voices,
            selected_voice_idx: 0,
            switching_voice: !needs_setup,
            importing: false,
            installing: false,
            install_progress: 0.0,
            install_message: String::new(),
            needs_setup,
            show_voices_window: false,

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

            all_segments: Vec::new(),
            reading: None,
            toast: None,
        };

        if !needs_setup {
            let model = app
                .voices
                .first()
                .map(|v| v.path.clone())
                .unwrap_or_else(default_model_path);
            app.engine.load(model);
        } else {
            // Arrancar instalación automática en segundo plano en el primer uso
            app.start_setup(Some(DEFAULT_VOICE_ID.to_string()));
        }

        if let Some(path) = initial_file {
            app.load_file(path);
        }

        app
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
        self.subtitle = "Instalando voz…".to_string();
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
                .add_filter("Fotos e imágenes (OCR)", &["png", "jpg", "jpeg", "webp", "bmp", "tiff", "tif"])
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
        self.source_label = "Arrastra aquí un PDF, foto o texto, o escribe directamente".to_string();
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

    fn refresh_subtitle(&mut self) {
        if self.installing {
            return;
        }
        if self.importing {
            return;
        }
        if self.switching_voice {
            return;
        }
        if self.player.is_none() {
            self.subtitle = if self.needs_setup {
                "Configuración inicial pendiente".to_string()
            } else {
                "Voz no disponible".to_string()
            };
            return;
        }
        self.subtitle = match self.player_state() {
            PlayerState::Idle => "Lista".to_string(),
            PlayerState::Playing => format!("Reproduciendo ({:.2}×)", self.engine.speed()),
            PlayerState::Paused => "En pausa".to_string(),
        };
    }

    fn poll_events(&mut self) {
        // 1. Eventos del diálogo de archivos
        while let Ok(picked) = self.file_pick_rx.try_recv() {
            if let Some(path) = picked {
                self.load_file(path);
            }
        }

        // 2. Eventos de instalación de Piper / voces
        while let Ok(ev) = self.setup_rx.try_recv() {
            match ev {
                SetupEvent::Progress { message, fraction } => {
                    self.install_message = message.clone();
                    self.install_progress = fraction;
                    self.subtitle = message;
                }
                SetupEvent::Done { message } => {
                    self.installing = false;
                    self.install_progress = 1.0;
                    self.voices = list_available_voices();
                    self.needs_setup = find_piper_binary().is_none() || self.voices.is_empty();
                    self.show_toast(message, false);
                    if !self.needs_setup && !self.voices.is_empty() {
                        self.selected_voice_idx =
                            self.selected_voice_idx.min(self.voices.len() - 1);
                        let model = self.voices[self.selected_voice_idx].path.clone();
                        self.switching_voice = true;
                        self.subtitle = format!(
                            "Cargando {}…",
                            self.voices[self.selected_voice_idx].label
                        );
                        self.engine.switch_voice(model);
                    }
                }
                SetupEvent::Error(err) => {
                    self.installing = false;
                    self.subtitle = "Error en instalación".to_string();
                    self.show_toast(err, true);
                }
            }
        }

        // 3. Eventos del importador PDF/OCR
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

        // 4. Eventos del motor Piper
        while let Ok(ev) = self.engine_rx.try_recv() {
            match ev {
                EngineEvent::VoiceReady { sample_rate, .. } => {
                    self.switching_voice = false;
                    self.sample_rate = sample_rate;
                    self.needs_setup = false;
                    match Player::new(sample_rate, self.player_tx.clone()) {
                        Ok(p) => {
                            p.set_volume(self.volume);
                            self.player = Some(Arc::new(p));
                            self.refresh_subtitle();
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

        // 5. Eventos del reproductor de audio
        while let Ok(ev) = self.player_rx.try_recv() {
            match ev {
                PlayerEvent::Finished => {
                    self.finish_reading();
                }
                PlayerEvent::Error(err) => {
                    self.stop_reading();
                    self.show_toast(err, true);
                }
            }
        }

        // 6. Sincronización en tiempo real del resaltado con la posición exacta del audio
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

        // 7. Expiración automática del toast
        if let Some(ref toast) = self.toast {
            if toast.created.elapsed() > Duration::from_secs(4) {
                self.toast = None;
            }
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        let mut visuals = match self.theme {
            ThemeMode::Light => {
                let mut v = egui::Visuals::light();
                v.panel_fill = Color32::from_rgb(246, 247, 249);
                v.extreme_bg_color = Color32::WHITE;
                v.selection.bg_fill = Color32::from_rgb(53, 132, 228);
                v
            }
            ThemeMode::Dark => {
                let mut v = egui::Visuals::dark();
                v.panel_fill = Color32::from_rgb(30, 32, 38);
                v.extreme_bg_color = Color32::from_rgb(22, 24, 29);
                v.selection.bg_fill = Color32::from_rgb(53, 132, 228);
                v
            }
            ThemeMode::Sepia => {
                let mut v = egui::Visuals::light();
                v.panel_fill = Color32::from_rgb(237, 228, 211);
                v.extreme_bg_color = Color32::from_rgb(246, 239, 226);
                v.override_text_color = Some(Color32::from_rgb(58, 46, 33));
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

    fn reader_colors(&self) -> (Color32, Color32, Color32, Color32) {
        // (card_bg, text_color, highlight_bg, border_color)
        match self.theme {
            ThemeMode::Light => (
                Color32::WHITE,
                Color32::from_rgb(30, 34, 42),
                Color32::from_rgba_unmultiplied(53, 132, 228, 72),
                Color32::from_rgb(220, 224, 232),
            ),
            ThemeMode::Dark => (
                Color32::from_rgb(24, 26, 32),
                Color32::from_rgb(235, 238, 244),
                Color32::from_rgba_unmultiplied(74, 152, 247, 92),
                Color32::from_rgb(52, 56, 66),
            ),
            ThemeMode::Sepia => (
                Color32::from_rgb(246, 239, 226),
                Color32::from_rgb(58, 46, 33),
                Color32::from_rgba_unmultiplied(212, 150, 62, 85),
                Color32::from_rgb(212, 198, 174),
            ),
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
                    if state == PlayerState::Playing {
                        self.pause_reading();
                    } else {
                        self.play_or_resume();
                    }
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
        egui::TopBottomPanel::top("header_bar")
            .frame(
                Frame::default()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(14, 10))
                    .stroke(Stroke::new(
                        1.0_f32,
                        ctx.style().visuals.widgets.noninteractive.bg_stroke.color,
                    )),
            )
            .show(ctx, |ui| {
                let state = self.player_state();
                let has_text = !self.text.trim().is_empty();

                ui.horizontal(|ui| {
                    // Izquierda: botones de documento
                    if ui
                        .add_enabled(
                            !self.importing,
                            egui::Button::new("Abrir PDF / Foto").min_size(Vec2::new(0.0, 30.0)),
                        )
                        .on_hover_text("Abrir archivo PDF, imagen (OCR) o documento de texto (Ctrl+O)")
                        .clicked()
                    {
                        self.open_file_dialog();
                    }

                    if ui
                        .add_enabled(
                            !self.importing,
                            egui::Button::new("Pegar").min_size(Vec2::new(0.0, 30.0)),
                        )
                        .on_hover_text("Pegar imagen del portapapeles (OCR) o texto limpio")
                        .clicked()
                    {
                        self.smart_paste();
                    }

                    if ui
                        .add_enabled(
                            has_text && state == PlayerState::Idle && !self.importing,
                            egui::Button::new("Limpiar").min_size(Vec2::new(0.0, 30.0)),
                        )
                        .on_hover_text("Limpiar saltos y guiones de PDF/OCR en el texto actual")
                        .clicked()
                    {
                        self.clean_current_text();
                    }

                    if ui
                        .add_enabled(
                            has_text && !self.importing,
                            egui::Button::new("Vaciar").min_size(Vec2::new(0.0, 30.0)),
                        )
                        .on_hover_text("Vaciar el área de lectura")
                        .clicked()
                    {
                        self.clear_text();
                    }

                    ui.separator();

                    // Título y subtítulo
                    ui.vertical(|ui| {
                        ui.label(RichText::new("ReaderFast").strong().size(15.0));
                        ui.label(RichText::new(&self.subtitle).weak().size(11.5));
                    });

                    // Derecha: selector de voz y menú de apariencia
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.menu_button("Diseño", |ui| {
                            ui.set_min_width(210.0);
                            ui.label(RichText::new("Tema de lectura").strong());
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(self.theme == ThemeMode::Light, "Claro")
                                    .clicked()
                                {
                                    self.theme = ThemeMode::Light;
                                }
                                if ui
                                    .selectable_label(self.theme == ThemeMode::Dark, "Oscuro")
                                    .clicked()
                                {
                                    self.theme = ThemeMode::Dark;
                                }
                                if ui
                                    .selectable_label(self.theme == ThemeMode::Sepia, "Sepia")
                                    .clicked()
                                {
                                    self.theme = ThemeMode::Sepia;
                                }
                            });

                            ui.add_space(6.0);
                            ui.label(RichText::new("Tamaño de texto").strong());
                            ui.horizontal(|ui| {
                                if ui.button("A−").clicked() {
                                    self.font_pt = (self.font_pt - 1.5).clamp(11.0, 28.0);
                                }
                                if ui.button("Normal").clicked() {
                                    self.font_pt = 16.0;
                                }
                                if ui.button("A+").clicked() {
                                    self.font_pt = (self.font_pt + 1.5).clamp(11.0, 28.0);
                                }
                            });

                            ui.separator();
                            if ui.button("Gestionar / Descargar voces…").clicked() {
                                self.show_voices_window = true;
                                ui.close_menu();
                            }
                        });

                        if !self.voices.is_empty() {
                            let current_label = self
                                .voices
                                .get(self.selected_voice_idx)
                                .map(|v| v.label.as_str())
                                .unwrap_or("Voz");
                            let prev_idx = self.selected_voice_idx;
                            egui::ComboBox::from_id_salt("voice_selector")
                                .selected_text(current_label)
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
                                if self.player_state() != PlayerState::Idle {
                                    self.stop_reading();
                                }
                                let voice = self.voices[self.selected_voice_idx].clone();
                                self.switching_voice = true;
                                self.subtitle = format!("Cargando {}…", voice.label);
                                self.engine.switch_voice(voice.path);
                            }
                        } else if ui
                            .add_enabled(!self.installing, egui::Button::new("Instalar voz"))
                            .clicked()
                        {
                            self.start_setup(Some(DEFAULT_VOICE_ID.to_string()));
                        }
                    });
                });
            });
    }

    fn draw_bottom_player_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("player_bar")
            .frame(
                Frame::default()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(
                        1.0_f32,
                        ctx.style().visuals.widgets.noninteractive.bg_stroke.color,
                    )),
            )
            .show(ctx, |ui| {
                // Barra de progreso
                let (fraction, progress_text) = if let Some(ref reading) = self.reading {
                    let total = reading.segments.len().max(1);
                    let cur = (reading.current_segment + 1).min(total);
                    let frac = (cur as f32 / total as f32).clamp(0.0, 1.0);
                    (
                        frac,
                        format!("Frase {cur} de {total} ({}%)", (frac * 100.0).round() as u32),
                    )
                } else if self.installing {
                    (self.install_progress, self.install_message.clone())
                } else if self.stats.words > 0 {
                    (0.0, "Listo para leer".to_string())
                } else {
                    (0.0, "Sin texto".to_string())
                };

                ui.add(
                    egui::ProgressBar::new(fraction)
                        .text(progress_text)
                        .desired_height(18.0)
                        .corner_radius(CornerRadius::same(8)),
                );

                ui.add_space(8.0);

                let state = self.player_state();
                let has_text = !self.text.trim().is_empty();
                let ready = self.player.is_some()
                    && !self.importing
                    && !self.switching_voice
                    && !self.installing;

                ui.columns(3, |cols| {
                    // Izquierda: velocidad
                    cols[0].horizontal(|ui| {
                        ui.label("Velocidad:");
                        let prev = self.speed_idx;
                        egui::ComboBox::from_id_salt("speed_selector")
                            .selected_text(SPEED_PRESETS[self.speed_idx].0)
                            .width(72.0)
                            .show_ui(ui, |ui| {
                                for (i, (label, _)) in SPEED_PRESETS.iter().enumerate() {
                                    ui.selectable_value(&mut self.speed_idx, i, *label);
                                }
                            });
                        if self.speed_idx != prev {
                            let speed = SPEED_PRESETS[self.speed_idx].1;
                            self.engine.set_speed(speed);
                            self.update_stats();
                            if self.reading.is_some() && state == PlayerState::Playing {
                                let cur = self.reading.as_ref().unwrap().current_segment;
                                self.restart_from_segment(cur);
                            }
                        }
                    });

                    // Centro: transporte
                    cols[1].with_layout(Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    state != PlayerState::Idle && self.reading.is_some(),
                                    egui::Button::new("<<").min_size(Vec2::new(34.0, 32.0)),
                                )
                                .on_hover_text("Frase anterior (Flecha izquierda)")
                                .clicked()
                            {
                                self.skip_segment(-1);
                            }

                            let play_btn = egui::Button::new(
                                RichText::new("Reproducir").color(Color32::WHITE).strong(),
                            )
                            .fill(Color32::from_rgb(53, 132, 228))
                            .corner_radius(CornerRadius::same(16))
                            .min_size(Vec2::new(108.0, 32.0));

                            if ui
                                .add_enabled(
                                    ready && state != PlayerState::Playing && has_text,
                                    play_btn,
                                )
                                .clicked()
                            {
                                self.play_or_resume();
                            }

                            if ui
                                .add_enabled(
                                    state == PlayerState::Playing,
                                    egui::Button::new("Pausar")
                                        .corner_radius(CornerRadius::same(16))
                                        .min_size(Vec2::new(76.0, 32.0)),
                                )
                                .clicked()
                            {
                                self.pause_reading();
                            }

                            if ui
                                .add_enabled(
                                    state != PlayerState::Idle,
                                    egui::Button::new("Detener")
                                        .corner_radius(CornerRadius::same(16))
                                        .min_size(Vec2::new(78.0, 32.0)),
                                )
                                .clicked()
                            {
                                self.stop_reading();
                            }

                            if ui
                                .add_enabled(
                                    state != PlayerState::Idle && self.reading.is_some(),
                                    egui::Button::new(">>").min_size(Vec2::new(34.0, 32.0)),
                                )
                                .on_hover_text("Frase siguiente (Flecha derecha)")
                                .clicked()
                            {
                                self.skip_segment(1);
                            }
                        });
                    });

                    // Derecha: volumen
                    cols[2].with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let vol_pct = (self.volume * 100.0).round() as i32;
                        ui.label(format!("{vol_pct}%"));
                        let resp = ui.add(
                            egui::Slider::new(&mut self.volume, 0.0..=1.0)
                                .show_value(false)
                                .step_by(0.05),
                        );
                        if resp.changed() {
                            if let Some(ref p) = self.player {
                                p.set_volume(self.volume);
                            }
                        }
                        ui.label("Vol:");
                    });
                });
            });
    }

    fn draw_center_reader(&mut self, ctx: &egui::Context, file_hovering: bool) {
        let (card_bg, text_color, hl_bg, border_color) = self.reader_colors();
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
                // Banner si falta Piper o voz
                if self.needs_setup && !self.installing {
                    Frame::default()
                        .fill(Color32::from_rgba_unmultiplied(53, 132, 228, 28))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(53, 132, 228)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    "Falta el motor Piper o una voz instalada para leer en voz alta.",
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .button("Instalar automáticamente (Español)")
                                        .clicked()
                                    {
                                        self.start_setup(Some(DEFAULT_VOICE_ID.to_string()));
                                    }
                                });
                            });
                        });
                    ui.add_space(8.0);
                }

                // Tarjeta principal de lectura
                let avail_height = (ui.available_height() - 28.0).max(160.0);
                let stroke = if file_hovering {
                    Stroke::new(2.0_f32, Color32::from_rgb(53, 132, 228))
                } else {
                    Stroke::new(1.0_f32, border_color)
                };

                Frame::default()
                    .fill(card_bg)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(22, 18))
                    .show(ui, |ui| {
                        ui.set_min_height(avail_height);
                        ui.set_max_height(avail_height);

                        if is_reading {
                            self.draw_highlighted_reader(ui, text_color, hl_bg);
                        } else {
                            ScrollArea::vertical()
                                .id_salt("editor_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let edit = TextEdit::multiline(&mut self.text)
                                        .font(FontId::proportional(self.font_pt))
                                        .text_color(text_color)
                                        .frame(false)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(18)
                                        .hint_text(
                                            "Escribe o pega tu texto aquí, o arrastra un PDF o foto…",
                                        );
                                    if ui.add(edit).changed() {
                                        self.update_stats();
                                    }
                                });
                        }
                    });

                ui.add_space(4.0);

                // Barra de estado inferior de la tarjeta
                ui.horizontal(|ui| {
                    if self.importing || self.installing || self.switching_voice {
                        ui.spinner();
                    }
                    ui.label(RichText::new(&self.source_label).weak().size(12.5));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} palabras · {} frases · {}",
                                self.stats.words, self.stats.sentences, self.stats.eta_label
                            ))
                            .weak()
                            .size(12.5),
                        );
                    });
                });
            });
    }

    fn draw_highlighted_reader(&mut self, ui: &mut egui::Ui, text_color: Color32, hl_bg: Color32) {
        let Some(ref mut reading) = self.reading else {
            return;
        };
        let font = FontId::proportional(self.font_pt);
        let hl = reading.highlighted;
        let should_scroll = reading.scroll_to_highlight;
        let segments_snapshot = reading.segments.clone();
        let mut clicked_seg: Option<usize> = None;

        ScrollArea::vertical()
            .id_salt("reader_active_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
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
                    let display_slice = self
                        .text
                        .get(seg.start..seg.end)
                        .unwrap_or(seg.text.trim());
                    job.append(display_slice, 0.0, fmt);

                    let resp = ui.add(
                        egui::Label::new(job)
                            .wrap()
                            .sense(egui::Sense::click()),
                    );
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
        egui::Window::new("Voces neuronales Piper")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label("Descarga voces locales de alta calidad (funcionan 100% sin conexión tras la descarga):");
                ui.add_space(8.0);

                for entry in VOICE_CATALOG {
                    let installed = self.voices.iter().any(|v| v.id == entry.id);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(entry.label).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if installed {
                                ui.label(RichText::new("Instalada").color(Color32::from_rgb(46, 160, 67)));
                            } else if ui
                                .add_enabled(!self.installing, egui::Button::new("Descargar"))
                                .clicked()
                            {
                                self.start_setup(Some(entry.id.to_string()));
                            }
                        });
                    });
                    ui.separator();
                }

                if self.installing {
                    ui.add_space(6.0);
                    ui.add(
                        egui::ProgressBar::new(self.install_progress)
                            .text(&self.install_message),
                    );
                }
            });
        self.show_voices_window = open;
    }

    fn draw_toast(&self, ctx: &egui::Context) {
        let Some(ref toast) = self.toast else {
            return;
        };
        let bg = if toast.is_error {
            Color32::from_rgb(192, 57, 43)
        } else {
            Color32::from_rgb(42, 48, 60)
        };
        egui::Area::new(egui::Id::new("toast_overlay"))
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 58.0))
            .interactable(false)
            .show(ctx, |ui| {
                Frame::default()
                    .fill(bg)
                    .corner_radius(CornerRadius::same(18))
                    .inner_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(&toast.message).color(Color32::WHITE).size(13.0));
                    });
            });
    }
}

impl eframe::App for ReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();
        self.apply_theme(ctx);
        self.handle_shortcuts(ctx);
        let file_hovering = self.handle_file_drops(ctx);

        self.draw_top_bar(ctx);
        self.draw_bottom_player_bar(ctx);
        self.draw_center_reader(ctx, file_hovering);
        self.draw_voices_window(ctx);
        self.draw_toast(ctx);

        // Repintado fluido mientras lee, importa o instala
        if self.reading.is_some()
            || self.importing
            || self.installing
            || self.switching_voice
            || self.toast.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.cancel();
        if let Some(ref p) = self.player {
            p.stop();
        }
        self.engine.close();
    }
}
