//! Limite de tamanho dos trechos de fala enviados ao reconhecedor.
//!
//! O VAD só fecha um trecho quando a fala para. Em fala contínua o trecho pode passar
//! de 30 s, e o Whisper do app perde conteúdo acima disso (medido: um trecho de 36 s
//! voltou com uma frase só). Aqui o trecho longo é cortado em partes de até ~25 s, no
//! ponto mais silencioso perto de cada fronteira, para não partir palavra ao meio.

use crate::audio::vad::SpeechSegment;

const SAMPLE_RATE: usize = 16_000;
/// Tamanho máximo de cada parte.
const MAX_LEN: usize = 25 * SAMPLE_RATE;
/// Quanto antes da fronteira procuramos o ponto de corte.
const SEARCH: usize = 3 * SAMPLE_RATE;
/// Janela de energia usada para achar o silêncio (100 ms).
const FRAME: usize = SAMPLE_RATE / 10;
/// Sobra menor que isso fica junto da última parte em vez de virar um trecho minúsculo.
const MIN_TAIL: usize = 2 * SAMPLE_RATE;

/// Posições de corte para `samples`; vazio quando o trecho já cabe.
fn cut_points(samples: &[f32]) -> Vec<usize> {
    let mut cuts = Vec::new();
    let mut start = 0;
    while samples.len() - start > MAX_LEN + MIN_TAIL {
        let limit = start + MAX_LEN;
        let mut best = (f64::MAX, limit);
        let mut frame_start = limit - SEARCH;
        while frame_start + FRAME <= limit {
            let energy: f64 = samples[frame_start..frame_start + FRAME]
                .iter()
                .map(|s| f64::from(*s) * f64::from(*s))
                .sum();
            if energy < best.0 {
                best = (energy, frame_start + FRAME / 2);
            }
            frame_start += FRAME / 2;
        }
        cuts.push(best.1);
        start = best.1;
    }
    cuts
}

/// Devolve os trechos com os longos cortados; os tempos continuam contíguos.
pub fn split_long(segments: impl IntoIterator<Item = SpeechSegment>) -> Vec<SpeechSegment> {
    let mut out = Vec::new();
    for segment in segments {
        let cuts = cut_points(&segment.samples);
        if cuts.is_empty() {
            out.push(segment);
            continue;
        }
        let ms = |sample: usize| segment.start_timestamp_ms + sample as f64 * 1000.0 / SAMPLE_RATE as f64;
        let mut start = 0;
        for end in cuts.iter().copied().chain([segment.samples.len()]) {
            out.push(SpeechSegment {
                samples: segment.samples[start..end].to_vec(),
                start_timestamp_ms: ms(start),
                end_timestamp_ms: if end == segment.samples.len() { segment.end_timestamp_ms } else { ms(end) },
                confidence: segment.confidence,
            });
            start = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(samples: Vec<f32>, start_ms: f64) -> SpeechSegment {
        let end = start_ms + samples.len() as f64 * 1000.0 / SAMPLE_RATE as f64;
        SpeechSegment { samples, start_timestamp_ms: start_ms, end_timestamp_ms: end, confidence: 0.9 }
    }

    #[test]
    fn trecho_que_cabe_passa_sem_mudar() {
        let out = split_long(vec![segment(vec![0.2; 20 * SAMPLE_RATE], 5_000.0)]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].samples.len(), 20 * SAMPLE_RATE);
        assert_eq!(out[0].start_timestamp_ms, 5_000.0);
        assert_eq!(out[0].end_timestamp_ms, 25_000.0);
    }

    #[test]
    fn trecho_longo_e_cortado_na_pausa_e_nada_se_perde() {
        // 60 s de fala com uma pausa de 300 ms aos 23,5 s.
        let mut samples = vec![0.3f32; 60 * SAMPLE_RATE];
        let pause = 23 * SAMPLE_RATE + SAMPLE_RATE / 2;
        for sample in &mut samples[pause..pause + 4_800] {
            *sample = 0.0;
        }
        let out = split_long(vec![segment(samples, 10_000.0)]);

        assert!(out.len() >= 3, "{} partes", out.len());
        // Cabem no limite do Whisper (30 s), com folga.
        assert!(out.iter().all(|s| s.samples.len() <= MAX_LEN + MIN_TAIL));
        // O primeiro corte cai dentro da pausa.
        let first_cut = out[0].samples.len();
        assert!((pause..pause + 4_800).contains(&first_cut), "corte em {first_cut}");
        // Nenhuma amostra perdida e tempos contíguos até o fim original.
        assert_eq!(out.iter().map(|s| s.samples.len()).sum::<usize>(), 60 * SAMPLE_RATE);
        assert_eq!(out[0].start_timestamp_ms, 10_000.0);
        for pair in out.windows(2) {
            assert_eq!(pair[0].end_timestamp_ms, pair[1].start_timestamp_ms);
        }
        assert_eq!(out.last().unwrap().end_timestamp_ms, 70_000.0);
    }

    #[test]
    fn sobra_pequena_fica_com_a_ultima_parte() {
        // 26 s: cortar deixaria 1 s solto; melhor mandar inteiro (ainda abaixo de 30 s).
        let out = split_long(vec![segment(vec![0.3; 26 * SAMPLE_RATE], 0.0)]);
        assert_eq!(out.len(), 1);
    }
}
