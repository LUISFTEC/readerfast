//! Segmentación inteligente de texto en español/inglés para lectura continua
//! con soporte de abreviaturas, agrupación de frases cortas y estadísticas.

use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

pub const MIN_GROUP_CHARS: usize = 80;
pub const WORDS_PER_MINUTE: f64 = 155.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    /// Offset en bytes UTF-8 del inicio del contenido no vacío en el texto original.
    pub start: usize,
    /// Offset en bytes UTF-8 del fin del contenido no vacío en el texto original.
    pub end: usize,
}

fn abbreviations() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "dr", "dra", "sr", "sra", "srta", "ud", "uds", "vd", "vds", "lic", "ing", "arq",
            "prof", "profa", "mtro", "mtra", "gral", "cap", "cnel", "tte", "sto", "sta", "av",
            "avda", "núm", "pág", "págs", "vol", "fig", "ej", "etc", "aprox", "tel", "ext",
            "dpto", "depto", "cía", "vs",
        ]
        .into_iter()
        .collect()
    })
}

fn boundary_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"[.!?…]+["'»”)\]]*\s+|\n\s*\n"#).expect("boundary regex"))
}

fn blank_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\n\s*\n").expect("blank line regex"))
}

fn last_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\w+)$").expect("last word regex"))
}

fn word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\S+").expect("word regex"))
}

fn floor_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn is_abbreviation(text: &str, seg_start: usize, m: regex::Match<'_>) -> bool {
    if !text[m.start()..].starts_with('.') || blank_line_re().is_match(m.as_str()) {
        return false;
    }
    let window_start = floor_char_boundary(text, m.start().saturating_sub(24).max(seg_start));
    let slice = &text[window_start..m.start()];
    let Some(caps) = last_word_re().captures(slice) else {
        return false;
    };
    let token = caps[1].to_lowercase();
    if abbreviations().contains(token.as_str()) {
        return true;
    }
    let mut chars = token.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if c.is_alphabetic())
}

/// Divide el texto en frases respetando abreviaturas y agrupando frases cortas
/// dentro del mismo párrafo para que la lectura suene natural y continua.
pub fn segment_text(text: &str) -> Vec<Segment> {
    let mut raw_segments = Vec::new();

    let push_piece = |raw: &mut Vec<Segment>, start: usize, end: usize| {
        if start >= end {
            return;
        }
        let piece = &text[start..end];
        let trimmed_start = piece.trim_start();
        if trimmed_start.is_empty() {
            return;
        }
        let left_ws = piece.len() - trimmed_start.len();
        let right_len = piece.trim_end().len();
        raw.push(Segment {
            text: piece.to_string(),
            start: start + left_ws,
            end: start + right_len,
        });
    };

    let mut start = 0usize;
    for m in boundary_re().find_iter(text) {
        if is_abbreviation(text, start, m) {
            continue;
        }
        push_piece(&mut raw_segments, start, m.end());
        start = m.end();
    }
    push_piece(&mut raw_segments, start, text.len());

    group_short_segments(raw_segments)
}

fn group_short_segments(segments: Vec<Segment>) -> Vec<Segment> {
    let mut grouped: Vec<Segment> = Vec::with_capacity(segments.len());
    for segment in segments {
        let should_merge = grouped.last().is_some_and(|prev| {
            prev.text.trim().chars().count() < MIN_GROUP_CHARS
                && !blank_line_re().is_match(&prev.text)
        });
        if should_merge {
            if let Some(prev) = grouped.last_mut() {
                prev.text.push_str(&segment.text);
                prev.end = segment.end;
            }
        } else {
            grouped.push(segment);
        }
    }
    grouped
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextStats {
    pub words: usize,
    pub sentences: usize,
    pub eta_label: String,
}

/// Calcula palabras, frases y duración estimada de lectura a la velocidad dada.
pub fn compute_text_stats(text: &str, speed: f32) -> TextStats {
    let words = word_re().find_iter(text).count();
    if words == 0 {
        return TextStats {
            words: 0,
            sentences: 0,
            eta_label: "0 s".to_string(),
        };
    }
    let sentences = segment_text(text).len();
    let effective_wpm = (WORDS_PER_MINUTE * (speed as f64).max(0.5)).max(60.0);
    let total_seconds = (((words as f64) / effective_wpm) * 60.0).round().max(1.0) as u64;
    let eta_label = if total_seconds < 60 {
        format!("~{total_seconds} s")
    } else {
        let minutes = total_seconds / 60;
        let seconds = total_seconds % 60;
        format!("~{minutes} min {seconds:02} s")
    };
    TextStats {
        words,
        sentences,
        eta_label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_spanish_abbreviations() {
        let text = "El Dr. García visitó la Av. Reforma hoy. Todo salió muy bien en la reunión de trabajo con todo el equipo presente.";
        let segs = segment_text(text);
        assert!(segs[0].text.contains("Dr. García"));
        assert!(segs[0].text.contains("Av. Reforma"));
        assert_eq!(&text[segs[0].start..segs[0].end], segs[0].text.trim());
    }

    #[test]
    fn groups_short_segments_within_paragraph_but_not_across_blank_lines() {
        let text = "Hola.\n\nSegundo párrafo corto.";
        let segs = segment_text(text);
        assert_eq!(segs.len(), 2);
        assert_eq!(&text[segs[0].start..segs[0].end], "Hola.");
        assert_eq!(&text[segs[1].start..segs[1].end], "Segundo párrafo corto.");
    }

    #[test]
    fn stats_calculation() {
        let stats = compute_text_stats("Una frase de prueba. Otra frase más.", 1.0);
        assert_eq!(stats.words, 7);
        assert!(stats.sentences >= 1);
        assert!(stats.eta_label.ends_with('s'));
    }
}
