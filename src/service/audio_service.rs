//! Dedicated background audio playback service backed by `cpal` and the pure `core::audio::dsp` guard chain.
//!
//! Hardware streams are opened lazily on the first `play` request from a dedicated worker thread
//! (keeping `!Send` `cpal::Stream` handles thread-local) and released immediately when stopped.

use crate::core::audio::dsp::{DEFAULT_PLAYBACK_VOLUME, PlaybackProcessor, PlaybackSource, SafetyPlaybackMode};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat as CpalSampleFormat, Stream, StreamConfig};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

/// High-level playback lifecycle state reported to the UI.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum AudioPlaybackState {
    #[default]
    Stopped = 0,
    Playing = 1,
    Paused = 2,
}

impl AudioPlaybackState {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Playing,
            2 => Self::Paused,
            _ => Self::Stopped,
        }
    }
}

/// Lock-free snapshot of live playback telemetry polled by the UI while playing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioPlaybackSnapshot {
    pub state: AudioPlaybackState,
    pub current_frame: usize,
    pub is_safety_muted: bool,
    pub peak_l: f32,
    pub peak_r: f32,
    pub generation: u64,
    pub last_error: Option<String>,
}

enum AudioCommand {
    Play {
        source: PlaybackSource,
        start_rel_frame: usize,
        end_rel_frame: usize,
        volume: f32,
        looping: bool,
        safety_mode: SafetyPlaybackMode,
        generation: u64,
    },
    Pause,
    Resume,
    Stop,
    SetVolume(f32),
    SetSafetyMode(SafetyPlaybackMode),
    SetLoop(bool),
    Shutdown,
}

struct SharedState {
    state: AtomicU8,
    current_frame: AtomicU64,
    is_safety_muted: AtomicBool,
    peak_l_bits: AtomicU32,
    peak_r_bits: AtomicU32,
    generation: AtomicU64,
    volume_bits: AtomicU32,
    looping: AtomicBool,
    safety_mode: AtomicU8,
    last_error: Mutex<Option<String>>,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            state: AtomicU8::new(AudioPlaybackState::Stopped as u8),
            current_frame: AtomicU64::new(0),
            is_safety_muted: AtomicBool::new(false),
            peak_l_bits: AtomicU32::new(0),
            peak_r_bits: AtomicU32::new(0),
            generation: AtomicU64::new(0),
            volume_bits: AtomicU32::new(DEFAULT_PLAYBACK_VOLUME.to_bits()),
            looping: AtomicBool::new(false),
            safety_mode: AtomicU8::new(safety_mode_to_u8(SafetyPlaybackMode::MuteUnsafe)),
            last_error: Mutex::new(None),
        }
    }
}

fn safety_mode_to_u8(mode: SafetyPlaybackMode) -> u8 {
    match mode {
        SafetyPlaybackMode::MuteUnsafe => 0,
        SafetyPlaybackMode::StopAtUnsafe => 1,
        SafetyPlaybackMode::AllowAllWithLimiter => 2,
    }
}

impl SharedState {
    fn clear_meters(&self) {
        self.peak_l_bits.store(0, Ordering::Relaxed);
        self.peak_r_bits.store(0, Ordering::Relaxed);
        self.is_safety_muted.store(false, Ordering::Relaxed);
    }

    fn set_error(&self, err: Option<String>) {
        if let Ok(mut guard) = self.last_error.lock() {
            *guard = err;
        }
    }
}

struct WorkerHandle {
    tx: mpsc::Sender<AudioCommand>,
    join: Option<JoinHandle<()>>,
}

struct AudioServiceInner {
    shared: Arc<SharedState>,
    worker: Mutex<Option<WorkerHandle>>,
}

impl Drop for AudioServiceInner {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.worker.lock()
            && let Some(mut handle) = guard.take()
        {
            let _ = handle.tx.send(AudioCommand::Shutdown);
            if let Some(join) = handle.join.take() {
                let _ = join.join();
            }
        }
    }
}

/// Clonable handle to the application's safe audio playback service.
#[derive(Clone, Default)]
pub struct AudioService {
    inner: Arc<AudioServiceInner>,
}

impl Default for AudioServiceInner {
    fn default() -> Self {
        Self {
            shared: Arc::new(SharedState::default()),
            worker: Mutex::new(None),
        }
    }
}

impl AudioService {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_worker(&self) -> Option<mpsc::Sender<AudioCommand>> {
        let mut guard = self.inner.worker.lock().ok()?;
        if let Some(handle) = guard.as_ref() {
            return Some(handle.tx.clone());
        }
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        let shared = Arc::clone(&self.inner.shared);
        let join = std::thread::Builder::new()
            .name("xvw-audio-output".into())
            .spawn(move || audio_worker_loop(rx, shared))
            .ok()?;
        *guard = Some(WorkerHandle {
            tx: tx.clone(),
            join: Some(join),
        });
        Some(tx)
    }

    /// Starts playback of `source` between `[start_rel_frame, end_rel_frame)`.
    pub fn play(&self, source: PlaybackSource, start_rel_frame: usize, end_rel_frame: usize, volume: f32, looping: bool, safety_mode: SafetyPlaybackMode) {
        let gen_id = self.inner.shared.generation.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        self.inner.shared.set_error(None);
        self.inner.shared.volume_bits.store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.inner.shared.looping.store(looping, Ordering::Relaxed);
        self.inner.shared.safety_mode.store(safety_mode_to_u8(safety_mode), Ordering::Relaxed);
        self.inner
            .shared
            .current_frame
            .store(source.base_frame_offset.saturating_add(start_rel_frame) as u64, Ordering::Relaxed);
        if let Some(tx) = self.ensure_worker() {
            let _ = tx.send(AudioCommand::Play {
                source,
                start_rel_frame,
                end_rel_frame,
                volume,
                looping,
                safety_mode,
                generation: gen_id,
            });
        }
    }

    pub fn pause(&self) {
        if let Ok(guard) = self.inner.worker.lock()
            && let Some(handle) = guard.as_ref()
        {
            let _ = handle.tx.send(AudioCommand::Pause);
        }
    }

    pub fn resume(&self) {
        if let Ok(guard) = self.inner.worker.lock()
            && let Some(handle) = guard.as_ref()
        {
            let _ = handle.tx.send(AudioCommand::Resume);
        }
    }

    pub fn stop(&self) {
        self.inner.shared.state.store(AudioPlaybackState::Stopped as u8, Ordering::Relaxed);
        self.inner.shared.clear_meters();
        if let Ok(guard) = self.inner.worker.lock()
            && let Some(handle) = guard.as_ref()
        {
            let _ = handle.tx.send(AudioCommand::Stop);
        }
    }

    pub fn set_volume(&self, volume: f32) {
        let v = volume.clamp(0.0, 1.0);
        self.inner.shared.volume_bits.store(v.to_bits(), Ordering::Relaxed);
        if let Ok(guard) = self.inner.worker.lock()
            && let Some(handle) = guard.as_ref()
        {
            let _ = handle.tx.send(AudioCommand::SetVolume(v));
        }
    }

    pub fn set_safety_mode(&self, mode: SafetyPlaybackMode) {
        self.inner.shared.safety_mode.store(safety_mode_to_u8(mode), Ordering::Relaxed);
        if let Ok(guard) = self.inner.worker.lock()
            && let Some(handle) = guard.as_ref()
        {
            let _ = handle.tx.send(AudioCommand::SetSafetyMode(mode));
        }
    }

    pub fn set_looping(&self, looping: bool) {
        self.inner.shared.looping.store(looping, Ordering::Relaxed);
        if let Ok(guard) = self.inner.worker.lock()
            && let Some(handle) = guard.as_ref()
        {
            let _ = handle.tx.send(AudioCommand::SetLoop(looping));
        }
    }

    /// Reads the latest lock-free playback snapshot.
    pub fn snapshot(&self) -> AudioPlaybackSnapshot {
        let s = &self.inner.shared;
        let last_error = s.last_error.lock().ok().and_then(|g| g.clone());
        AudioPlaybackSnapshot {
            state: AudioPlaybackState::from_u8(s.state.load(Ordering::Relaxed)),
            current_frame: s.current_frame.load(Ordering::Relaxed) as usize,
            is_safety_muted: s.is_safety_muted.load(Ordering::Relaxed),
            peak_l: f32::from_bits(s.peak_l_bits.load(Ordering::Relaxed)),
            peak_r: f32::from_bits(s.peak_r_bits.load(Ordering::Relaxed)),
            generation: s.generation.load(Ordering::Relaxed),
            last_error,
        }
    }
}

fn build_output_stream(processor: Arc<Mutex<PlaybackProcessor>>, shared: Arc<SharedState>, generation: u64) -> Result<Stream, String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(|| "No audio output device available".to_string())?;
    let supported = device
        .default_output_config()
        .map_err(|e| format!("Failed to query output device config: {e}"))?;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let out_channels = config.channels.max(1) as usize;

    let mut stereo_buf: Vec<f32> = Vec::new();
    let err_shared = Arc::clone(&shared);
    let err_fn = move |err| {
        err_shared.set_error(Some(format!("Audio stream error: {err}")));
    };

    let render_callback = move |out_frames: usize, write_fn: &mut dyn FnMut(usize, f32)| {
        if shared.generation.load(Ordering::Relaxed) != generation {
            for i in 0..out_frames * out_channels {
                write_fn(i, 0.0);
            }
            return;
        }
        let needed = out_frames * 2;
        if stereo_buf.len() < needed {
            stereo_buf.resize(needed, 0.0);
        }
        let metrics = if let Ok(mut proc) = processor.lock() {
            proc.render_stereo(&mut stereo_buf[..needed])
        } else {
            return;
        };
        shared.current_frame.store(metrics.source_frame as u64, Ordering::Relaxed);
        shared.is_safety_muted.store(metrics.is_safety_muted, Ordering::Relaxed);
        shared.peak_l_bits.store(metrics.peak_l.to_bits(), Ordering::Relaxed);
        shared.peak_r_bits.store(metrics.peak_r.to_bits(), Ordering::Relaxed);
        if metrics.finished {
            shared.state.store(AudioPlaybackState::Stopped as u8, Ordering::Relaxed);
        }

        for frame in 0..out_frames {
            let l = stereo_buf[frame * 2];
            let r = stereo_buf[frame * 2 + 1];
            if out_channels == 1 {
                write_fn(frame, (l + r) * 0.5);
            } else {
                write_fn(frame * out_channels, l);
                write_fn(frame * out_channels + 1, r);
                for c in 2..out_channels {
                    write_fn(frame * out_channels + c, 0.0);
                }
            }
        }
    };

    let stream = match sample_format {
        CpalSampleFormat::F32 => {
            let mut cb = render_callback;
            device.build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    let frames = data.len() / out_channels;
                    cb(frames, &mut |idx, s| {
                        if let Some(slot) = data.get_mut(idx) {
                            *slot = s;
                        }
                    });
                },
                err_fn,
                None,
            )
        }
        CpalSampleFormat::I16 => {
            let mut cb = render_callback;
            device.build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    let frames = data.len() / out_channels;
                    cb(frames, &mut |idx, s| {
                        if let Some(slot) = data.get_mut(idx) {
                            *slot = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                        }
                    });
                },
                err_fn,
                None,
            )
        }
        CpalSampleFormat::U16 => {
            let mut cb = render_callback;
            device.build_output_stream(
                &config,
                move |data: &mut [u16], _| {
                    let frames = data.len() / out_channels;
                    cb(frames, &mut |idx, s| {
                        if let Some(slot) = data.get_mut(idx) {
                            *slot = ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * 65535.0).round() as u16;
                        }
                    });
                },
                err_fn,
                None,
            )
        }
        other => return Err(format!("Unsupported output sample format: {other:?}")),
    }
    .map_err(|e| format!("Failed to build output stream: {e}"))?;

    stream.play().map_err(|e| format!("Failed to start audio playback: {e}"))?;
    Ok(stream)
}

fn query_device_sample_rate() -> Result<u32, String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(|| "No audio output device available".to_string())?;
    let cfg = device
        .default_output_config()
        .map_err(|e| format!("Failed to query output device config: {e}"))?;
    Ok(cfg.sample_rate().0)
}

fn audio_worker_loop(rx: mpsc::Receiver<AudioCommand>, shared: Arc<SharedState>) {
    let mut active_stream: Option<Stream> = None;
    let mut active_processor: Option<Arc<Mutex<PlaybackProcessor>>> = None;

    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioCommand::Play {
                source,
                start_rel_frame,
                end_rel_frame,
                volume,
                looping,
                safety_mode,
                generation,
            } => {
                drop(active_stream.take());
                active_processor = None;
                match query_device_sample_rate() {
                    Ok(out_sr) => {
                        let proc = Arc::new(Mutex::new(PlaybackProcessor::new(
                            source,
                            out_sr,
                            start_rel_frame,
                            end_rel_frame,
                            volume,
                            looping,
                            safety_mode,
                        )));
                        match build_output_stream(Arc::clone(&proc), Arc::clone(&shared), generation) {
                            Ok(stream) => {
                                active_stream = Some(stream);
                                active_processor = Some(proc);
                                shared.state.store(AudioPlaybackState::Playing as u8, Ordering::Relaxed);
                            }
                            Err(err) => {
                                shared.set_error(Some(err));
                                shared.state.store(AudioPlaybackState::Stopped as u8, Ordering::Relaxed);
                                shared.clear_meters();
                            }
                        }
                    }
                    Err(err) => {
                        shared.set_error(Some(err));
                        shared.state.store(AudioPlaybackState::Stopped as u8, Ordering::Relaxed);
                        shared.clear_meters();
                    }
                }
            }
            AudioCommand::Pause => {
                if let Some(stream) = &active_stream {
                    let _ = stream.pause();
                    shared.state.store(AudioPlaybackState::Paused as u8, Ordering::Relaxed);
                    shared.clear_meters();
                }
            }
            AudioCommand::Resume => {
                if let Some(stream) = &active_stream {
                    let _ = stream.play();
                    shared.state.store(AudioPlaybackState::Playing as u8, Ordering::Relaxed);
                }
            }
            AudioCommand::Stop => {
                drop(active_stream.take());
                active_processor = None;
                shared.state.store(AudioPlaybackState::Stopped as u8, Ordering::Relaxed);
                shared.clear_meters();
            }
            AudioCommand::SetVolume(vol) => {
                if let Some(proc) = &active_processor
                    && let Ok(mut p) = proc.lock()
                {
                    p.set_volume(vol);
                }
            }
            AudioCommand::SetSafetyMode(mode) => {
                if let Some(proc) = &active_processor
                    && let Ok(mut p) = proc.lock()
                {
                    p.set_safety_mode(mode);
                }
            }
            AudioCommand::SetLoop(looping) => {
                if let Some(proc) = &active_processor
                    && let Ok(mut p) = proc.lock()
                {
                    p.set_looping(looping);
                }
            }
            AudioCommand::Shutdown => {
                drop(active_stream.take());
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_service_initial_snapshot_is_stopped_without_opening_hardware() {
        let service = AudioService::new();
        let snap = service.snapshot();
        assert_eq!(snap.state, AudioPlaybackState::Stopped);
        assert_eq!(snap.current_frame, 0);
        assert!(!snap.is_safety_muted);
        assert!(snap.last_error.is_none());
        service.set_volume(0.4);
        service.set_looping(true);
        service.set_safety_mode(SafetyPlaybackMode::StopAtUnsafe);
        service.stop();
        assert_eq!(service.snapshot().state, AudioPlaybackState::Stopped);
    }
}
