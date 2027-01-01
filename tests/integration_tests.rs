use crossbeam_channel::unbounded;
use readerfast::assets::{default_model_path, find_piper_binary, list_available_voices};
use readerfast::engine::{EngineEvent, PiperEngine};
use readerfast::extractor::{clean_extracted_text, extract_text_from_file, normalize_for_speech};
use readerfast::player::{Player, PlayerEvent};
use readerfast::segmenter::{compute_text_stats, segment_text};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn end_to_end_text_pipeline_segmentation_and_cleaning() {
    let raw = "CAPÍTULO 1\n\
               El Dr. García compró 30% más equipos.\n\
               Esta es una prueba de ren-\n\
               dimiento en Rust.\n\
               42\n\n\
               Visita https://ejemplo.com para más info.";
    let cleaned = clean_extracted_text(raw);
    assert!(cleaned.contains("rendimiento en Rust."));
    assert!(!cleaned.contains("\n42\n"));

    let segs = segment_text(&cleaned);
    assert!(segs.len() >= 2);
    for seg in &segs {
        assert!(cleaned.is_char_boundary(seg.start));
        assert!(cleaned.is_char_boundary(seg.end));
        assert_eq!(&cleaned[seg.start..seg.end], seg.text.trim());
    }

    let spoken = normalize_for_speech(&cleaned);
    assert!(spoken.contains("30 por ciento"));
    assert!(spoken.contains("enlace web"));

    let stats = compute_text_stats(&cleaned, 1.25);
    assert!(stats.words >= 15);
}

#[test]
fn extract_from_temp_markdown_file() {
    let tmp = tempfile::Builder::new().suffix(".md").tempfile().unwrap();
    std::fs::write(tmp.path(), "# Título\n\nHola mun-\ndo desde Rust.").unwrap();
    let text = extract_text_from_file(tmp.path(), |_| {}).unwrap();
    assert!(text.contains("Hola mundo desde Rust."));
}

#[test]
fn piper_engine_real_synthesis_and_cancel_when_available() {
    if find_piper_binary().is_none() || list_available_voices().is_empty() {
        eprintln!("Skipping real Piper test (piper binary or voice not installed in CI environment)");
        return;
    }

    let (eng_tx, eng_rx) = unbounded();
    let mut engine = PiperEngine::new(eng_tx);
    engine.load(default_model_path());

    let ev = eng_rx
        .recv_timeout(Duration::from_secs(15))
        .expect("voice ready event");
    let sample_rate = match ev {
        EngineEvent::VoiceReady { sample_rate, .. } => sample_rate,
        other => panic!("unexpected engine event: {other:?}"),
    };
    assert!(sample_rate >= 16000);

    let (pl_tx, pl_rx) = unbounded();
    let player = Arc::new(Player::new_headless(sample_rate, pl_tx, 10.0, 0.0).unwrap());
    let session = player.begin();

    let total_samples = Arc::new(AtomicUsize::new(0));
    let total_clone = Arc::clone(&total_samples);
    let p_chunk = Arc::clone(&player);
    let p_end = Arc::clone(&player);

    let started = Instant::now();
    engine.speak(
        "Hola mundo desde ReaderFast en Rust. La velocidad es excelente.".to_string(),
        move |samples| {
            total_clone.fetch_add(samples.len(), Ordering::Relaxed);
            p_chunk.push(samples, session)
        },
        move || {
            let _ = p_end.end_of_stream(session);
        },
    );

    let pl_ev = pl_rx
        .recv_timeout(Duration::from_secs(15))
        .expect("player finished");
    assert!(matches!(pl_ev, PlayerEvent::Finished));
    let samples = total_samples.load(Ordering::Relaxed);
    assert!(samples > sample_rate as usize, "expected >1s of audio, got {samples}");
    eprintln!(
        "Synthesized {:.2}s of audio and completed playback in {:.2}s",
        samples as f64 / sample_rate as f64,
        started.elapsed().as_secs_f64()
    );

    engine.close();
}
