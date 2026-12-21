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
