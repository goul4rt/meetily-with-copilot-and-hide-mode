// Core Audio implementation for macOS system audio capture

#[cfg(target_os = "macos")]
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use anyhow::Result;
use futures_util::Stream;
use ringbuf::{
    traits::{Consumer, Producer, Split},
    HeapCons, HeapProd, HeapRb,
};
use log::{error, info, warn};

/// Ring buffer capacity in f32 samples (~10.9s at 48kHz, ~2 MB).
/// Sized generously so transient OS/scheduler/CoreAudio stalls never drop audio.
#[cfg(target_os = "macos")]
const CORE_AUDIO_RING_BUFFER_SAMPLES: usize = 1024 * 512;

#[cfg(target_os = "macos")]
use cidre::{arc, av, cat, cf, core_audio as ca, os};

/// Waker state for async polling
struct WakerState {
    waker: Option<Waker>,
    has_data: bool,
}

/// Core Audio speaker input using aggregate device + tap
#[cfg(target_os = "macos")]
pub struct CoreAudioCapture {
    tap: ca::TapGuard,
    agg_desc: arc::Retained<cf::DictionaryOf<cf::String, cf::Type>>,
}

/// Core Audio stream that produces audio samples
#[cfg(target_os = "macos")]
pub struct CoreAudioStream {
    consumer: HeapCons<f32>,
    _device: ca::hardware::StartedDevice<ca::AggregateDevice>,
    _ctx: Box<AudioContext>,
    _tap: ca::TapGuard,
    waker_state: Arc<Mutex<WakerState>>,
    current_sample_rate: Arc<AtomicU32>,
}

/// Audio processing context
#[cfg(target_os = "macos")]
struct AudioContext {
    format: arc::R<av::AudioFormat>,
    producer: HeapProd<f32>,
    waker_state: Arc<Mutex<WakerState>>,
    current_sample_rate: Arc<AtomicU32>,
    dropped_samples: Arc<AtomicU64>,
    drop_events: Arc<AtomicU64>,
    should_terminate: Arc<AtomicBool>,
}

#[cfg(target_os = "macos")]
impl CoreAudioCapture {
    /// Create a new Core Audio capture for system audio
    pub fn new() -> Result<Self> {
        info!("🎙️ CoreAudio: Starting Core Audio capture initialization...");

        // Note: Audio Capture permission (NSAudioCaptureUsageDescription) is required for macOS 14.4+
        // The permission dialog is automatically triggered when creating the Core Audio tap.
        // If permission is denied, the tap will return silence (all zeros).

        // Get default output device
        info!("🎙️ CoreAudio: Getting default output device...");
        let output_device = ca::System::default_output_device()
            .map_err(|e| {
                error!("❌ CoreAudio: Failed to get default output device: {:?}", e);
                anyhow::anyhow!("Failed to get default output device: {:?}", e)
            })?;

        info!("✅ CoreAudio: Got default output device");

        let output_uid = output_device.uid()
            .map_err(|e| {
                error!("❌ CoreAudio: Failed to get device UID: {:?}", e);
                anyhow::anyhow!("Failed to get device UID: {:?}", e)
            })?;

        // Get device name for better debugging
        let device_name = output_device.name().unwrap_or_else(|_| cf::String::from_str("Unknown"));
        info!("✅ CoreAudio: Default output device: '{}' (UID: {:?})", device_name, output_uid);

        // IMPORTANT: We do NOT create a sub_device dictionary here
        // When using a tap, the tap provides all the audio we need
        // Including both the tap AND the device creates duplicate audio (echo issue)

        // Create process tap with mono global tap, excluding no processes
        // Note: Mono tap is more reliable for system audio capture on macOS
        info!("🎙️ CoreAudio: Creating process tap (global mono tap)...");
        let tap_desc = ca::TapDesc::with_mono_global_tap_excluding_processes(&cidre::ns::Array::new());
        let tap = tap_desc.create_process_tap()
            .map_err(|e| {
                error!("❌ CoreAudio: Failed to create process tap: {:?}", e);
                anyhow::anyhow!("Failed to create process tap: {:?}", e)
            })?;

        // Get tap information
        let tap_uid = tap.uid().unwrap_or_else(|_| cf::Uuid::new().to_cf_string());
        let tap_asbd = tap.asbd();

        match tap_asbd {
            Ok(asbd) => {
                info!("✅ CoreAudio: Process tap created - UID: {:?}", tap_uid);
                info!("📊 CoreAudio: Tap format - sample_rate: {} Hz, channels: {}",
                      asbd.sample_rate, asbd.channels_per_frame);
            }
            Err(e) => {
                warn!("⚠️ CoreAudio: Tap created but couldn't get format info: {:?}", e);
            }
        }

        // Create sub-tap dictionary
        let sub_tap = cf::DictionaryOf::with_keys_values(
            &[ca::sub_device_keys::uid()],
            &[tap.uid().unwrap().as_type_ref()],
        );

        // Create aggregate device descriptor
        // CRITICAL FIX: Use ONLY the tap, NOT the output device + tap
        // Previous configuration included both sub_device_list (output device) and tap_list (tap of same device)
        // This caused duplicate audio capture, resulting in echo (YouTube audio appeared twice)
        // The tap alone provides all the system audio we need
        let agg_desc = cf::DictionaryOf::with_keys_values(
            &[
                ca::aggregate_device_keys::is_private(),
                ca::aggregate_device_keys::is_stacked(),
                ca::aggregate_device_keys::tap_auto_start(),
                ca::aggregate_device_keys::name(),
                ca::aggregate_device_keys::main_sub_device(),
                ca::aggregate_device_keys::uid(),
                // REMOVED: sub_device_list (was causing duplicate audio)
                ca::aggregate_device_keys::tap_list(),
            ],
            &[
                cf::Boolean::value_true().as_type_ref(),
                cf::Boolean::value_false(),
                cf::Boolean::value_true(),
                cf::str!(c"meetily-audio-tap").as_type_ref(),
                &output_uid,
                &cf::Uuid::new().to_cf_string(),
                // REMOVED: sub_device array (was causing echo)
                &cf::ArrayOf::from_slice(&[sub_tap.as_ref()]),
            ],
        );

        info!("✅ CoreAudio: Aggregate device descriptor created");
        info!("✅ CoreAudio: Core Audio capture initialized successfully!");

        Ok(Self { tap, agg_desc })
    }

    /// Start the audio device and create a stream
    fn start_device(
        &self,
        ctx: &mut Box<AudioContext>,
    ) -> Result<ca::hardware::StartedDevice<ca::AggregateDevice>> {
        extern "C" fn audio_proc(
            device: ca::Device,
            _now: &cat::AudioTimeStamp,
            input_data: &cat::AudioBufList<1>,
            _input_time: &cat::AudioTimeStamp,
            _output_data: &mut cat::AudioBufList<1>,
            _output_time: &cat::AudioTimeStamp,
            ctx: Option<&mut AudioContext>,
        ) -> os::Status {
            let ctx = ctx.unwrap();

            // Check for sample rate changes
            let after = device
                .nominal_sample_rate()
                .unwrap_or(ctx.format.absd().sample_rate) as u32;
            let before = ctx.current_sample_rate.load(Ordering::Acquire);

            if before != after {
                ctx.current_sample_rate.store(after, Ordering::Release);
            }

            // Try to get audio data from the buffer list
            if let Some(view) =
                av::AudioPcmBuf::with_buf_list_no_copy(&ctx.format, input_data, None)
            {
                if let Some(data) = view.data_f32_at(0) {
                    process_audio_data(ctx, data);
                }
            } else if ctx.format.common_format() == av::audio::CommonFormat::PcmF32 {
                // Fallback: manual extraction if AudioPcmBuf fails
                let first_buffer = &input_data.buffers[0];
                let byte_count = first_buffer.data_bytes_size as usize;
                let float_count = byte_count / std::mem::size_of::<f32>();

                if float_count > 0 && first_buffer.data != std::ptr::null_mut() {
                    let data = unsafe {
                        std::slice::from_raw_parts(first_buffer.data as *const f32, float_count)
                    };
                    process_audio_data(ctx, data);
                }
            }

            os::Status::NO_ERR
        }

        // Create aggregate device
        info!("🎙️ CoreAudio: Creating aggregate device...");
        let agg_device = ca::AggregateDevice::with_desc(&self.agg_desc)
            .map_err(|e| {
                error!("❌ CoreAudio: Failed to create aggregate device: {:?}", e);
                anyhow::anyhow!("Failed to create aggregate device: {:?}", e)
            })?;

        info!("✅ CoreAudio: Aggregate device created");

        // Create IO proc ID for audio processing
        info!("🎙️ CoreAudio: Creating IO proc...");
        let proc_id = agg_device.create_io_proc_id(audio_proc, Some(ctx))
            .map_err(|e| {
                error!("❌ CoreAudio: Failed to create IO proc: {:?}", e);
                anyhow::anyhow!("Failed to create IO proc: {:?}", e)
            })?;

        info!("✅ CoreAudio: IO proc created with ID: {:?}", proc_id);

        // Start the device
        info!("🎙️ CoreAudio: Starting audio device...");
        let started_device = ca::device_start(agg_device, Some(proc_id))
            .map_err(|e| {
                error!("❌ CoreAudio: Failed to start device: {:?}", e);
                anyhow::anyhow!("Failed to start device: {:?}", e)
            })?;

        info!("✅ CoreAudio: Audio device started successfully!");

        // Get device sample rate
        let device_ref = started_device.as_ref();
        let sample_rate = device_ref.nominal_sample_rate().unwrap_or(0.0);
        info!("📊 CoreAudio: Aggregate device sample_rate: {} Hz", sample_rate);

        Ok(started_device)
    }

    /// Create a stream from this capture
    pub fn stream(self) -> Result<CoreAudioStream> {
        info!("🎙️ CoreAudio: Creating CoreAudioStream...");

        // Get tap audio format
        let asbd = self.tap.asbd()
            .map_err(|e| {
                error!("❌ CoreAudio: Failed to get tap ASBD: {:?}", e);
                anyhow::anyhow!("Failed to get tap ASBD: {:?}", e)
            })?;

        let format = av::AudioFormat::with_asbd(&asbd)
            .ok_or_else(|| {
                error!("❌ CoreAudio: Failed to create audio format");
                anyhow::anyhow!("Failed to create audio format")
            })?;

        info!("✅ CoreAudio: Tap audio format: {} Hz, {} channels", asbd.sample_rate, asbd.channels_per_frame);

        // Create ring buffer for lock-free audio transfer
        let rb = HeapRb::<f32>::new(CORE_AUDIO_RING_BUFFER_SAMPLES);
        let (producer, consumer) = rb.split();

        let waker_state = Arc::new(Mutex::new(WakerState {
            waker: None,
            has_data: false,
        }));

        let current_sample_rate = Arc::new(AtomicU32::new(asbd.sample_rate as u32));
        info!("✅ CoreAudio: Initial sample rate: {} Hz", asbd.sample_rate);

        let mut ctx = Box::new(AudioContext {
            format,
            producer,
            waker_state: waker_state.clone(),
            current_sample_rate: current_sample_rate.clone(),
            dropped_samples: Arc::new(AtomicU64::new(0)),
            drop_events: Arc::new(AtomicU64::new(0)),
            should_terminate: Arc::new(AtomicBool::new(false)),
        });

        info!("🎙️ CoreAudio: Starting audio device...");
        let device = self.start_device(&mut ctx)?;

        info!("✅ CoreAudio: CoreAudioStream created successfully!");

        Ok(CoreAudioStream {
            consumer,
            _device: device,
            _ctx: ctx,
            _tap: self.tap,
            waker_state,
            current_sample_rate,
        })
    }
}

/// Push samples from the real-time callback into a ring buffer without ever
/// blocking or permanently terminating the stream on transient backpressure.
#[cfg(target_os = "macos")]
fn push_samples_nonblocking(
    producer: &mut HeapProd<f32>,
    waker_state: &Mutex<WakerState>,
    dropped_samples: &AtomicU64,
    drop_events: &AtomicU64,
    data: &[f32],
) -> usize {
    let pushed = producer.push_slice(data);

    if pushed < data.len() {
        let lost = (data.len() - pushed) as u64;
        dropped_samples.fetch_add(lost, Ordering::Relaxed);
        drop_events.fetch_add(1, Ordering::Relaxed);
    }

    if pushed > 0 {
        // Never block the Core Audio real-time IO proc on a contended mutex.
        // If the consumer holds `waker_state`, it is in the middle of
        // registering its waker and will re-check the ring buffer immediately
        // after releasing the lock, so no wakeup can be lost.
        if let Ok(mut ws) = waker_state.try_lock() {
            if !ws.has_data {
                ws.has_data = true;
                if let Some(waker) = ws.waker.take() {
                    drop(ws);
                    waker.wake();
                }
            }
        }
    }

    pushed
}

/// Process audio data from the IO proc callback
#[cfg(target_os = "macos")]
fn process_audio_data(ctx: &mut AudioContext, data: &[f32]) {
    if ctx.should_terminate.load(Ordering::Acquire) {
        return;
    }

    // Push raw samples directly to ring buffer
    // Let the pipeline handle all gain adjustments (post-mix 3x gain + mic normalization)
    push_samples_nonblocking(
        &mut ctx.producer,
        &ctx.waker_state,
        &ctx.dropped_samples,
        &ctx.drop_events,
        data,
    );
}

#[cfg(target_os = "macos")]
impl CoreAudioStream {
    /// Get current sample rate
    pub fn sample_rate(&self) -> u32 {
        self.current_sample_rate.load(Ordering::Acquire)
    }

    /// Take and reset aggregated drop stats (dropped samples, drop events).
    pub fn take_drop_stats(&self) -> (u64, u64) {
        let samples = self._ctx.dropped_samples.swap(0, Ordering::Relaxed);
        let events = self._ctx.drop_events.swap(0, Ordering::Relaxed);
        (samples, events)
    }

    /// Drain up to `out.len()` available samples in one batch, waiting asynchronously
    /// until at least one sample is ready or the stream is explicitly terminated.
    /// Returns 0 only when the stream has ended.
    pub async fn next_chunk(&mut self, out: &mut [f32]) -> usize {
        if out.is_empty() {
            return 0;
        }
        std::future::poll_fn(|cx| self.poll_chunk(cx, out)).await
    }

    fn poll_chunk(&mut self, cx: &mut Context<'_>, out: &mut [f32]) -> Poll<usize> {
        let popped = self.consumer.pop_slice(out);
        if popped > 0 {
            return Poll::Ready(popped);
        }

        if self._ctx.should_terminate.load(Ordering::Acquire) {
            return Poll::Ready(self.consumer.pop_slice(out));
        }

        {
            let mut state = self.waker_state.lock().unwrap();
            state.has_data = false;
            state.waker = Some(cx.waker().clone());
        }

        // Re-check after registering the waker so a concurrent `try_lock()`
        // miss in the real-time producer callback can never cause a lost wakeup.
        let popped = self.consumer.pop_slice(out);
        if popped > 0 {
            return Poll::Ready(popped);
        }

        if self._ctx.should_terminate.load(Ordering::Acquire) {
            return Poll::Ready(0);
        }

        Poll::Pending
    }
}

#[cfg(target_os = "macos")]
impl Stream for CoreAudioStream {
    type Item = f32;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Self::Item>> {
        // Try to pop a sample from the ring buffer
        if let Some(sample) = self.consumer.try_pop() {
            return Poll::Ready(Some(sample));
        }

        // Check if we should terminate (only set on explicit drop)
        if self._ctx.should_terminate.load(Ordering::Acquire) {
            return match self.consumer.try_pop() {
                Some(sample) => Poll::Ready(Some(sample)),
                None => Poll::Ready(None),
            };
        }

        // No data available, register waker and re-check ring buffer
        {
            let mut state = self.waker_state.lock().unwrap();
            state.has_data = false;
            state.waker = Some(cx.waker().clone());
        }

        if let Some(sample) = self.consumer.try_pop() {
            return Poll::Ready(Some(sample));
        }

        if self._ctx.should_terminate.load(Ordering::Acquire) {
            return Poll::Ready(None);
        }

        Poll::Pending
    }
}

#[cfg(target_os = "macos")]
impl Drop for CoreAudioStream {
    fn drop(&mut self) {
        info!("CoreAudioStream dropped, signaling termination");
        self._ctx.should_terminate.store(true, Ordering::Release);
    }
}

// Stub implementations for non-macOS platforms
#[cfg(not(target_os = "macos"))]
pub struct CoreAudioCapture;

#[cfg(not(target_os = "macos"))]
pub struct CoreAudioStream;

#[cfg(not(target_os = "macos"))]
impl CoreAudioCapture {
    pub fn new() -> Result<Self> {
        Err(anyhow::anyhow!("Core Audio is only supported on macOS"))
    }

    pub fn stream(self) -> Result<CoreAudioStream> {
        Err(anyhow::anyhow!("Core Audio is only supported on macOS"))
    }
}

#[cfg(not(target_os = "macos"))]
impl CoreAudioStream {
    pub fn sample_rate(&self) -> u32 {
        0
    }
}

#[cfg(not(target_os = "macos"))]
impl Stream for CoreAudioStream {
    type Item = f32;

    fn poll_next(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<Option<Self::Item>> {
        Poll::Ready(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "macos")]
    fn push_samples_nonblocking_survives_sustained_overflow_and_recovers() {
        let rb = HeapRb::<f32>::new(8);
        let (mut producer, mut consumer) = rb.split();
        let waker_state = Mutex::new(WakerState {
            waker: None,
            has_data: false,
        });
        let dropped_samples = AtomicU64::new(0);
        let drop_events = AtomicU64::new(0);

        // Fill buffer completely
        let pushed = push_samples_nonblocking(
            &mut producer,
            &waker_state,
            &dropped_samples,
            &drop_events,
            &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
        );
        assert_eq!(pushed, 8);
        assert_eq!(dropped_samples.load(Ordering::Relaxed), 0);

        // Simulate 25 consecutive full-buffer callbacks (previously killed stream after 10)
        for _ in 0..25 {
            let p = push_samples_nonblocking(
                &mut producer,
                &waker_state,
                &dropped_samples,
                &drop_events,
                &[9.0, 10.0, 11.0, 12.0],
            );
            assert_eq!(p, 0);
        }
        assert_eq!(dropped_samples.load(Ordering::Relaxed), 100);
        assert_eq!(drop_events.load(Ordering::Relaxed), 25);

        // Consumer drains, producer immediately resumes delivering fresh audio
        let mut out = [0.0f32; 8];
        assert_eq!(consumer.pop_slice(&mut out), 8);
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);

        let pushed_after = push_samples_nonblocking(
            &mut producer,
            &waker_state,
            &dropped_samples,
            &drop_events,
            &[42.0, 43.0],
        );
        assert_eq!(pushed_after, 2);
        let mut fresh = [0.0f32; 2];
        assert_eq!(consumer.pop_slice(&mut fresh), 2);
        assert_eq!(fresh, [42.0, 43.0]);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn push_samples_nonblocking_does_not_block_when_waker_locked() {
        let rb = HeapRb::<f32>::new(16);
        let (mut producer, mut consumer) = rb.split();
        let waker_state = Mutex::new(WakerState {
            waker: None,
            has_data: false,
        });
        let dropped_samples = AtomicU64::new(0);
        let drop_events = AtomicU64::new(0);

        // Hold waker_state lock (simulating consumer inside poll_chunk)
        let _guard = waker_state.lock().unwrap();
        let pushed = push_samples_nonblocking(
            &mut producer,
            &waker_state,
            &dropped_samples,
            &drop_events,
            &[0.5, 0.25, 0.75],
        );
        assert_eq!(pushed, 3);
        drop(_guard);

        let mut out = [0.0f32; 4];
        assert_eq!(consumer.pop_slice(&mut out), 3);
        assert_eq!(&out[..3], &[0.5, 0.25, 0.75]);
    }

    #[tokio::test]
    #[cfg(target_os = "macos")]
    #[ignore] // Only run manually as it requires audio hardware
    async fn test_core_audio_capture() {
        use futures_util::StreamExt;

        let capture = CoreAudioCapture::new().expect("Failed to create capture");
        let mut stream = capture.stream().expect("Failed to create stream");

        info!("Stream sample rate: {} Hz", stream.sample_rate());

        // Collect some samples
        let mut sample_count = 0;
        while sample_count < 48000 { // 1 second at 48kHz
            if let Some(_sample) = stream.next().await {
                sample_count += 1;
            }
        }

        info!("Collected {} samples", sample_count);
        assert!(sample_count >= 48000);
    }
}