//! Estimativa de quem falou ("eu" no microfone x "eles" no áudio do sistema).
//!
//! O Meetily mixa microfone e sistema antes do VAD e do STT, então a transcrição
//! chega sem origem. Aqui o pipeline só informa a energia de cada canal por janela
//! (antes da mixagem) e, quando o VAD fecha um segmento de fala, guardamos qual canal
//! dominou aquele intervalo. O copiloto busca o rótulo pelo início do segmento.
//!
//! É uma estimativa: sem fone, o microfone também capta o som das caixas, e quando
//! nenhum canal domina o segmento fica sem rótulo. O áudio gravado e o áudio enviado
//! ao STT não mudam.

use once_cell::sync::Lazy;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

/// Quanto um canal precisa superar o outro, em energia, para levar o rótulo (~4,8 dB).
const DOMINANCE: f64 = 3.0;
/// Histórico de janelas mantido; cobre segmentos longos de fala contínua.
const KEEP_MS: f64 = 600_000.0;
/// Abaixo disso é silêncio digital: não rotula.
const MIN_ENERGY: f64 = 1e-9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    Microphone,
    System,
}

impl Speaker {
    pub fn label(self) -> &'static str {
        match self {
            Speaker::Microphone => "eu",
            Speaker::System => "eles",
        }
    }
}

struct Window {
    start_ms: f64,
    end_ms: f64,
    microphone: f64,
    system: f64,
}

/// Acompanha a energia de cada canal na mesma linha do tempo do VAD
/// (milissegundos desde o início do stream entregue a ele).
pub struct EnergyTracker {
    sample_rate: f64,
    fed_samples: u64,
    windows: VecDeque<Window>,
}

fn energy(samples: &[f32]) -> f64 {
    samples.iter().map(|s| f64::from(*s) * f64::from(*s)).sum()
}

impl EnergyTracker {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate.max(1)),
            fed_samples: 0,
            windows: VecDeque::new(),
        }
    }

    /// Chamar uma vez para cada janela entregue ao VAD, na mesma ordem.
    pub fn push(&mut self, microphone: &[f32], system: &[f32]) {
        let len = microphone.len().max(system.len());
        if len == 0 {
            return;
        }
        let start_ms = self.fed_samples as f64 * 1000.0 / self.sample_rate;
        self.fed_samples += len as u64;
        let end_ms = self.fed_samples as f64 * 1000.0 / self.sample_rate;
        self.windows.push_back(Window {
            start_ms,
            end_ms,
            microphone: energy(microphone),
            system: energy(system),
        });
        while self
            .windows
            .front()
            .is_some_and(|oldest| oldest.end_ms < end_ms - KEEP_MS)
        {
            self.windows.pop_front();
        }
    }

    /// Canal que dominou o intervalo, ou `None` quando nenhum domina com folga.
    pub fn dominant(&self, start_ms: f64, end_ms: f64) -> Option<Speaker> {
        let (mut microphone, mut system) = (0.0f64, 0.0f64);
        for window in &self.windows {
            if window.end_ms > start_ms && window.start_ms < end_ms {
                microphone += window.microphone;
                system += window.system;
            }
        }
        if microphone + system < MIN_ENERGY {
            None
        } else if microphone >= system * DOMINANCE {
            Some(Speaker::Microphone)
        } else if system >= microphone * DOMINANCE {
            Some(Speaker::System)
        } else {
            None
        }
    }

    /// Guarda o rótulo do segmento de fala que o VAD acabou de fechar.
    pub fn tag_segment(&self, start_ms: f64, end_ms: f64) {
        if let Some(speaker) = self.dominant(start_ms, end_ms) {
            LABELS.lock().unwrap().insert(start_ms.round() as i64, speaker);
        }
    }
}

/// Rótulos pendentes, pela posição de início do segmento em milissegundos.
static LABELS: Lazy<Mutex<BTreeMap<i64, Speaker>>> = Lazy::new(|| Mutex::new(BTreeMap::new()));

/// Nova gravação: a linha do tempo recomeça do zero.
pub fn clear_labels() {
    LABELS.lock().unwrap().clear();
}

/// Rótulo do trecho transcrito que começa em `audio_start_secs` (consome o rótulo).
pub fn take_label(audio_start_secs: f64) -> Option<Speaker> {
    let key = (audio_start_secs * 1000.0).round() as i64;
    LABELS.lock().unwrap().remove(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    /// 100 ms de áudio com amplitude constante.
    fn tone(amplitude: f32) -> Vec<f32> {
        vec![amplitude; 4_800]
    }

    #[test]
    fn cada_trecho_leva_o_canal_que_dominou_o_seu_intervalo() {
        let mut tracker = EnergyTracker::new(RATE);
        for _ in 0..10 {
            tracker.push(&tone(0.3), &tone(0.01)); // 0 a 1 s: eu falando
        }
        for _ in 0..10 {
            tracker.push(&tone(0.01), &tone(0.3)); // 1 a 2 s: eles falando
        }
        assert_eq!(tracker.dominant(0.0, 1000.0), Some(Speaker::Microphone));
        assert_eq!(tracker.dominant(1000.0, 2000.0), Some(Speaker::System));
        assert_eq!(Speaker::Microphone.label(), "eu");
        assert_eq!(Speaker::System.label(), "eles");
    }

    #[test]
    fn sem_canal_dominante_ou_em_silencio_fica_sem_rotulo() {
        let mut tracker = EnergyTracker::new(RATE);
        for _ in 0..10 {
            tracker.push(&tone(0.3), &tone(0.25)); // os dois falando (ou eco das caixas)
        }
        for _ in 0..10 {
            tracker.push(&tone(0.0), &tone(0.0));
        }
        assert_eq!(tracker.dominant(0.0, 1000.0), None);
        assert_eq!(tracker.dominant(1000.0, 2000.0), None);
        assert_eq!(tracker.dominant(5000.0, 6000.0), None); // intervalo sem janelas
    }

    #[test]
    fn janela_com_um_canal_vazio_ainda_avanca_a_linha_do_tempo() {
        let mut tracker = EnergyTracker::new(RATE);
        tracker.push(&[], &tone(0.3)); // sistema sozinho, microfone sem amostras
        tracker.push(&tone(0.3), &[]);
        assert_eq!(tracker.dominant(0.0, 100.0), Some(Speaker::System));
        assert_eq!(tracker.dominant(100.0, 200.0), Some(Speaker::Microphone));
    }

    #[test]
    fn rotulo_e_encontrado_pelo_inicio_do_trecho_e_consumido() {
        clear_labels();
        let mut tracker = EnergyTracker::new(RATE);
        for _ in 0..30 {
            tracker.push(&tone(0.01), &tone(0.3));
        }
        // O pipeline manda o início ao STT em segundos (start_ms / 1000).
        tracker.tag_segment(1230.0, 2890.0);
        assert_eq!(take_label(1230.0 / 1000.0), Some(Speaker::System));
        assert_eq!(take_label(1230.0 / 1000.0), None);
        assert_eq!(take_label(7.0), None);
    }
}
