//! Ditado: grava o microfone fora de uma gravação de reunião e transcreve com o mesmo
//! motor local que o app usa (Whisper ou Parakeet). O áudio não sai da máquina e não é
//! salvo em disco.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use once_cell::sync::Lazy;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tauri::AppHandle;

/// Ditado mais longo que isso para sozinho.
const MAX_SECONDS: usize = 300;

struct Dictation {
    stop: mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
    samples: Arc<Mutex<Vec<f32>>>,
    rate: u32,
}

static DICTATION: Lazy<Mutex<Option<Dictation>>> = Lazy::new(|| Mutex::new(None));

pub fn running() -> bool {
    DICTATION.lock().unwrap().is_some()
}

fn push_mono(buffer: &Mutex<Vec<f32>>, level: &AtomicU32, data: &[f32], channels: usize) {
    let channels = channels.max(1);
    let mut sum = 0.0f32;
    let mut frames = 0usize;
    let mut buffer = buffer.lock().unwrap();
    for frame in data.chunks(channels) {
        let sample = frame.iter().sum::<f32>() / frame.len() as f32;
        sum += sample * sample;
        frames += 1;
        buffer.push(sample);
    }
    if frames > 0 {
        level.store((sum / frames as f32).sqrt().to_bits(), Ordering::Relaxed);
    }
}

/// Começa a gravar o microfone padrão. `on_level` recebe o volume (0..1) a cada ~150 ms.
pub fn start<F>(on_level: F) -> Result<(), String>
where
    F: Fn(f32) + Send + 'static,
{
    let mut slot = DICTATION.lock().unwrap();
    if slot.is_some() {
        return Err("O ditado já está gravando.".into());
    }
    let samples = Arc::new(Mutex::new(Vec::new()));
    let (stop, stop_rx) = mpsc::channel::<()>();
    let (ready, ready_rx) = mpsc::channel::<Result<u32, String>>();
    let buffer = samples.clone();

    // O stream do cpal não é Send: vive numa thread só dele até o pedido de parar.
    let thread = std::thread::spawn(move || {
        let level = Arc::new(AtomicU32::new(0));
        let opened = (|| -> Result<(cpal::Stream, u32), String> {
            let device = cpal::default_host()
                .default_input_device()
                .ok_or("Nenhum microfone disponível.")?;
            let config = device.default_input_config().map_err(|e| e.to_string())?;
            let rate = config.sample_rate().0;
            let channels = config.channels() as usize;
            let on_error = |error| log::warn!("Copiloto: erro no ditado: {}", error);
            let stream = match config.sample_format() {
                cpal::SampleFormat::F32 => {
                    let (buffer, level) = (buffer.clone(), level.clone());
                    device.build_input_stream(
                        &config.into(),
                        move |data: &[f32], _: &cpal::InputCallbackInfo| push_mono(&buffer, &level, data, channels),
                        on_error,
                        None,
                    )
                }
                cpal::SampleFormat::I16 => {
                    let (buffer, level) = (buffer.clone(), level.clone());
                    device.build_input_stream(
                        &config.into(),
                        move |data: &[i16], _: &cpal::InputCallbackInfo| {
                            let data: Vec<f32> = data.iter().map(|s| *s as f32 / i16::MAX as f32).collect();
                            push_mono(&buffer, &level, &data, channels)
                        },
                        on_error,
                        None,
                    )
                }
                other => return Err(format!("Formato de áudio do microfone não suportado: {other:?}")),
            }
            .map_err(|e| e.to_string())?;
            stream.play().map_err(|e| e.to_string())?;
            Ok((stream, rate))
        })();
        let (stream, rate) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        let _ = ready.send(Ok(rate));
        loop {
            match stop_rx.recv_timeout(Duration::from_millis(150)) {
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    on_level(f32::from_bits(level.load(Ordering::Relaxed)));
                    if buffer.lock().unwrap().len() > MAX_SECONDS * rate as usize {
                        break;
                    }
                }
                _ => break,
            }
        }
        drop(stream);
    });

    let rate = ready_rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "O microfone não respondeu.".to_string())??;
    *slot = Some(Dictation { stop, thread, samples, rate });
    Ok(())
}

/// Para de gravar e devolve o áudio em 16 kHz mono.
fn stop_recording() -> Result<Vec<f32>, String> {
    let dictation = DICTATION.lock().unwrap().take().ok_or("O ditado não está gravando.")?;
    let _ = dictation.stop.send(());
    let _ = dictation.thread.join();
    let samples = std::mem::take(&mut *dictation.samples.lock().unwrap());
    if samples.len() < dictation.rate as usize / 2 {
        return Err("Gravação curta demais.".into());
    }
    Ok(crate::audio::audio_processing::resample_audio(&samples, dictation.rate, 16_000))
}

/// Para o ditado e transcreve com o motor configurado no app.
pub async fn stop_and_transcribe(app: &AppHandle) -> Result<String, String> {
    use crate::audio::transcription::engine::TranscriptionEngine;

    let audio = tauri::async_runtime::spawn_blocking(stop_recording)
        .await
        .map_err(|e| e.to_string())??;
    let seconds = audio.len() as f64 / 16_000.0;
    let segment = crate::audio::vad::SpeechSegment {
        samples: audio,
        start_timestamp_ms: 0.0,
        end_timestamp_ms: seconds * 1000.0,
        confidence: 1.0,
    };
    let engine = crate::audio::transcription::engine::get_or_init_transcription_engine(app).await?;
    let language = crate::get_language_preference_internal();
    let mut parts = Vec::new();
    for piece in super::segments::split_long(vec![segment]) {
        let text = match &engine {
            TranscriptionEngine::Whisper(engine) => engine
                .transcribe_audio_with_confidence(piece.samples, language.clone())
                .await
                .map(|(text, _, _)| text)
                .map_err(|e| e.to_string()),
            TranscriptionEngine::Parakeet(engine) => {
                engine.transcribe_audio(piece.samples).await.map_err(|e| e.to_string())
            }
            TranscriptionEngine::Provider(provider) => provider
                .transcribe(piece.samples, language.clone())
                .await
                .map(|result| result.text)
                .map_err(|e| e.to_string()),
        }?;
        if !text.trim().is_empty() {
            parts.push(text.trim().to_string());
        }
    }
    log::info!("Copiloto: ditado de {:.0}s transcrito", seconds);
    if parts.is_empty() {
        return Err("Não entendi nada no áudio.".into());
    }
    Ok(parts.join(" "))
}
