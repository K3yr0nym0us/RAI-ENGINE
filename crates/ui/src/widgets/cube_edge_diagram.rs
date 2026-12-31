//! Selectable isometric cube diagram for the 12 cube edges.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, vec2};

use crate::theme;

/// Fixed height of the diagram widget in pixels.
pub const CUBE_EDGE_DIAGRAM_HEIGHT: f32 = 230.0;

const EDGE_COUNT: usize = 12;
const PADDING: f32 = 14.0;
const HIT_TOLERANCE: f32 = 9.0;
const ROUNDED_EPSILON: f32 = 0.0005;
const DASH_LENGTH: f32 = 7.0;
const DASH_GAP: f32 = 4.5;
const INV_SQRT_2: f32 = std::f32::consts::FRAC_1_SQRT_2;
const INV_SQRT_6: f32 = 0.408_248_3;

/// Cube corners in local coordinates: right=+X, top=+Y, front=-Z.
const CORNERS: [[f32; 3]; 8] = [
    [-1.0, -1.0, -1.0], // 0 front_left_bottom
    [1.0, -1.0, -1.0],  // 1 front_right_bottom
    [1.0, -1.0, 1.0],   // 2 back_right_bottom
    [-1.0, -1.0, 1.0],  // 3 back_left_bottom
    [-1.0, 1.0, -1.0],  // 4 front_left_top
    [1.0, 1.0, -1.0],   // 5 front_right_top
    [1.0, 1.0, 1.0],    // 6 back_right_top
    [-1.0, 1.0, 1.0],   // 7 back_left_top
];

/// Edge endpoints in the engine's edge order.
const EDGE_CORNERS: [(usize, usize); EDGE_COUNT] = [
    (0, 4), // 0 front_left vertical
    (1, 5), // 1 front_right vertical
    (2, 6), // 2 back_right vertical
    (3, 7), // 3 back_left vertical
    (4, 5), // 4 top_front
    (5, 6), // 5 top_right
    (6, 7), // 6 top_back
    (4, 7), // 7 top_left
    (0, 1), // 8 bottom_front
    (1, 2), // 9 bottom_right
    (2, 3), // 10 bottom_back
    (3, 0), // 11 bottom_left
];

const HIDDEN_EDGES: [usize; 3] = [3, 10, 11];
const TOP_FACE: [usize; 4] = [4, 7, 6, 5];
const FRONT_FACE: [usize; 4] = [4, 0, 1, 5];
const RIGHT_FACE: [usize; 4] = [5, 6, 2, 1];

fn project_corner(corner: [f32; 3]) -> [f32; 2] {
    let [x, y, z] = corner;
    let horizontal = (x + z) * INV_SQRT_2;
    let vertical = (-x + 2.0 * y + z) * INV_SQRT_6;
    [horizontal, -vertical]
}

fn fitted_corners(rect: Rect) -> [Pos2; 8] {
    let projected = CORNERS.map(project_corner);
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for point in &projected {
        min_x = min_x.min(point[0]);
        max_x = max_x.max(point[0]);
        min_y = min_y.min(point[1]);
        max_y = max_y.max(point[1]);
    }
    let available_width = (rect.width() - 2.0 * PADDING).max(1.0);
    let available_height = (rect.height() - 2.0 * PADDING).max(1.0);
    let span_x = (max_x - min_x).max(0.001);
    let span_y = (max_y - min_y).max(0.001);
    let scale = (available_width / span_x).min(available_height / span_y);
    let projected_center_x = (min_x + max_x) * 0.5;
    let projected_center_y = (min_y + max_y) * 0.5;
    let center = rect.center();
    projected.map(|point| {
        Pos2::new(
            center.x + (point[0] - projected_center_x) * scale,
            center.y + (point[1] - projected_center_y) * scale,
        )
    })
}

fn edge_segments(rect: Rect) -> [(Pos2, Pos2); EDGE_COUNT] {
    let corners = fitted_corners(rect);
    EDGE_CORNERS.map(|(start, end)| (corners[start], corners[end]))
}

fn distance_to_segment(point: Pos2, start: Pos2, end: Pos2) -> f32 {
    let delta = end - start;
    let length_squared = delta.length_sq();
    if length_squared <= f32::EPSILON {
        return point.distance(start);
    }
    let t = ((point - start).dot(delta) / length_squared).clamp(0.0, 1.0);
    point.distance(start + delta * t)
}

fn hit_test(segments: &[(Pos2, Pos2); EDGE_COUNT], position: Pos2) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (index, (start, end)) in segments.iter().enumerate() {
        let distance = distance_to_segment(position, *start, *end);
        if distance > HIT_TOLERANCE {
            continue;
        }
        let closer = match best {
            None => true,
            Some((_, best_distance)) => distance < best_distance,
        };
        if closer {
            best = Some((index, distance));
        }
    }
    best.map(|(index, _)| index)
}

fn draw_edge(painter: &Painter, start: Pos2, end: Pos2, width: f32, color: Color32, dashed: bool) {
    let stroke = Stroke::new(width, color);
    if !dashed {
        painter.line_segment([start, end], stroke);
        return;
    }
    let delta = end - start;
    let length = delta.length();
    if length <= f32::EPSILON {
        return;
    }
    let direction = delta / length;
    let mut offset = 0.0;
    while offset < length {
        let dash_end = (offset + DASH_LENGTH).min(length);
        painter.line_segment(
            [start + direction * offset, start + direction * dash_end],
            stroke,
        );
        offset += DASH_LENGTH + DASH_GAP;
    }
}

/// Draws the isometric cube and returns the clicked edge index (0..12).
///
/// `radii` and `selected` follow the engine edge order. Edges with a positive
/// radius are marked green; selected edges are highlighted cyan.
pub fn cube_edge_diagram(
    ui: &mut egui::Ui,
    width: f32,
    radii: &[f32; EDGE_COUNT],
    selected: &[bool; EDGE_COUNT],
    hint: &str,
) -> Option<usize> {
    let (rect, response) = ui.allocate_exact_size(
        vec2(width.max(1.0), CUBE_EDGE_DIAGRAM_HEIGHT),
        Sense::click(),
    );
    let segments = edge_segments(rect);
    let hovered = response
        .hover_pos()
        .and_then(|position| hit_test(&segments, position));
    let clicked = if response.clicked() {
        response
            .interact_pointer_pos()
            .and_then(|position| hit_test(&segments, position))
    } else {
        None
    };
    let response = if hovered.is_some() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if !hint.is_empty() {
        let _ = response.on_hover_text(hint);
    }

    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::same(6),
        theme::ACCORDION_BG,
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );

    let corners = fitted_corners(rect);
    for (face, fill) in [
        (TOP_FACE, theme::ACCENT.linear_multiply(0.35)),
        (FRONT_FACE, theme::INFO.linear_multiply(0.14)),
        (RIGHT_FACE, theme::TEXT.linear_multiply(0.08)),
    ] {
        let points: Vec<Pos2> = face.iter().map(|index| corners[*index]).collect();
        painter.add(Shape::convex_polygon(points, fill, Stroke::NONE));
    }

    for (index, (start, end)) in segments.iter().enumerate() {
        let hidden = HIDDEN_EDGES.contains(&index);
        let is_selected = selected.get(index).copied().unwrap_or(false);
        let rounded = radii.get(index).copied().unwrap_or(0.0) > ROUNDED_EPSILON;
        let is_hovered = hovered == Some(index);

        if is_selected {
            draw_edge(
                &painter,
                *start,
                *end,
                10.0,
                theme::INFO.linear_multiply(0.35),
                hidden,
            );
        } else if is_hovered {
            draw_edge(
                &painter,
                *start,
                *end,
                10.0,
                theme::TEXT.linear_multiply(0.25),
                hidden,
            );
        }

        let width = if rounded {
            5.0
        } else if is_selected {
            3.5
        } else if is_hovered {
            3.0
        } else {
            2.0
        };
        let color = if rounded {
            theme::SUCCESS
        } else if is_selected {
            theme::INFO
        } else if is_hovered {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        };
        draw_edge(&painter, *start, *end, width, color, hidden);
    }

    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagram_rect() -> Rect {
        Rect::from_min_size(Pos2::new(0.0, 0.0), vec2(320.0, CUBE_EDGE_DIAGRAM_HEIGHT))
    }

    #[test]
    fn every_edge_midpoint_hits_its_own_edge() {
        let rect = diagram_rect();
        let segments = edge_segments(rect);
        for (index, (start, end)) in segments.iter().enumerate() {
            let midpoint = *start + (*end - *start) * 0.5;
            assert_eq!(
                hit_test(&segments, midpoint),
                Some(index),
                "midpoint of edge {index}"
            );
        }
    }

    #[test]
    fn hit_test_uses_tolerance_and_ignores_far_points() {
        let rect = diagram_rect();
        let segments = edge_segments(rect);
        let (start, end) = segments[0];
        let midpoint = start + (end - start) * 0.5;
        let delta = end - start;
        let perpendicular = vec2(-delta.y, delta.x).normalized();
        assert_eq!(hit_test(&segments, midpoint + perpendicular * 4.0), Some(0));
        assert_eq!(hit_test(&segments, midpoint + perpendicular * 30.0), None);
        assert_eq!(hit_test(&segments, rect.min + vec2(2.0, 2.0)), None);
    }

    #[test]
    fn all_twelve_edges_have_distinct_midpoints() {
        let segments = edge_segments(diagram_rect());
        let midpoints: Vec<Pos2> = segments
            .iter()
            .map(|(start, end)| *start + (*end - *start) * 0.5)
            .collect();
        for (index, point) in midpoints.iter().enumerate() {
            for other in midpoints.iter().skip(index + 1) {
                assert!(
                    point.distance(*other) > HIT_TOLERANCE * 2.0,
                    "midpoints too close at edge {index}"
                );
            }
        }
    }
}
