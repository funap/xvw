use super::*;
use std::f32::consts::PI;
use std::sync::atomic::AtomicBool;

fn make_sine_s16le(freq_hz: f32, sample_rate: u32, frames: usize, amp: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let s = (2.0 * PI * freq_hz * i as f32 / sample_rate as f32).sin() * amp;
        let q = (s * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        out.extend_from_slice(&q.to_le_bytes());
    }
    out
}

fn make_wav_pcm16(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate * channels as u32 * 2;
    let block_align = channels * 2;
    let mut wav = Vec::with_capacity(44 + samples.len() * 2);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

#[test]
fn decode_linear_pcm_formats() {
    // U8: 0 -> -1.0, 128 -> 0.0, 255 -> ~1.0
    let u8_cfg = AudioDecodeConfig {
        format: SampleFormat::U8,
        ..Default::default()
    };
    let u8_out = decode_pcm_frame_range(&[0, 128, 255], &u8_cfg, 0, 3).unwrap();
    assert!((u8_out[0] - (-1.0)).abs() < 1e-4);
    assert!(u8_out[1].abs() < 1e-4);
    assert!(u8_out[2] > 0.99);

    // S8
    let s8_cfg = AudioDecodeConfig {
        format: SampleFormat::S8,
        ..Default::default()
    };
    let s8_out = decode_pcm_frame_range(&[0x80, 0x00, 0x7F], &s8_cfg, 0, 3).unwrap();
    assert!((s8_out[0] - (-1.0)).abs() < 1e-4);
    assert!(s8_out[1].abs() < 1e-4);
    assert!(s8_out[2] > 0.99);

    // S16 LE & BE
    let s16le_cfg = AudioDecodeConfig {
        format: SampleFormat::S16Le,
        ..Default::default()
    };
    let s16be_cfg = AudioDecodeConfig {
        format: SampleFormat::S16Be,
        ..Default::default()
    };
    let val = 16384i16;
    assert!((decode_pcm_frame_range(&val.to_le_bytes(), &s16le_cfg, 0, 1).unwrap()[0] - 0.5).abs() < 1e-4);
    assert!((decode_pcm_frame_range(&val.to_be_bytes(), &s16be_cfg, 0, 1).unwrap()[0] - 0.5).abs() < 1e-4);

    // S24 LE negative sign extension (-4194304 = -0.5)
    let neg24 = (-4_194_304i32).to_le_bytes();
    let s24_cfg = AudioDecodeConfig {
        format: SampleFormat::S24Le,
        ..Default::default()
    };
    assert!((decode_pcm_frame_range(&neg24[0..3], &s24_cfg, 0, 1).unwrap()[0] - (-0.5)).abs() < 1e-4);

    // S32 BE
    let s32_cfg = AudioDecodeConfig {
        format: SampleFormat::S32Be,
        ..Default::default()
    };
    let v32 = 1_073_741_824i32.to_be_bytes();
    assert!((decode_pcm_frame_range(&v32, &s32_cfg, 0, 1).unwrap()[0] - 0.5).abs() < 1e-4);

    // F32 LE preserves NaN so safety detector flags it
    let f32_cfg = AudioDecodeConfig {
        format: SampleFormat::F32Le,
        ..Default::default()
    };
    let mut f32_bytes = Vec::new();
    f32_bytes.extend_from_slice(&0.25f32.to_le_bytes());
    f32_bytes.extend_from_slice(&f32::NAN.to_le_bytes());
    let f32_out = decode_pcm_frame_range(&f32_bytes, &f32_cfg, 0, 2).unwrap();
    assert!((f32_out[0] - 0.25).abs() < 1e-6);
    assert!(f32_out[1].is_nan());
}

#[test]
fn decode_g711_mulaw_and_alaw() {
    // 0xFF is canonical silence (0) in μ-law; 0xD5 is near-zero (+8) in A-law.
    assert_eq!(decoder::decode_mulaw_i16(0xFF), 0);
    assert_eq!(decoder::decode_mulaw_i16(0x7F), 0);
    assert!(decoder::decode_mulaw_i16(0x00) < -30000);
    assert!(decoder::decode_mulaw_i16(0x80) > 30000);

    assert!(decoder::decode_alaw_i16(0xD5).abs() <= 16);
    assert!(decoder::decode_alaw_i16(0x55).abs() <= 16);
    assert!(decoder::decode_alaw_i16(0xAA) > 30000);
    assert!(decoder::decode_alaw_i16(0x2A) < -30000);
}

#[test]
fn decode_ima_adpcm_raw_and_wav_block() {
    // Raw LSN vs MSN produce distinct sample trajectories on asymmetric nibble byte 0x07.
    let data = [0x07u8, 0x07, 0x07, 0x07];
    let lsn_cfg = AudioDecodeConfig {
        format: SampleFormat::ImaAdpcmRawLsn,
        ..Default::default()
    };
    let msn_cfg = AudioDecodeConfig {
        format: SampleFormat::ImaAdpcmRawMsn,
        ..Default::default()
    };
    let lsn = decode_to_interleaved_f32_cancellable(&data, &lsn_cfg, 16, None).unwrap();
    let msn = decode_to_interleaved_f32_cancellable(&data, &msn_cfg, 16, None).unwrap();
    assert_eq!(lsn.len(), 8);
    assert_eq!(msn.len(), 8);
    assert!(lsn[0] > msn[0], "LSN-first decodes nibble 7 before nibble 0");

    // Mono WAV block: 4-byte header (predictor=1000, step_index=10, reserved=0) + 2 payload bytes => 1 + 4 = 5 frames.
    let mut block = Vec::new();
    block.extend_from_slice(&1000i16.to_le_bytes());
    block.push(10);
    block.push(0);
    block.extend_from_slice(&[0x34, 0x12]);
    let wav_cfg = AudioDecodeConfig {
        format: SampleFormat::ImaAdpcmWavBlock,
        ima_block_align: 6,
        ..Default::default()
    };
    let decoded = decode_to_interleaved_f32_cancellable(&block, &wav_cfg, 32, None).unwrap();
    assert_eq!(decoded.len(), 5);
    assert!((decoded[0] - (1000.0 / 32768.0)).abs() < 1e-4);
    assert_eq!(wav_cfg.estimate_total_frames(block.len()), 5);
}

#[test]
fn detect_wav_aiff_and_au_headers() {
    // WAV PCM16 stereo 48kHz
    let wav = make_wav_pcm16(48_000, 2, &[0, 0, 1000, -1000]);
    let h = detect_audio_header(&wav, 0).expect("detect WAV");
    assert_eq!(h.container, AudioContainer::Wav);
    assert_eq!(h.format, SampleFormat::S16Le);
    assert_eq!(h.channels, ChannelLayout::StereoInterleaved);
    assert_eq!(h.sample_rate, 48_000);
    assert_eq!(h.data_offset, 44);
    assert_eq!(h.data_len, Some(8));

    // AU μ-law mono 8kHz
    let mut au = Vec::new();
    au.extend_from_slice(b".snd");
    au.extend_from_slice(&24u32.to_be_bytes());
    au.extend_from_slice(&4u32.to_be_bytes());
    au.extend_from_slice(&1u32.to_be_bytes()); // μ-law
    au.extend_from_slice(&8_000u32.to_be_bytes());
    au.extend_from_slice(&1u32.to_be_bytes());
    au.extend_from_slice(&[0xFF; 4]);
    let hau = detect_audio_header(&au, 0).expect("detect AU");
    assert_eq!(hau.container, AudioContainer::Au);
    assert_eq!(hau.format, SampleFormat::MuLaw);
    assert_eq!(hau.sample_rate, 8_000);
    assert_eq!(hau.data_offset, 24);

    // AIFF S16BE mono 44100Hz (80-bit extended: 0x400E 0xAC44 0000 0000 0000)
    let mut aiff = Vec::new();
    aiff.extend_from_slice(b"FORM");
    aiff.extend_from_slice(&46u32.to_be_bytes());
    aiff.extend_from_slice(b"AIFF");
    aiff.extend_from_slice(b"COMM");
    aiff.extend_from_slice(&18u32.to_be_bytes());
    aiff.extend_from_slice(&1u16.to_be_bytes());
    aiff.extend_from_slice(&4u32.to_be_bytes());
    aiff.extend_from_slice(&16u16.to_be_bytes());
    aiff.extend_from_slice(&[0x40, 0x0E, 0xAC, 0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    aiff.extend_from_slice(b"SSND");
    aiff.extend_from_slice(&16u32.to_be_bytes());
    aiff.extend_from_slice(&0u32.to_be_bytes());
    aiff.extend_from_slice(&0u32.to_be_bytes());
    aiff.extend_from_slice(&[0u8; 8]);
    let haiff = detect_audio_header(&aiff, 0).expect("detect AIFF");
    assert_eq!(haiff.container, AudioContainer::Aiff);
    assert_eq!(haiff.format, SampleFormat::S16Be);
    assert_eq!(haiff.sample_rate, 44_100);
    assert_eq!(haiff.data_offset, 54);
}

#[test]
fn safety_analyzer_classifies_signals_accurately() {
    let sr = 44_100;
    let frames = 4096;

    // 1. Clean 440Hz sine -> Safe (Clean)
    let sine = make_sine_s16le(440.0, sr, frames, 0.5);
    let cfg = AudioDecodeConfig {
        format: SampleFormat::S16Le,
        sample_rate: sr,
        ..Default::default()
    };
    let res = build_analysis_cancellable(&sine, &cfg, 512, None).unwrap();
    assert_eq!(res.safety.windows[0].level, SafetyLevel::Safe);
    assert_eq!(res.safety.windows[0].reason, SafetyReason::Clean);
    assert!(res.safety.safe_ratio > 0.99);

    // 2. Same sine decoded with WRONG endianness (S16BE) -> Unsafe
    let wrong_cfg = AudioDecodeConfig {
        format: SampleFormat::S16Be,
        ..cfg
    };
    let wrong_res = build_analysis_cancellable(&sine, &wrong_cfg, 512, None).unwrap();
    assert!(
        wrong_res.safety.unsafe_ratio > 0.5,
        "wrong-endian 16-bit PCM must be flagged unsafe, got {}",
        wrong_res.safety.unsafe_ratio
    );

    // 3. Silence -> Safe (Silent)
    let silence = vec![0u8; frames * 2];
    let sil_res = build_analysis_cancellable(&silence, &cfg, 512, None).unwrap();
    assert_eq!(sil_res.safety.windows[0].level, SafetyLevel::Safe);
    assert_eq!(sil_res.safety.windows[0].reason, SafetyReason::Silent);

    // 4. Deterministic white noise (LCG) -> Unsafe
    let mut noise = Vec::with_capacity(frames * 2);
    let mut state: u32 = 0x1234_5678;
    for _ in 0..frames {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let sample = ((state >> 16) as i16).saturating_mul(1);
        noise.extend_from_slice(&sample.to_le_bytes());
    }
    let noise_res = build_analysis_cancellable(&noise, &cfg, 512, None).unwrap();
    assert!(noise_res.safety.unsafe_ratio > 0.8, "white noise must be flagged unsafe");

    // 5. F32 NaN -> Unsafe (NonFiniteFloat)
    let mut nan_buf = Vec::new();
    for i in 0..frames {
        let v = if i == 100 { f32::NAN } else { 0.1 };
        nan_buf.extend_from_slice(&v.to_le_bytes());
    }
    let f32_cfg = AudioDecodeConfig {
        format: SampleFormat::F32Le,
        sample_rate: sr,
        ..Default::default()
    };
    let nan_res = build_analysis_cancellable(&nan_buf, &f32_cfg, 512, None).unwrap();
    assert_eq!(nan_res.safety.windows[0].level, SafetyLevel::Unsafe);
    assert_eq!(nan_res.safety.windows[0].reason, SafetyReason::NonFiniteFloat);
}

#[test]
fn analysis_respects_cancellation_and_renders_bgra() {
    let sine = make_sine_s16le(440.0, 44_100, 4096, 0.6);
    let cfg = AudioDecodeConfig::default();

    let cancel = AtomicBool::new(true);
    assert!(build_analysis_cancellable(&sine, &cfg, 256, Some(&cancel)).is_none());

    let analysis = build_analysis_cancellable(&sine, &cfg, 256, None).unwrap();
    let pixels = render_waveform_bgra(&WaveformRenderParams {
        width: 200,
        height: 80,
        scale_factor: 1.0,
        view_start_frame: 0.0,
        frames_per_pixel: 4096.0 / 200.0,
        envelope: &analysis.envelope,
        safety: &analysis.safety,
        palette: WaveformPalette::default(),
        visible_samples: None,
        visible_samples_start_frame: 0,
        vertical_gain: 1.0,
    });
    assert_eq!(pixels.len(), 200 * 80 * 4);
    // Top ribbon pixel should match safety_safe in BGRA order.
    let safe = WaveformPalette::default().safety_safe;
    assert_eq!(&pixels[0..4], &[safe.b, safe.g, safe.r, safe.a]);

    // Also exercise zoomed-in polyline mode.
    let samples = decode_pcm_frame_range(&sine, &cfg, 0, 100).unwrap();
    let zoom_pixels = render_waveform_bgra(&WaveformRenderParams {
        width: 300,
        height: 80,
        scale_factor: 1.0,
        view_start_frame: 0.0,
        frames_per_pixel: 0.25,
        envelope: &analysis.envelope,
        safety: &analysis.safety,
        palette: WaveformPalette::default(),
        visible_samples: Some(&samples),
        visible_samples_start_frame: 0,
        vertical_gain: 1.0,
    });
    assert_eq!(zoom_pixels.len(), 300 * 80 * 4);
}

#[test]
fn config_helpers_and_safety_span_navigation() {
    let cfg = AudioDecodeConfig {
        format: SampleFormat::S16Le,
        channels: ChannelLayout::StereoInterleaved,
        sample_rate: 48_000,
        start_offset: 16,
        byte_len: None,
        ima_block_align: 256,
    };
    assert_eq!(cfg.format.frame_alignment_step(cfg.channels), 4);
    assert_eq!(cfg.frame_to_byte_offset(10), 56);
    assert_eq!(cfg.byte_offset_to_frame(56), 10);
    assert_eq!(cfg.byte_offset_to_frame(8), 0);
    assert!((cfg.frame_duration_secs(48_000) - 1.0).abs() < 1e-9);
    assert_eq!(format_duration(65.25), "01:05.250");
    assert_eq!(format_duration(3661.005), "01:01:01.005");
    assert_eq!(SampleFormat::S16Le.with_endian(true), SampleFormat::S16Be);
    assert_eq!(SampleFormat::S16Be.with_endian(false), SampleFormat::S16Le);
    assert_eq!(ChannelLayout::Mono.toggle(), ChannelLayout::StereoInterleaved);

    // Inspect single PCM sample at frame
    let mut bytes = vec![0u8; 16];
    bytes.extend_from_slice(&16384i16.to_le_bytes());
    bytes.extend_from_slice(&(-16384i16).to_le_bytes());
    let inspected = inspect_sample_at_frame(&bytes, &cfg, 0).expect("inspect frame 0");
    assert_eq!(inspected.byte_range, 16..20);
    assert!((inspected.values[0] - 0.5).abs() < 1e-4);
    assert!((inspected.values[1] - (-0.5)).abs() < 1e-4);
    assert!(inspected.peak_dbfs < -5.5 && inspected.peak_dbfs > -6.5);

    // Safety span navigation prefers non-silent safe spans
    let windows = vec![
        SafetyWindow {
            start_frame: 0,
            end_frame: 512,
            level: SafetyLevel::Safe,
            reason: SafetyReason::Silent,
            rms: 0.0,
            peak: 0.0,
            dc_offset: 0.0,
            lag1_corr: 1.0,
            clip_ratio: 0.0,
            impossible_zc_ratio: 0.0,
        },
        SafetyWindow {
            start_frame: 512,
            end_frame: 1024,
            level: SafetyLevel::Unsafe,
            reason: SafetyReason::HarshNoiseOrMisaligned,
            rms: 0.5,
            peak: 0.9,
            dc_offset: 0.0,
            lag1_corr: 0.0,
            clip_ratio: 0.0,
            impossible_zc_ratio: 0.0,
        },
        SafetyWindow {
            start_frame: 1024,
            end_frame: 1536,
            level: SafetyLevel::Safe,
            reason: SafetyReason::Clean,
            rms: 0.3,
            peak: 0.5,
            dc_offset: 0.0,
            lag1_corr: 0.95,
            clip_ratio: 0.0,
            impossible_zc_ratio: 0.0,
        },
    ];
    let map = AudioSafetyMap::from_windows(512, 1536, windows, &cfg);
    assert_eq!(map.safe_spans.len(), 2);
    assert_eq!(map.next_safe_span(0).unwrap().start_frame, 1024);
    assert_eq!(map.prev_safe_span(1500).unwrap().start_frame, 1024);
    assert_eq!(map.safe_span_containing(1200).unwrap().start_frame, 1024);
    assert_eq!(map.level_at_frame(700), SafetyLevel::Unsafe);
    assert_eq!(map.window_at_frame(1200).unwrap().reason, SafetyReason::Clean);
    assert_eq!(SafetyReason::NonFiniteFloat.i18n_key(), "non_finite");
    assert_eq!(SafetyReason::ImpossibleZeroCrossing.i18n_key(), "impossible_zc");
    assert_eq!(AudioContainer::Wav.label(), "WAV");
    assert_eq!(SampleFormat::ALL.len(), 20);
    assert!(!SampleFormat::S16Le.is_adpcm());
    assert!(SampleFormat::ImaAdpcmWavBlock.is_adpcm());
    assert!(SampleFormat::MsAdpcmWavBlock.is_adpcm());
    assert!(SampleFormat::OkiAdpcm.is_adpcm());
    assert!(SampleFormat::PsxSpuAdpcm.is_adpcm());
    assert!(SampleFormat::S16Le.supports_random_access());
    assert!(SampleFormat::S16Le.is_endian_sensitive());
    assert!(SampleFormat::S16Be.is_big_endian());
    assert_eq!(ChannelLayout::Mono.short_label(), "1ch");
    assert_eq!(SAMPLE_RATE_PRESETS.len(), 8);
    assert_eq!(AudioScope::default(), AudioScope::WholeFile);
    const { assert!(decoder::DEFAULT_MAX_DECODE_FRAMES > 0) };
    const { assert!(envelope::DEFAULT_TARGET_BUCKETS > 0) };
}

#[test]
fn decode_ms_oki_and_psx_adpcm_and_detect_ms_wav_tag() {
    // 1. MS ADPCM WAV tag 2 detection + mono block decode
    // Block header: pred=0 (256,0), delta=16, samp1=1000, samp2=500, payload=[0x10] => samp2, samp1, 1000+1*16=1016, 1016+0=1016
    let mut block = Vec::new();
    block.push(0); // predictor 0
    block.extend_from_slice(&16i16.to_le_bytes()); // delta
    block.extend_from_slice(&1000i16.to_le_bytes()); // sample1
    block.extend_from_slice(&500i16.to_le_bytes()); // sample2
    block.push(0x10); // high nibble 1, low nibble 0

    let ms_cfg = AudioDecodeConfig {
        format: SampleFormat::MsAdpcmWavBlock,
        ima_block_align: block.len(),
        ..Default::default()
    };
    let ms_out = decode_to_interleaved_f32_cancellable(&block, &ms_cfg, 16, None).unwrap();
    assert_eq!(ms_out.len(), 4);
    assert!((ms_out[0] - 500.0 / 32768.0).abs() < 1e-4);
    assert!((ms_out[1] - 1000.0 / 32768.0).abs() < 1e-4);
    assert!((ms_out[2] - 1016.0 / 32768.0).abs() < 1e-4);
    assert!((ms_out[3] - 1016.0 / 32768.0).abs() < 1e-4);
    assert_eq!(ms_cfg.estimate_total_frames(block.len()), 4);

    // Wrap in RIFF WAVE with audio format tag 2
    let mut wav = Vec::new();
    let data_bytes = block.len() as u32;
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes()); // MS ADPCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&22_050u32.to_le_bytes());
    wav.extend_from_slice(&11_025u32.to_le_bytes());
    wav.extend_from_slice(&(block.len() as u16).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    wav.extend_from_slice(&block);
    let h = detect_audio_header(&wav, 0).expect("detect MS ADPCM WAV");
    assert_eq!(h.format, SampleFormat::MsAdpcmWavBlock);
    assert_eq!(h.block_align, Some(block.len()));

    // 2. OKI / Dialogic VOX ADPCM: MSN-first positive nibbles increase predictor monotonically
    let oki_cfg = AudioDecodeConfig {
        format: SampleFormat::OkiAdpcm,
        ..Default::default()
    };
    let oki_out = decode_to_interleaved_f32_cancellable(&[0x77, 0x77], &oki_cfg, 16, None).unwrap();
    assert_eq!(oki_out.len(), 4);
    assert!(oki_out[0] > 0.0 && oki_out[1] > oki_out[0] && oki_out[3] > oki_out[2]);
    assert_eq!(oki_cfg.estimate_total_frames(2), 4);

    // 3. PSX SPU ADPCM: 16-byte block produces 28 frames
    let mut spu = [0u8; 16];
    spu[0] = 0x00; // filter 0, shift 0
    spu[2] = 0x01; // first sample = +1 << 12 = +4096
    let psx_cfg = AudioDecodeConfig {
        format: SampleFormat::PsxSpuAdpcm,
        ..Default::default()
    };
    let psx_out = decode_to_interleaved_f32_cancellable(&spu, &psx_cfg, 64, None).unwrap();
    assert_eq!(psx_out.len(), 28);
    assert!((psx_out[0] - (4096.0 / 32768.0)).abs() < 1e-4);
    assert_eq!(psx_out[1], 0.0);
    assert_eq!(psx_cfg.estimate_total_frames(16), 28);
    assert_eq!(psx_cfg.frame_to_byte_offset(28), 16);
}

fn eval_mono_window(sample_rate: u32, samples: impl IntoIterator<Item = f32>) -> SafetyWindow {
    let mut acc = safety::SafetyWindowAccumulator::new(1, sample_rate, 0);
    for s in samples {
        acc.push_frame(&[s]);
    }
    acc.finish(acc.frame_count())
}

fn eval_stereo_window(sample_rate: u32, frames: impl IntoIterator<Item = [f32; 2]>) -> SafetyWindow {
    let mut acc = safety::SafetyWindowAccumulator::new(2, sample_rate, 0);
    for f in frames {
        acc.push_frame(&f);
    }
    acc.finish(acc.frame_count())
}

fn sine_sample(freq_hz: f32, sample_rate: u32, frame: usize, amp: f32, phase: f32) -> f32 {
    (2.0 * PI * freq_hz * frame as f32 / sample_rate as f32 + phase).sin() * amp
}

#[test]
fn safety_evaluates_stereo_channels_independently() {
    let sr = 44_100;
    let frames = 1024;

    // 1. Clean L + clean R -> Safe(Clean)
    let both_clean = eval_stereo_window(
        sr,
        (0..frames).map(|i| [sine_sample(440.0, sr, i, 0.3, 0.0), sine_sample(880.0, sr, i, 0.3, 0.0)]),
    );
    assert_eq!(both_clean.level, SafetyLevel::Safe);
    assert_eq!(both_clean.reason, SafetyReason::Clean);

    // 2. Clean L + silent R -> Safe(Clean) and merged SafeSpan has_signal == true
    let one_silent = eval_stereo_window(sr, (0..frames).map(|i| [sine_sample(440.0, sr, i, 0.3, 0.0), 0.0]));
    assert_eq!(one_silent.level, SafetyLevel::Safe);
    assert_eq!(one_silent.reason, SafetyReason::Clean);
    let cfg = AudioDecodeConfig {
        channels: ChannelLayout::StereoInterleaved,
        sample_rate: sr,
        ..Default::default()
    };
    let map = AudioSafetyMap::from_windows(frames, frames, vec![one_silent], &cfg);
    assert_eq!(map.safe_spans.len(), 1);
    assert!(map.safe_spans[0].has_signal);

    // 3. Clean L + white noise R -> Unsafe (no L/R dilution)
    let mut rng = 0x1234_5678_9ABC_DEF0u64;
    let one_noise = eval_stereo_window(
        sr,
        (0..frames).map(|i| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let noise = ((rng >> 40) as f32 / (1u32 << 24) as f32) * 2.0 - 1.0;
            [sine_sample(440.0, sr, i, 0.2, 0.0), noise * 0.7]
        }),
    );
    assert_eq!(one_noise.level, SafetyLevel::Unsafe);

    // 4. Opposite DC (+0.7 L / -0.7 R) -> Caution(HighDcOffset) (no DC cancellation)
    let opposite_dc = eval_stereo_window(sr, (0..frames).map(|_| [0.7, -0.7]));
    assert_eq!(opposite_dc.level, SafetyLevel::Caution);
    assert_eq!(opposite_dc.reason, SafetyReason::HighDcOffset);
    assert!(opposite_dc.dc_offset.abs() > 0.69);

    // 5. Clean L + Nyquist alternation R -> Unsafe(ImpossibleZeroCrossing)
    let one_nyquist = eval_stereo_window(
        sr,
        (0..frames).map(|i| [sine_sample(440.0, sr, i, 0.3, 0.0), if i % 2 == 0 { 0.15 } else { -0.15 }]),
    );
    assert_eq!(one_nyquist.level, SafetyLevel::Unsafe);
    assert_eq!(one_nyquist.reason, SafetyReason::ImpossibleZeroCrossing);
}

#[test]
fn safety_detects_impossible_zero_crossing_intervals_per_sample_rate() {
    let frames = 1024;

    // 44.1 kHz Nyquist alternation (+0.15, -0.15) -> Unsafe(ImpossibleZeroCrossing)
    let w_44k_nyq = eval_mono_window(44_100, (0..frames).map(|i| if i % 2 == 0 { 0.15 } else { -0.15 }));
    assert_eq!(w_44k_nyq.level, SafetyLevel::Unsafe);
    assert_eq!(w_44k_nyq.reason, SafetyReason::ImpossibleZeroCrossing);
    assert!(w_44k_nyq.impossible_zc_ratio > 0.99);

    // 96 kHz 24 kHz ultrasonic tone (Δn = 2 <= 96000 / 40000) -> Unsafe(ImpossibleZeroCrossing)
    let w_96k_ultra = eval_mono_window(96_000, (0..frames).map(|i| sine_sample(24_000.0, 96_000, i, 0.25, 0.3)));
    assert_eq!(w_96k_ultra.level, SafetyLevel::Unsafe);
    assert_eq!(w_96k_ultra.reason, SafetyReason::ImpossibleZeroCrossing);

    // 96 kHz 10 kHz audible sine -> Safe(Clean)
    let w_96k_10k = eval_mono_window(96_000, (0..frames).map(|i| sine_sample(10_000.0, 96_000, i, 0.25, 0.0)));
    assert_eq!(w_96k_10k.level, SafetyLevel::Safe);
    assert_eq!(w_96k_10k.reason, SafetyReason::Clean);

    // 8 kHz 4 kHz Nyquist alternation (Δn = 1) -> Unsafe(ImpossibleZeroCrossing)
    let w_8k_nyq = eval_mono_window(8_000, (0..frames).map(|i| if i % 2 == 0 { 0.15 } else { -0.15 }));
    assert_eq!(w_8k_nyq.level, SafetyLevel::Unsafe);
    assert_eq!(w_8k_nyq.reason, SafetyReason::ImpossibleZeroCrossing);

    // 8 kHz 2 kHz audible sine -> Safe(Clean)
    let w_8k_2k = eval_mono_window(8_000, (0..frames).map(|i| sine_sample(2_000.0, 8_000, i, 0.2, 0.3)));
    assert_eq!(w_8k_2k.level, SafetyLevel::Safe);
    assert_eq!(w_8k_2k.reason, SafetyReason::Clean);

    // 44.1 kHz 8 kHz and 12 kHz audible sines -> Safe(Clean)
    let w_44k_8k = eval_mono_window(44_100, (0..frames).map(|i| sine_sample(8_000.0, 44_100, i, 0.2, 0.0)));
    assert_eq!(w_44k_8k.level, SafetyLevel::Safe);
    assert_eq!(w_44k_8k.reason, SafetyReason::Clean);

    let w_44k_12k = eval_mono_window(44_100, (0..frames).map(|i| sine_sample(12_000.0, 44_100, i, 0.2, 0.0)));
    assert_eq!(w_44k_12k.level, SafetyLevel::Safe);
    assert_eq!(w_44k_12k.reason, SafetyReason::Clean);

    // Low-level quantization dither (±0.0005, p2p = 0.001 < 0.002) -> Safe(Silent)
    let w_dither = eval_mono_window(44_100, (0..frames).map(|i| if i % 2 == 0 { 0.0005 } else { -0.0005 }));
    assert_eq!(w_dither.level, SafetyLevel::Safe);
    assert_eq!(w_dither.reason, SafetyReason::Silent);
    assert_eq!(w_dither.impossible_zc_ratio, 0.0);

    // Sub-hysteresis alternation (±0.003 < ZC_HYSTERESIS 0.005) -> Safe(Clean), zero crossings ignored
    let w_sub_hyst = eval_mono_window(44_100, (0..frames).map(|i| if i % 2 == 0 { 0.003 } else { -0.003 }));
    assert_eq!(w_sub_hyst.level, SafetyLevel::Safe);
    assert_eq!(w_sub_hyst.reason, SafetyReason::Clean);
    assert_eq!(w_sub_hyst.impossible_zc_ratio, 0.0);
}

#[test]
fn sample_format_groups_cover_all_base_formats_without_duplicates() {
    let mut grouped = Vec::new();
    grouped.extend_from_slice(SampleFormat::LINEAR_PCM_BASE);
    grouped.extend_from_slice(SampleFormat::G711_FORMATS);
    grouped.extend_from_slice(SampleFormat::ADPCM_FORMATS);

    // No duplicates and every entry is already normalized to base_format()
    let unique: std::collections::HashSet<SampleFormat> = grouped.iter().copied().collect();
    assert_eq!(unique.len(), grouped.len());
    for &fmt in &grouped {
        assert_eq!(fmt.base_format(), fmt);
        assert_eq!(fmt.with_endian(false), fmt);
        if fmt.is_endian_sensitive() {
            let be = fmt.with_endian(true);
            assert!(be.is_big_endian());
            assert_eq!(be.base_format(), fmt);
            assert_eq!(be.base_label(), fmt.base_label());
            assert_eq!(be.with_endian(false), fmt);
            assert!(!fmt.base_label().contains("LE") && !fmt.base_label().contains("BE"));
        } else {
            assert_eq!(fmt.base_label(), fmt.short_label());
        }
    }

    // Covers every base_format() present in SampleFormat::ALL
    let all_bases: std::collections::HashSet<SampleFormat> = SampleFormat::ALL.iter().map(|f| f.base_format()).collect();
    assert_eq!(unique, all_bases);
}
