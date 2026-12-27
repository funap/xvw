use gpui_kit::component::scroll::ScrollbarStyles;
use gpui_kit::component::theme::Theme;
use gpui_kit::{Bounds, Corners, Hsla, Pixels, Window, fill, point, px, size};

/// Standard scrollbar track thickness (width for vertical, height for horizontal).
pub const SCROLLBAR_WIDTH: Pixels = px(12.0);
/// Standard scrollbar thumb thickness (width for vertical, height for horizontal).
pub const SCROLLBAR_THUMB_WIDTH: Pixels = px(8.0);
/// Inset of the thumb from the track edge ((SCROLLBAR_WIDTH - SCROLLBAR_THUMB_WIDTH) / 2).
pub const SCROLLBAR_THUMB_INSET: Pixels = px(2.0);
/// Corner radius for scrollbar thumb (fully rounded pill).
pub const SCROLLBAR_THUMB_RADIUS: Pixels = px(4.0);
/// Minimum thumb length in pixels to ensure it remains visible and draggable.
pub const SCROLLBAR_MIN_THUMB_LENGTH: Pixels = px(24.0);

/// Returns the scrollbar track background color for the given state.
pub fn scrollbar_track_color(is_hovered: bool, is_dragging: bool, theme: &Theme) -> Hsla {
    if is_dragging {
        if theme.scrollbar.a > 0.0 {
            Hsla {
                a: (theme.scrollbar.a + 0.25).min(1.0),
                ..theme.scrollbar
            }
        } else {
            Hsla { a: 0.45, ..theme.border }
        }
    } else if is_hovered {
        if theme.scrollbar.a > 0.0 {
            Hsla {
                a: (theme.scrollbar.a + 0.12).min(1.0),
                ..theme.scrollbar
            }
        } else {
            Hsla { a: 0.25, ..theme.border }
        }
    } else {
        theme.scrollbar
    }
}

/// Returns the scrollbar thumb background color with clear progression across idle, hover, and drag states.
pub fn scrollbar_thumb_color(is_hovered: bool, is_dragging: bool, theme: &Theme) -> Hsla {
    if is_dragging {
        Hsla { a: 0.75, ..theme.primary }
    } else if is_hovered {
        theme.scrollbar_thumb_hover
    } else {
        theme.scrollbar_thumb
    }
}

/// Constructs a unified `ScrollbarStyles` configured to match the application's
/// scrollbar dimensions, colors, and corner radii.
pub fn common_scrollbar_styles(theme: &Theme) -> ScrollbarStyles {
    let track_idle = scrollbar_track_color(false, false, theme);
    let track_hover = scrollbar_track_color(true, false, theme);
    let track_active = scrollbar_track_color(false, true, theme);

    let thumb_idle = scrollbar_thumb_color(false, false, theme);
    let thumb_hover = scrollbar_thumb_color(true, false, theme);
    let thumb_active = scrollbar_thumb_color(false, true, theme);

    ScrollbarStyles::default()
        .track(move |s| s.bg(track_idle).width(SCROLLBAR_WIDTH))
        .track_hover(move |s| s.bg(track_hover).width(SCROLLBAR_WIDTH))
        .track_active(move |s| s.bg(track_active).width(SCROLLBAR_WIDTH))
        .thumb(move |s| {
            s.bg(thumb_idle)
                .width(SCROLLBAR_THUMB_WIDTH)
                .inset(SCROLLBAR_THUMB_INSET)
                .radius(SCROLLBAR_THUMB_RADIUS)
                .min_length(SCROLLBAR_MIN_THUMB_LENGTH)
        })
        .thumb_hover(move |s| {
            s.bg(thumb_hover)
                .width(SCROLLBAR_THUMB_WIDTH)
                .inset(SCROLLBAR_THUMB_INSET)
                .radius(SCROLLBAR_THUMB_RADIUS)
                .min_length(SCROLLBAR_MIN_THUMB_LENGTH)
        })
        .thumb_active(move |s| {
            s.bg(thumb_active)
                .width(SCROLLBAR_THUMB_WIDTH)
                .inset(SCROLLBAR_THUMB_INSET)
                .radius(SCROLLBAR_THUMB_RADIUS)
                .min_length(SCROLLBAR_MIN_THUMB_LENGTH)
        })
}

/// Calculated geometry for drawing a scrollbar thumb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarGeometry {
    pub visible_rows: usize,
    pub max_top_row: usize,
    pub thumb_top: f32,
    pub thumb_height: f32,
}

/// Calculates scrollbar metrics for a given viewport height and row layout.
/// Returns None if the content fits entirely within the viewport.
pub fn calculate_scrollbar_geometry(viewport_height: f32, scroll_offset: usize, total_rows: usize, row_height: f32) -> Option<ScrollbarGeometry> {
    if viewport_height <= 0.0 || row_height <= 0.0 {
        return None;
    }
    let visible_rows = (viewport_height / row_height).floor() as usize;
    if total_rows <= visible_rows {
        return None;
    }
    let max_top_row = total_rows.saturating_sub(visible_rows.max(1));
    let ratio = (visible_rows as f64 / total_rows as f64).clamp(0.0, 1.0);
    let min_length_f64 = f64::from(f32::from(SCROLLBAR_MIN_THUMB_LENGTH));
    let thumb_h = (viewport_height as f64 * ratio).clamp(min_length_f64, viewport_height as f64) as f32;
    let max_thumb_top = (viewport_height - thumb_h).max(0.0);

    let scroll_ratio = if max_top_row > 0 {
        (scroll_offset as f64 / max_top_row as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_top = (scroll_ratio * max_thumb_top as f64) as f32;

    Some(ScrollbarGeometry {
        visible_rows,
        max_top_row,
        thumb_top,
        thumb_height: thumb_h,
    })
}

pub const SCROLLBAR_MARK_DEFAULT_HEIGHT: f32 = 2.0;
pub const SCROLLBAR_MARK_ACTIVE_HEIGHT: f32 = 3.0;

/// Horizontal lane for an overview tick mark inside the 12px vertical scrollbar track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollbarMarkLane {
    Full,
    Left,
    Right,
}

/// Returns `(x_inset, width)` in pixels relative to the scrollbar's left edge.
#[inline]
pub const fn scrollbar_mark_lane_geometry(lane: ScrollbarMarkLane) -> (Pixels, Pixels) {
    match lane {
        ScrollbarMarkLane::Full => (SCROLLBAR_THUMB_INSET, SCROLLBAR_THUMB_WIDTH),
        ScrollbarMarkLane::Left => (px(1.0), px(4.0)),
        ScrollbarMarkLane::Right => (px(7.0), px(4.0)),
    }
}

/// An overview tick mark rendered along the vertical scrollbar track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarMark {
    /// Normalized position along the track (`0.0` = top, `1.0` = bottom).
    pub position: f32,
    pub color: Hsla,
    pub lane: ScrollbarMarkLane,
    pub height: f32,
}

impl ScrollbarMark {
    pub const fn new(position: f32, color: Hsla) -> Self {
        Self {
            position,
            color,
            lane: ScrollbarMarkLane::Full,
            height: SCROLLBAR_MARK_DEFAULT_HEIGHT,
        }
    }

    pub const fn with_lane(mut self, lane: ScrollbarMarkLane) -> Self {
        self.lane = lane;
        self
    }

    pub const fn with_height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ScrollbarPaintLayer {
    Track {
        bounds: Bounds<Pixels>,
        color: Hsla,
    },
    OverviewMark {
        bounds: Bounds<Pixels>,
        color: Hsla,
    },
    Thumb {
        bounds: Bounds<Pixels>,
        color: Hsla,
        corner_radius: Pixels,
    },
}

/// Parameters and builder for painting a vertical scrollbar on a GPUI canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasScrollbar<'a> {
    pub bounds: Bounds<Pixels>,
    pub scroll_offset: usize,
    pub total_rows: usize,
    pub row_height: f32,
    pub is_dragging: bool,
    pub is_hovered: bool,
    pub overview_marks: &'a [ScrollbarMark],
}

impl<'a> CanvasScrollbar<'a> {
    /// Creates a new `CanvasScrollbar` with default dragging and hovered state set to false.
    pub fn new(bounds: Bounds<Pixels>, scroll_offset: usize, total_rows: usize, row_height: f32) -> Self {
        Self {
            bounds,
            scroll_offset,
            total_rows,
            row_height,
            is_dragging: false,
            is_hovered: false,
            overview_marks: &[],
        }
    }

    /// Sets whether the scrollbar thumb is currently being dragged.
    pub fn dragging(mut self, is_dragging: bool) -> Self {
        self.is_dragging = is_dragging;
        self
    }

    /// Sets whether the mouse is currently hovering over the scrollbar.
    pub fn hovered(mut self, is_hovered: bool) -> Self {
        self.is_hovered = is_hovered;
        self
    }

    /// Attaches normalized overview marks to paint along the scrollbar track.
    pub fn overview_marks(mut self, overview_marks: &'a [ScrollbarMark]) -> Self {
        self.overview_marks = overview_marks;
        self
    }

    /// Emits scrollbar layers in back-to-front order so the thumb always stays visible above overview marks.
    fn for_each_paint_layer(&self, theme: &Theme, mut emit: impl FnMut(ScrollbarPaintLayer)) {
        let list_h = f32::from(self.bounds.size.height);
        if list_h <= 0.0 {
            return;
        }
        let geom = calculate_scrollbar_geometry(list_h, self.scroll_offset, self.total_rows, self.row_height);
        if geom.is_none() && self.overview_marks.is_empty() {
            return;
        }

        let bar_w = SCROLLBAR_WIDTH;
        let bar_x = self.bounds.right() - bar_w;
        let bar_bounds = Bounds::new(point(bar_x, self.bounds.top()), size(bar_w, self.bounds.size.height));

        let track_color = scrollbar_track_color(self.is_hovered, self.is_dragging, theme);
        emit(ScrollbarPaintLayer::Track {
            bounds: bar_bounds,
            color: track_color,
        });

        for mark in self.overview_marks {
            let h = mark.height.max(1.0);
            let usable_h = (list_h - h).max(0.0);
            let y = self.bounds.top() + px(mark.position.clamp(0.0, 1.0) * usable_h);
            let (lane_x, lane_w) = scrollbar_mark_lane_geometry(mark.lane);
            let mark_bounds = Bounds::new(point(bar_x + lane_x, y), size(lane_w, px(h)));
            emit(ScrollbarPaintLayer::OverviewMark {
                bounds: mark_bounds,
                color: mark.color,
            });
        }

        if let Some(geom) = geom {
            let thumb_bounds = Bounds::new(
                point(bar_x + SCROLLBAR_THUMB_INSET, self.bounds.top() + px(geom.thumb_top)),
                size(SCROLLBAR_THUMB_WIDTH, px(geom.thumb_height)),
            );
            let thumb_color = scrollbar_thumb_color(self.is_hovered, self.is_dragging, theme);
            emit(ScrollbarPaintLayer::Thumb {
                bounds: thumb_bounds,
                color: thumb_color,
                corner_radius: SCROLLBAR_THUMB_RADIUS,
            });
        }
    }

    /// Paints the vertical scrollbar onto the window canvas.
    pub fn paint(&self, theme: &Theme, window: &mut Window) {
        self.for_each_paint_layer(theme, |layer| match layer {
            ScrollbarPaintLayer::Track { bounds, color } | ScrollbarPaintLayer::OverviewMark { bounds, color } => {
                window.paint_quad(fill(bounds, color));
            }
            ScrollbarPaintLayer::Thumb { bounds, color, corner_radius } => {
                let mut quad = fill(bounds, color);
                quad.corner_radii = Corners::all(corner_radius);
                window.paint_quad(quad);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_scrollbar_geometry_hidden_when_content_fits() {
        // Viewport 500px, 20 rows of height 20px = 400px total, fits inside 500px
        assert_eq!(calculate_scrollbar_geometry(500.0, 0, 20, 20.0), None);

        // Exactly fits (25 rows * 20px = 500px)
        assert_eq!(calculate_scrollbar_geometry(500.0, 0, 25, 20.0), None);

        // Zero or negative viewport height
        assert_eq!(calculate_scrollbar_geometry(0.0, 0, 100, 20.0), None);
        assert_eq!(calculate_scrollbar_geometry(-100.0, 0, 100, 20.0), None);
    }

    #[test]
    fn test_calculate_scrollbar_geometry_visible_metrics() {
        // Viewport 400px, 100 total rows, 20px row height -> 20 visible rows, max_top_row = 80
        let geom = calculate_scrollbar_geometry(400.0, 0, 100, 20.0).expect("should be visible");
        assert_eq!(geom.visible_rows, 20);
        assert_eq!(geom.max_top_row, 80);
        assert_eq!(geom.thumb_top, 0.0);
        // ratio = 20 / 100 = 0.2, thumb_h = 400 * 0.2 = 80.0
        assert_eq!(geom.thumb_height, 80.0);

        // At end: scroll_offset = 80
        let geom_end = calculate_scrollbar_geometry(400.0, 80, 100, 20.0).expect("should be visible");
        assert_eq!(geom_end.thumb_top, 400.0 - 80.0);

        // Visual map with small pixel_size (e.g. 2px, 500 rows, 200px viewport -> 100 visible rows)
        let geom_map = calculate_scrollbar_geometry(200.0, 50, 500, 2.0).expect("should be visible");
        assert_eq!(geom_map.visible_rows, 100);
        assert_eq!(geom_map.max_top_row, 400);
        // ratio = 100 / 500 = 0.2, thumb_h = 200 * 0.2 = 40.0
        assert_eq!(geom_map.thumb_height, 40.0);
        // thumb_top = (50 / 400) * (200 - 40) = 0.125 * 160 = 20.0
        assert_eq!(geom_map.thumb_top, 20.0);
    }

    #[test]
    fn test_scrollbar_colors_and_styles() {
        use crate::assets::Assets;
        use crate::settings::{DEFAULT_DARK_THEME, DEFAULT_LIGHT_THEME};
        use crate::theme::load_themes_from_assets;

        let registry = load_themes_from_assets(&Assets);
        for name in [DEFAULT_LIGHT_THEME, DEFAULT_DARK_THEME] {
            let config = registry.themes().get(name).expect("default theme should exist");
            let mut theme = Theme::default();
            theme.apply_config(config);

            let track_idle = scrollbar_track_color(false, false, &theme);
            let track_hover = scrollbar_track_color(true, false, &theme);
            let track_active = scrollbar_track_color(false, true, &theme);

            assert_eq!(track_idle, theme.scrollbar);
            assert_ne!(track_hover, track_idle);
            assert_ne!(track_active, track_hover);
            assert!(track_hover.a > track_idle.a);
            assert!(track_active.a > track_hover.a);

            let thumb_idle = scrollbar_thumb_color(false, false, &theme);
            let thumb_hover = scrollbar_thumb_color(true, false, &theme);
            let thumb_active = scrollbar_thumb_color(false, true, &theme);

            assert_eq!(thumb_idle, theme.scrollbar_thumb);
            assert_eq!(thumb_hover, theme.scrollbar_thumb_hover);
            assert_eq!(thumb_active, Hsla { a: 0.75, ..theme.primary });
            assert_ne!(thumb_hover, thumb_idle);
            assert_ne!(thumb_active, thumb_hover);

            let _styles = common_scrollbar_styles(&theme);
        }

        assert_eq!(SCROLLBAR_WIDTH, px(12.0));
        assert_eq!(SCROLLBAR_THUMB_WIDTH, px(8.0));
        assert_eq!(SCROLLBAR_THUMB_INSET, px(2.0));
        assert_eq!(SCROLLBAR_THUMB_RADIUS, px(4.0));
    }

    #[test]
    fn test_canvas_scrollbar_builder() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(400.0)));
        let marks = [ScrollbarMark::new(0.5, gpui_kit::hsla(0.1, 0.9, 0.5, 1.0))];
        let sb = CanvasScrollbar::new(bounds, 10, 100, 20.0).dragging(true).hovered(true).overview_marks(&marks);

        assert_eq!(sb.scroll_offset, 10);
        assert_eq!(sb.total_rows, 100);
        assert_eq!(sb.row_height, 20.0);
        assert!(sb.is_dragging);
        assert!(sb.is_hovered);
        assert_eq!(sb.overview_marks, &marks);
    }

    #[test]
    fn test_scrollbar_mark_lane_geometry_and_builder() {
        let (full_x, full_w) = scrollbar_mark_lane_geometry(ScrollbarMarkLane::Full);
        assert_eq!((full_x, full_w), (px(2.0), px(8.0)));
        assert!(full_x + full_w <= SCROLLBAR_WIDTH);

        let (left_x, left_w) = scrollbar_mark_lane_geometry(ScrollbarMarkLane::Left);
        assert_eq!((left_x, left_w), (px(1.0), px(4.0)));
        assert!(left_x >= px(0.0));

        let (right_x, right_w) = scrollbar_mark_lane_geometry(ScrollbarMarkLane::Right);
        assert_eq!((right_x, right_w), (px(7.0), px(4.0)));
        assert!(right_x + right_w <= SCROLLBAR_WIDTH);

        // Dual lanes do not overlap and preserve a 2px gap between left and right tracks.
        assert_eq!(left_x + left_w + px(2.0), right_x);

        let color = gpui_kit::hsla(0.76, 0.80, 0.65, 1.0);
        let default_mark = ScrollbarMark::new(0.25, color);
        assert_eq!(default_mark.lane, ScrollbarMarkLane::Full);
        assert_eq!(default_mark.height, SCROLLBAR_MARK_DEFAULT_HEIGHT);

        let active_right = ScrollbarMark::new(0.75, color)
            .with_lane(ScrollbarMarkLane::Right)
            .with_height(SCROLLBAR_MARK_ACTIVE_HEIGHT);
        assert_eq!(active_right.lane, ScrollbarMarkLane::Right);
        assert_eq!(active_right.height, SCROLLBAR_MARK_ACTIVE_HEIGHT);
    }

    #[test]
    fn test_canvas_scrollbar_paints_thumb_above_overview_marks() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(400.0)));
        let theme = Theme::default();
        let mark_color = gpui_kit::hsla(0.12, 0.85, 0.55, 1.0);
        let active_color = gpui_kit::hsla(0.12, 0.95, 0.78, 1.0);
        let marks = [
            ScrollbarMark::new(0.05, mark_color),
            ScrollbarMark::new(0.50, active_color)
                .with_lane(ScrollbarMarkLane::Right)
                .with_height(SCROLLBAR_MARK_ACTIVE_HEIGHT),
        ];

        let bar_x = px(188.0);
        let (full_x, full_w) = scrollbar_mark_lane_geometry(ScrollbarMarkLane::Full);
        let (right_x, right_w) = scrollbar_mark_lane_geometry(ScrollbarMarkLane::Right);

        // Case 1a: content fits in viewport and no overview marks -> no layers emitted.
        let mut non_scrollable_empty_layers = Vec::new();
        CanvasScrollbar::new(bounds, 0, 10, 20.0).for_each_paint_layer(&theme, |layer| non_scrollable_empty_layers.push(layer));
        assert!(non_scrollable_empty_layers.is_empty());

        // Case 1b: content fits in viewport with overview marks -> Track and marks emitted, no Thumb.
        let mut non_scrollable_layers = Vec::new();
        CanvasScrollbar::new(bounds, 0, 10, 20.0)
            .overview_marks(&marks)
            .for_each_paint_layer(&theme, |layer| non_scrollable_layers.push(layer));
        assert_eq!(
            non_scrollable_layers,
            vec![
                ScrollbarPaintLayer::Track {
                    bounds: Bounds::new(point(bar_x, px(0.0)), size(SCROLLBAR_WIDTH, px(400.0))),
                    color: scrollbar_track_color(false, false, &theme),
                },
                ScrollbarPaintLayer::OverviewMark {
                    bounds: Bounds::new(
                        point(bar_x + full_x, px(0.05 * (400.0 - SCROLLBAR_MARK_DEFAULT_HEIGHT))),
                        size(full_w, px(SCROLLBAR_MARK_DEFAULT_HEIGHT)),
                    ),
                    color: mark_color,
                },
                ScrollbarPaintLayer::OverviewMark {
                    bounds: Bounds::new(
                        point(bar_x + right_x, px(0.50 * (400.0 - SCROLLBAR_MARK_ACTIVE_HEIGHT))),
                        size(right_w, px(SCROLLBAR_MARK_ACTIVE_HEIGHT)),
                    ),
                    color: active_color,
                },
            ]
        );

        // Case 2: scrollable content with an overview mark overlapping the thumb -> Track, marks, Thumb.
        let mut layers = Vec::new();
        CanvasScrollbar::new(bounds, 0, 100, 20.0)
            .overview_marks(&marks)
            .for_each_paint_layer(&theme, |layer| layers.push(layer));

        assert_eq!(
            layers,
            vec![
                ScrollbarPaintLayer::Track {
                    bounds: Bounds::new(point(bar_x, px(0.0)), size(SCROLLBAR_WIDTH, px(400.0))),
                    color: scrollbar_track_color(false, false, &theme),
                },
                ScrollbarPaintLayer::OverviewMark {
                    bounds: Bounds::new(
                        point(bar_x + full_x, px(0.05 * (400.0 - SCROLLBAR_MARK_DEFAULT_HEIGHT))),
                        size(full_w, px(SCROLLBAR_MARK_DEFAULT_HEIGHT)),
                    ),
                    color: mark_color,
                },
                ScrollbarPaintLayer::OverviewMark {
                    bounds: Bounds::new(
                        point(bar_x + right_x, px(0.50 * (400.0 - SCROLLBAR_MARK_ACTIVE_HEIGHT))),
                        size(right_w, px(SCROLLBAR_MARK_ACTIVE_HEIGHT)),
                    ),
                    color: active_color,
                },
                ScrollbarPaintLayer::Thumb {
                    bounds: Bounds::new(point(bar_x + SCROLLBAR_THUMB_INSET, px(0.0)), size(SCROLLBAR_THUMB_WIDTH, px(80.0))),
                    color: scrollbar_thumb_color(false, false, &theme),
                    corner_radius: SCROLLBAR_THUMB_RADIUS,
                },
            ]
        );
    }
}
