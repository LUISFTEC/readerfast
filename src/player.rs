//! Reproductor PCM continuo multiplataforma (ALSA/PulseAudio/PipeWire en Linux, WASAPI en Windows)
//! con seguimiento exacto de posición por muestra, contrapresión, prebúfer y aislamiento por sesión.

use crossbeam_channel::{unbounded, Receiver, Sender};
use rodio::{OutputStream, Sink, Source};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const READ_AHEAD_SECONDS: f64 = 15.0;
pub const PREBUFFER_NS: u64 = 350_000_000; // 350 ms para inicio ultrarrápido
pub const LEAD_SILENCE_SECONDS: f64 = 0.25;
pub const NANOSECONDS: u64 = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerState {
    Idle,
    Playing,
    Paused,
}

#[derive(Debug, Clone)]
pub enum PlayerEvent {
    Finished,
    Error(String),
}

enum AudioCmd {
    StartSession {
        session: u64,
        volume: f32,
        start_paused: bool,
    },
    Append {
        session: u64,
        samples: Vec<i16>,
        sample_rate: u32,
        played_counter: Arc<AtomicU64>,
        session_flag: Arc<AtomicU64>,
    },
    Play {
        session: u64,
    },
    Pause {
        session: u64,
    },
    Stop,
    SetVolume(f32),
    MarkEos {
        session: u64,
    },
    Shutdown,
}

/// Fuente rodio que cuenta cada muestra enviada al hardware de audio
/// para mantener el resaltado de texto perfectamente sincronizado.
struct TrackingSource {
    samples: Vec<i16>,
    pos: usize,
    sample_rate: u32,
    played_counter: Arc<AtomicU64>,
    session: u64,
    active_session: Arc<AtomicU64>,
}

impl Iterator for TrackingSource {
    type Item = i16;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.active_session.load(Ordering::Relaxed) != self.session {
            return None;
        }
        if self.pos < self.samples.len() {
            let sample = self.samples[self.pos];
            self.pos += 1;
            self.played_counter.fetch_add(1, Ordering::Relaxed);
            Some(sample)
        } else {
            None
        }
    }
}

impl Source for TrackingSource {
    fn current_frame_len(&self) -> Option<usize> {
        Some(self.samples.len().saturating_sub(self.pos))
    }

    fn channels(&self) -> u16 {
        1
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        let secs = self.samples.len() as f64 / self.sample_rate.max(1) as f64;
        Some(Duration::from_secs_f64(secs))
    }
}

struct SharedState {
    session: u64,
    state: PlayerState,
    pushed_samples: u64,
    awaiting_prebuffer: bool,
    eos_received: bool,
    volume: f32,
}

pub struct Player {
    sample_rate: u32,
    lead_silence_samples: usize,
    pub lead_silence_ns: u64,
    max_buffer_samples: u64,
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    played_samples: Arc<AtomicU64>,
    active_session: Arc<AtomicU64>,
    cmd_tx: Sender<AudioCmd>,
    worker: Option<JoinHandle<()>>,
    closed: Arc<AtomicBool>,
}

impl Player {
    /// Crea un reproductor conectado a la salida de audio nativa del sistema operativo.
    pub fn new(sample_rate: u32, event_tx: Sender<PlayerEvent>) -> Result<Self, String> {
        Self::with_options(
            sample_rate,
            event_tx,
            READ_AHEAD_SECONDS,
            LEAD_SILENCE_SECONDS,
            false,
        )
    }

    /// Crea un reproductor simulado en tiempo real para pruebas automatizadas sin tarjeta de sonido.
    pub fn new_headless(
        sample_rate: u32,
        event_tx: Sender<PlayerEvent>,
        max_buffer_seconds: f64,
        lead_silence_seconds: f64,
    ) -> Result<Self, String> {
        Self::with_options(
            sample_rate,
            event_tx,
            max_buffer_seconds,
            lead_silence_seconds,
            true,
        )
    }

    fn with_options(
        sample_rate: u32,
        event_tx: Sender<PlayerEvent>,
        max_buffer_seconds: f64,
        lead_silence_seconds: f64,
        headless: bool,
    ) -> Result<Self, String> {
        let rate = sample_rate.max(8000);
        let lead_silence_samples = (rate as f64 * lead_silence_seconds).round() as usize;
        let lead_silence_ns = (lead_silence_samples as u64) * NANOSECONDS / (rate as u64);
        let max_buffer_samples = ((rate as f64 * max_buffer_seconds).round() as u64).max(1024);

        let shared = Arc::new((
            Mutex::new(SharedState {
                session: 0,
                state: PlayerState::Idle,
                pushed_samples: 0,
                awaiting_prebuffer: false,
                eos_received: false,
                volume: 1.0,
            }),
            Condvar::new(),
        ));
        let played_samples = Arc::new(AtomicU64::new(0));
        let active_session = Arc::new(AtomicU64::new(0));
        let closed = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = unbounded::<AudioCmd>();
        let (init_tx, init_rx) = crossbeam_channel::bounded::<Result<(), String>>(1);

        let shared_w = Arc::clone(&shared);
        let played_w = Arc::clone(&played_samples);
        let active_w = Arc::clone(&active_session);

        let worker = thread::Builder::new()
            .name("audio-player".to_string())
            .spawn(move || {
                if headless {
                    let _ = init_tx.send(Ok(()));
                    run_headless_loop(cmd_rx, shared_w, played_w, event_tx, rate);
                } else {
                    run_rodio_loop(cmd_rx, init_tx, shared_w, played_w, active_w, event_tx);
                }
            })
            .map_err(|e| format!("No se pudo iniciar hilo de audio: {e}"))?;

        init_rx
            .recv()
            .map_err(|_| "El hilo de audio terminó inesperadamente".to_string())??;

        Ok(Self {
            sample_rate: rate,
            lead_silence_samples,
            lead_silence_ns,
            max_buffer_samples,
            shared,
            played_samples,
            active_session,
            cmd_tx,
            worker: Some(worker),
            closed,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn state(&self) -> PlayerState {
        self.shared.0.lock().unwrap().state
    }

    /// Inicia una nueva sesión de lectura; el audio arranca tras un breve prebúfer.
    pub fn begin(&self) -> u64 {
        self.stop();
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap();
        let session = st.session;
        st.pushed_samples = 0;
        st.awaiting_prebuffer = true;
        st.eos_received = false;
        st.state = PlayerState::Playing;
        let volume = st.volume;
        self.played_samples.store(0, Ordering::Release);
        self.active_session.store(session, Ordering::Release);

        let _ = self.cmd_tx.send(AudioCmd::StartSession {
            session,
            volume,
            start_paused: true,
        });

        if self.lead_silence_samples > 0 {
            let silence = vec![0i16; self.lead_silence_samples];
            st.pushed_samples += silence.len() as u64;
            let _ = self.cmd_tx.send(AudioCmd::Append {
                session,
                samples: silence,
                sample_rate: self.sample_rate,
                played_counter: Arc::clone(&self.played_samples),
                session_flag: Arc::clone(&self.active_session),
            });
        }

        cvar.notify_all();
        session
    }

    /// Encola muestras PCM (i16 mono) aplicando contrapresión si hay demasiado audio por delante.
    pub fn push(&self, samples: Vec<i16>, session: u64) -> bool {
        if samples.is_empty() {
            return self.active_session.load(Ordering::Acquire) == session;
        }
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap();
        while st.session == session {
            let played = self.played_samples.load(Ordering::Acquire);
            let queued = st.pushed_samples.saturating_sub(played);
            if queued < self.max_buffer_samples {
                break;
            }
            let (guard, _) = cvar.wait_timeout(st, Duration::from_millis(40)).unwrap();
            st = guard;
        }
        if st.session != session {
            return false;
        }

        st.pushed_samples += samples.len() as u64;
        let pushed_ns = st.pushed_samples * NANOSECONDS / (self.sample_rate as u64);

        let _ = self.cmd_tx.send(AudioCmd::Append {
            session,
            samples,
            sample_rate: self.sample_rate,
            played_counter: Arc::clone(&self.played_samples),
            session_flag: Arc::clone(&self.active_session),
        });

        if st.awaiting_prebuffer && pushed_ns >= PREBUFFER_NS {
            st.awaiting_prebuffer = false;
            if st.state == PlayerState::Playing {
                let _ = self.cmd_tx.send(AudioCmd::Play { session });
            }
        }
        true
    }

    /// Marca el final del flujo de entrada para esta sesión.
    pub fn end_of_stream(&self, session: u64) -> bool {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().unwrap();
        if st.session != session {
            return false;
        }
        st.eos_received = true;
        if st.awaiting_prebuffer {
            st.awaiting_prebuffer = false;
            if st.state == PlayerState::Playing {
                let _ = self.cmd_tx.send(AudioCmd::Play { session });
            }
        }
        let _ = self.cmd_tx.send(AudioCmd::MarkEos { session });
        true
    }

    pub fn pause(&self) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap();
        if st.state != PlayerState::Playing {
            return;
        }
        st.state = PlayerState::Paused;
        let session = st.session;
        let _ = self.cmd_tx.send(AudioCmd::Pause { session });
        cvar.notify_all();
    }

    pub fn resume(&self) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap();
        if st.state != PlayerState::Paused {
            return;
        }
        st.state = PlayerState::Playing;
        let session = st.session;
        if !st.awaiting_prebuffer {
            let _ = self.cmd_tx.send(AudioCmd::Play { session });
        }
        cvar.notify_all();
    }

    pub fn stop(&self) {
        let (lock, cvar) = &*self.shared;
        let mut st = lock.lock().unwrap();
        st.session = st.session.wrapping_add(1);
        st.awaiting_prebuffer = false;
        st.eos_received = false;
        st.state = PlayerState::Idle;
        st.pushed_samples = 0;
        self.active_session.store(st.session, Ordering::Release);
        self.played_samples.store(0, Ordering::Release);
        let _ = self.cmd_tx.send(AudioCmd::Stop);
        cvar.notify_all();
    }

    pub fn position_ns(&self) -> u64 {
        let played = self.played_samples.load(Ordering::Acquire);
        played * NANOSECONDS / (self.sample_rate as u64)
    }

    pub fn set_volume(&self, volume: f32) {
        let clamped = volume.clamp(0.0, 1.0);
        let (lock, _) = &*self.shared;
        lock.lock().unwrap().volume = clamped;
        let _ = self.cmd_tx.send(AudioCmd::SetVolume(clamped));
    }

    pub fn close(&mut self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        self.stop();
        let _ = self.cmd_tx.send(AudioCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.close();
    }
}

fn run_rodio_loop(
    cmd_rx: Receiver<AudioCmd>,
    init_tx: Sender<Result<(), String>>,
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    played_samples: Arc<AtomicU64>,
    active_session: Arc<AtomicU64>,
    event_tx: Sender<PlayerEvent>,
) {
    let Ok((_stream, handle)) = OutputStream::try_default() else {
        let _ = init_tx.send(Err("No se pudo acceder a la salida de audio del sistema".to_string()));
        return;
    };
    let _ = init_tx.send(Ok(()));

    let mut sink: Option<Sink> = None;
    let mut current_session: u64 = 0;
    let mut eos_marked = false;

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(25)) {
            Ok(AudioCmd::Shutdown) => {
                if let Some(s) = sink.take() {
                    s.stop();
                }
                break;
            }
            Ok(AudioCmd::Stop) => {
                eos_marked = false;
                if let Some(s) = sink.take() {
                    s.stop();
                }
            }
            Ok(AudioCmd::StartSession {
                session,
                volume: vol,
                start_paused,
            }) => {
                eos_marked = false;
                current_session = session;
                if let Some(s) = sink.take() {
                    s.stop();
                }
                match Sink::try_new(&handle) {
                    Ok(new_sink) => {
                        new_sink.set_volume(vol);
                        if start_paused {
                            new_sink.pause();
                        }
                        sink = Some(new_sink);
                    }
                    Err(e) => {
                        let _ = event_tx.send(PlayerEvent::Error(format!(
                            "Error creando canal de audio: {e}"
                        )));
                    }
                }
            }
            Ok(AudioCmd::Append {
                session,
                samples,
                sample_rate,
                played_counter,
                session_flag,
            }) => {
                if session == current_session {
                    if let Some(ref s) = sink {
                        s.append(TrackingSource {
                            samples,
                            pos: 0,
                            sample_rate,
                            played_counter,
                            session,
                            active_session: session_flag,
                        });
                    }
                }
            }
            Ok(AudioCmd::Play { session }) => {
                if session == current_session {
                    if let Some(ref s) = sink {
                        s.play();
                    }
                }
            }
            Ok(AudioCmd::Pause { session }) => {
                if session == current_session {
                    if let Some(ref s) = sink {
                        s.pause();
                    }
                }
            }
            Ok(AudioCmd::SetVolume(v)) => {
                if let Some(ref s) = sink {
                    s.set_volume(v);
                }
            }
            Ok(AudioCmd::MarkEos { session }) => {
                if session == current_session {
                    eos_marked = true;
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }

        // Notificar contrapresión y detectar fin de reproducción (EOS)
        let (lock, cvar) = &*shared;
        cvar.notify_all();
        if eos_marked {
            let done = sink.as_ref().is_none_or(|s| s.empty());
            if done {
                let mut st = lock.lock().unwrap();
                if st.session == current_session && st.state != PlayerState::Idle {
                    st.session = st.session.wrapping_add(1);
                    st.state = PlayerState::Idle;
                    st.awaiting_prebuffer = false;
                    st.eos_received = false;
                    active_session.store(st.session, Ordering::Release);
                    played_samples.store(0, Ordering::Release);
                    eos_marked = false;
                    drop(st);
                    if let Some(s) = sink.take() {
                        s.stop();
                    }
                    let _ = event_tx.send(PlayerEvent::Finished);
                } else {
                    eos_marked = false;
                }
            }
        }
    }
}

/// Bucle simulado en tiempo real para pruebas en entornos headless sin hardware de audio.
fn run_headless_loop(
    cmd_rx: Receiver<AudioCmd>,
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    played_samples: Arc<AtomicU64>,
    event_tx: Sender<PlayerEvent>,
    sample_rate: u32,
) {
    let mut current_session: u64 = 0;
    let mut queued_total: u64 = 0;
    let mut played: u64 = 0;
    let mut playing = false;
    let mut eos_marked = false;
    let mut last_tick = Instant::now();

    loop {
        let now = Instant::now();
        let dt = now.duration_since(last_tick);
        last_tick = now;

        if playing && played < queued_total {
            let advance = (dt.as_secs_f64() * sample_rate as f64).round() as u64;
            played = (played + advance).min(queued_total);
            played_samples.store(played, Ordering::Release);
            shared.1.notify_all();
        }

        if eos_marked && playing && played >= queued_total {
            let mut st = shared.0.lock().unwrap();
            if st.session == current_session && st.state != PlayerState::Idle {
                st.session = st.session.wrapping_add(1);
                st.state = PlayerState::Idle;
                st.awaiting_prebuffer = false;
                st.eos_received = false;
                eos_marked = false;
                playing = false;
                drop(st);
                let _ = event_tx.send(PlayerEvent::Finished);
            }
        }

        match cmd_rx.recv_timeout(Duration::from_millis(10)) {
            Ok(AudioCmd::Shutdown) => break,
            Ok(AudioCmd::Stop) => {
                playing = false;
                eos_marked = false;
                queued_total = 0;
                played = 0;
            }
            Ok(AudioCmd::StartSession {
                session,
                start_paused,
                ..
            }) => {
                current_session = session;
                queued_total = 0;
                played = 0;
                eos_marked = false;
                playing = !start_paused;
                last_tick = Instant::now();
            }
            Ok(AudioCmd::Append {
                session, samples, ..
            }) => {
                if session == current_session {
                    queued_total += samples.len() as u64;
                }
            }
            Ok(AudioCmd::Play { session }) => {
                if session == current_session {
                    playing = true;
                    last_tick = Instant::now();
                }
            }
            Ok(AudioCmd::Pause { session }) => {
                if session == current_session {
                    playing = false;
                }
            }
            Ok(AudioCmd::MarkEos { session }) => {
                if session == current_session {
                    eos_marked = true;
                }
            }
            Ok(AudioCmd::SetVolume(_)) => {}
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_RATE: u32 = 22050;

    fn silence(seconds: f64) -> Vec<i16> {
        vec![0i16; (TEST_RATE as f64 * seconds) as usize]
    }

    #[test]
    fn all_audio_finishes_and_returns_to_idle() {
        let (tx, rx) = unbounded();
        let mut player = Player::new_headless(TEST_RATE, tx, 5.0, 0.0).unwrap();
        let session = player.begin();
        for _ in 0..4 {
            assert!(player.push(silence(0.1), session));
        }
        assert!(player.end_of_stream(session));
        let ev = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(ev, PlayerEvent::Finished));
        assert_eq!(player.state(), PlayerState::Idle);
        player.close();
    }

    #[test]
    fn pause_holds_position_and_resume_finishes() {
        let (tx, rx) = unbounded();
        let mut player = Player::new_headless(TEST_RATE, tx, 5.0, 0.0).unwrap();
        let session = player.begin();
        assert!(player.push(silence(0.8), session));
        assert!(player.end_of_stream(session));
        thread::sleep(Duration::from_millis(200));
        player.pause();
        thread::sleep(Duration::from_millis(40));
        let held = player.position_ns();
        assert!(held > 0);
        thread::sleep(Duration::from_millis(250));
        let after = player.position_ns();
        assert!(after.abs_diff(held) < 40_000_000);
        assert_eq!(player.state(), PlayerState::Paused);
        player.resume();
        let ev = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(ev, PlayerEvent::Finished));
        player.close();
    }

    #[test]
    fn stop_releases_blocked_producer_and_rejects_old_session() {
        let (tx, _rx) = unbounded();
        let player = Arc::new(Player::new_headless(TEST_RATE, tx, 0.5, 0.0).unwrap());
        let session = player.begin();
        player.pause();

        let p2 = Arc::clone(&player);
        let producer = thread::spawn(move || {
            let mut pushes = 0usize;
            while p2.push(silence(0.4), session) {
                pushes += 1;
            }
            pushes
        });

        thread::sleep(Duration::from_millis(200));
        player.stop();
        let pushes = producer.join().unwrap();
        assert!(pushes <= 4);
        assert!(!player.end_of_stream(session));
    }
}
