use super::cache::WaveformCacheKey;
use super::element::calc_horizontal_scrollbar;
use super::{AudioWaveformPanelEvent, compute_zoom, frame_from_x};
use crate::core::audio::AudioDecodeConfig;

#[test]
fn compute_zoom_anchors_around_cursor_and_clamps() {
    // 10,000 frames across 1,000px => fpp = 10.0
    let (s, fpp) = compute_zoom(0.0, 10.0, 0.5, 0.5, 1000.0, 10_000);
    assert!((fpp - 5.0).abs() < 1e-6);
    assert!((s - 2500.0).abs() < 1e-6);

    // Zooming out past fit clamps to fit-width
    let (s2, fpp2) = compute_zoom(s, fpp, 100.0, 0.5, 1000.0, 10_000);
    assert!((fpp2 - 10.0).abs() < 1e-6);
    assert!((s2 - 0.0).abs() < 1e-6);
}

#[test]
fn frame_from_x_clamps_to_bounds() {
    assert_eq!(frame_from_x(0.0, 100.0, 2.0, 500), Some(100));
    assert_eq!(frame_from_x(50.0, 100.0, 2.0, 500), Some(200));
    assert_eq!(frame_from_x(10_000.0, 100.0, 2.0, 500), Some(499));
    assert_eq!(frame_from_x(10.0, 0.0, 1.0, 0), None);
}

#[test]
fn horizontal_scrollbar_geometry_handles_fit_and_overflow() {
    assert!(calc_horizontal_scrollbar(500.0, 0.0, 1000.0, 1000).is_none());
    let geom = calc_horizontal_scrollbar(500.0, 2500.0, 5000.0, 10_000).expect("overflow geometry");
    assert!((geom.thumb_width - 250.0).abs() < 1e-3);
    assert!((geom.thumb_left - 125.0).abs() < 1e-3);
    assert!((geom.max_scroll_frame - 5000.0).abs() < 1e-3);
}

#[test]
fn cache_key_changes_with_zoom_and_config() {
    let cfg = AudioDecodeConfig::default();
    let k1 = WaveformCacheKey::new(cfg, 1, 1, 0.0, 10.0, 800.0, 180.0, 1.0, 1.0, true);
    let k2 = WaveformCacheKey::new(cfg, 1, 1, 10.0, 10.0, 800.0, 180.0, 1.0, 1.0, true);
    assert_ne!(k1, k2);
    let k3 = WaveformCacheKey::new(cfg, 1, 1, 0.0, 10.0, 800.0, 180.0, 1.0, 1.0, false);
    assert_ne!(k1, k3);
    assert_eq!(AudioWaveformPanelEvent::RequestClose, AudioWaveformPanelEvent::RequestClose);
}

#[test]
fn panel_keybindings_parse_cleanly() {
    use super::{Dismiss, NextSafeSpan, PrevSafeSpan, TogglePlayback, ZoomFit, ZoomIn, ZoomOut};
    use gpui_kit::KeyBinding;

    let bindings = [
        KeyBinding::new("escape", Dismiss, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("space", TogglePlayback, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("[", PrevSafeSpan, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("]", NextSafeSpan, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("0", ZoomFit, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("=", ZoomIn, Some("AudioWaveformPanel && !Input")),
        KeyBinding::new("-", ZoomOut, Some("AudioWaveformPanel && !Input")),
    ];
    assert_eq!(bindings.len(), 7);
}
