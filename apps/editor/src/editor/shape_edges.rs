//! Cube edge rounding state shared by the Shape inspector and metadata sync.
//!
//! Edge order matches the engine contract: 0..=3 vertical (front_left,
//! front_right, back_right, back_left), 4..=7 top, 8..=11 bottom.

use serde_json::{Value, json};

pub(crate) const EDGE_COUNT: usize = 12;
pub(crate) const EDGE_RADIUS_EPSILON: f32 = 0.0005;

pub(crate) const EDGE_NAMES: [&str; EDGE_COUNT] = [
    "front_left",
    "front_right",
    "back_right",
    "back_left",
    "top_front",
    "top_right",
    "top_back",
    "top_left",
    "bottom_front",
    "bottom_right",
    "bottom_back",
    "bottom_left",
];

pub(crate) const VERTICAL_EDGES: [usize; 4] = [0, 1, 2, 3];
pub(crate) const TOP_EDGES: [usize; 4] = [4, 5, 6, 7];
pub(crate) const BOTTOM_EDGES: [usize; 4] = [8, 9, 10, 11];
pub(crate) const ALL_EDGES: [usize; EDGE_COUNT] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

fn sanitize_radius(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

pub(crate) fn edge_index(name: &str) -> Option<usize> {
    EDGE_NAMES.iter().position(|edge| *edge == name)
}

pub(crate) fn parse_edge_radii(box_shape: &Value) -> [f32; EDGE_COUNT] {
    let mut radii = [0.0; EDGE_COUNT];
    if let Some(list) = box_shape.get("edge_radii").and_then(Value::as_array) {
        for (slot, value) in radii.iter_mut().zip(list) {
            if let Some(value) = value.as_f64() {
                *slot = sanitize_radius(value as f32);
            }
        }
    }
    radii
}

pub(crate) fn write_edge_radii(box_shape: &mut Value, radii: &[f32; EDGE_COUNT]) {
    if let Some(object) = box_shape.as_object_mut() {
        let clean = radii.map(sanitize_radius);
        object.insert("edge_radii".to_string(), json!(clean));
    }
}

/// Applies a `set_edge_radius` payload to a raw box_shape object (used when
/// the editor mirrors the engine state into entity metadata).
pub(crate) fn apply_radius_to_shape(box_shape: &mut Value, edges: &[String], radius: f32) {
    let mut radii = parse_edge_radii(box_shape);
    let radius = sanitize_radius(radius);
    for name in edges {
        if let Some(index) = edge_index(name) {
            radii[index] = radius;
        }
    }
    write_edge_radii(box_shape, &radii);
}

/// Commit produced by the editor for one `set_edge_radius` command.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EdgeRadiusCommit {
    pub edges: Vec<&'static str>,
    pub radius: f32,
}

impl EdgeRadiusCommit {
    pub fn command(&self, id: u64) -> Value {
        json!({
            "cmd": "set_edge_radius",
            "id": id,
            "edges": &self.edges,
            "radius": self.radius,
        })
    }
}

/// Per-entity edge rounding UI state. Radii are edited locally while the
/// slider is dragged and committed to the engine on release.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EdgeRadiiState {
    pub radii: [f32; EDGE_COUNT],
    pub selected: [bool; EDGE_COUNT],
    pub slider: f32,
    slider_dirty: bool,
    /// Whether the incoming box_shape carried an `edge_radii` key.
    has_edge_data: bool,
}

impl Default for EdgeRadiiState {
    fn default() -> Self {
        Self {
            radii: [0.0; EDGE_COUNT],
            selected: [false; EDGE_COUNT],
            slider: 0.0,
            slider_dirty: false,
            has_edge_data: false,
        }
    }
}

impl EdgeRadiiState {
    /// Syncs values from the entity's raw `box_shape` object. Changing entity
    /// clears the edge selection; in-place value updates keep it.
    pub fn sync_from_box_shape(&mut self, box_shape: Option<&Value>, entity_changed: bool) {
        let incoming = box_shape.map(parse_edge_radii).unwrap_or_default();
        let present = box_shape.is_some_and(|shape| shape.get("edge_radii").is_some());
        if entity_changed {
            self.selected = [false; EDGE_COUNT];
            self.slider_dirty = false;
        }
        if self.radii != incoming {
            self.radii = incoming;
            if !self.slider_dirty {
                self.refresh_slider_from_selection();
            }
        }
        if entity_changed {
            self.refresh_slider_from_selection();
        }
        self.has_edge_data = present;
    }

    pub fn has_edge_data(&self) -> bool {
        self.has_edge_data
            || self
                .radii
                .iter()
                .any(|radius| *radius > EDGE_RADIUS_EPSILON)
    }

    pub fn has_selection(&self) -> bool {
        self.selected.iter().any(|selected| *selected)
    }

    pub fn has_rounding(&self) -> bool {
        self.radii
            .iter()
            .any(|radius| *radius > EDGE_RADIUS_EPSILON)
    }

    pub fn selected_names(&self) -> Vec<&'static str> {
        self.selected
            .iter()
            .enumerate()
            .filter_map(|(index, selected)| selected.then_some(EDGE_NAMES[index]))
            .collect()
    }

    fn first_selected_radius(&self) -> Option<f32> {
        self.selected
            .iter()
            .enumerate()
            .find_map(|(index, selected)| selected.then_some(self.radii[index]))
    }

    fn refresh_slider_from_selection(&mut self) {
        self.slider = self.first_selected_radius().unwrap_or(0.0);
    }

    pub fn toggle_edge(&mut self, edge: usize) {
        if edge >= EDGE_COUNT {
            return;
        }
        self.selected[edge] = !self.selected[edge];
        self.slider = if self.selected[edge] {
            self.radii[edge]
        } else {
            self.first_selected_radius().unwrap_or(0.0)
        };
    }

    /// Replaces the selection with one of the preset groups and points the
    /// slider at its first edge.
    pub fn select_group(&mut self, edges: &[usize]) {
        self.selected = [false; EDGE_COUNT];
        for edge in edges {
            if *edge < EDGE_COUNT {
                self.selected[*edge] = true;
            }
        }
        self.refresh_slider_from_selection();
    }

    /// Updates the local radii of every selected edge and marks the slider
    /// dirty until the pointer is released.
    pub fn set_slider(&mut self, value: f32) {
        let value = sanitize_radius(value);
        if (value - self.slider).abs() <= 1e-7 {
            return;
        }
        self.slider = value;
        let mut changed = false;
        for (index, selected) in self.selected.iter().enumerate() {
            if *selected && (self.radii[index] - value).abs() > 1e-7 {
                self.radii[index] = value;
                changed = true;
            }
        }
        if changed {
            self.slider_dirty = true;
            self.has_edge_data = true;
        }
    }

    /// Returns the pending command once the slider is no longer held down.
    pub fn take_slider_commit(&mut self, pointer_down: bool) -> Option<EdgeRadiusCommit> {
        if !self.slider_dirty || pointer_down {
            return None;
        }
        self.slider_dirty = false;
        let edges = self.selected_names();
        if edges.is_empty() {
            return None;
        }
        Some(EdgeRadiusCommit {
            edges,
            radius: self.slider,
        })
    }

    /// Clears every edge radius; the returned commit rounds all 12 edges to 0.
    pub fn reset_all(&mut self) -> EdgeRadiusCommit {
        self.radii = [0.0; EDGE_COUNT];
        self.slider = 0.0;
        self.slider_dirty = false;
        self.has_edge_data = true;
        EdgeRadiusCommit {
            edges: EDGE_NAMES.to_vec(),
            radius: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_names_follow_the_engine_order() {
        assert_eq!(
            EDGE_NAMES,
            [
                "front_left",
                "front_right",
                "back_right",
                "back_left",
                "top_front",
                "top_right",
                "top_back",
                "top_left",
                "bottom_front",
                "bottom_right",
                "bottom_back",
                "bottom_left",
            ]
        );
        for (index, name) in EDGE_NAMES.iter().enumerate() {
            assert_eq!(edge_index(name), Some(index));
        }
        assert_eq!(edge_index("diagonal"), None);
    }

    #[test]
    fn parsing_and_writing_radii_round_trip_and_sanitize() {
        let shape = json!({ "shape": "cube" });
        assert_eq!(parse_edge_radii(&shape), [0.0; EDGE_COUNT]);

        let mut shape = json!({
            "shape": "cube",
            "edge_radii": [0.1, 0.2, -1.0, "bad", 0.3],
        });
        let mut radii = parse_edge_radii(&shape);
        assert_eq!(radii[0], 0.1);
        assert_eq!(radii[1], 0.2);
        assert_eq!(radii[2], 0.0);
        assert_eq!(radii[3], 0.0);
        assert_eq!(radii[4], 0.3);
        assert_eq!(radii[5], 0.0);
        radii[11] = 0.25;
        write_edge_radii(&mut shape, &radii);
        assert_eq!(parse_edge_radii(&shape), radii);
        assert_eq!(shape["edge_radii"].as_array().map(Vec::len), Some(12));
    }

    #[test]
    fn radius_command_updates_only_listed_edges() {
        let mut shape = json!({
            "shape": "cube",
            "edge_radii": [0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        });
        apply_radius_to_shape(
            &mut shape,
            &["top_front".to_string(), "top_right".to_string()],
            0.4,
        );
        let radii = parse_edge_radii(&shape);
        assert_eq!(radii[0], 0.1);
        assert_eq!(radii[4], 0.4);
        assert_eq!(radii[5], 0.4);
        assert_eq!(radii[6], 0.0);
    }

    #[test]
    fn sync_loads_radii_and_clears_selection_only_on_entity_change() {
        let mut state = EdgeRadiiState::default();
        let shape = json!({
            "shape": "cube",
            "edge_radii": [0.0, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        });
        state.sync_from_box_shape(Some(&shape), true);
        assert_eq!(state.radii[1], 0.2);
        assert!(state.has_edge_data());
        state.toggle_edge(1);
        assert!(state.selected[1]);
        assert_eq!(state.slider, 0.2);

        let updated = json!({
            "shape": "cube",
            "edge_radii": [0.0, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        });
        state.sync_from_box_shape(Some(&updated), false);
        assert!(state.selected[1], "same entity keeps selection");
        assert_eq!(state.radii[1], 0.3);
        assert_eq!(state.slider, 0.3);

        state.sync_from_box_shape(Some(&updated), true);
        assert!(!state.has_selection());
        assert_eq!(state.slider, 0.0);
    }

    #[test]
    fn slider_updates_selected_edges_and_commits_on_release() {
        let mut state = EdgeRadiiState::default();
        state.select_group(&TOP_EDGES);
        assert_eq!(
            state.selected_names(),
            ["top_front", "top_right", "top_back", "top_left"]
        );
        state.set_slider(0.25);
        assert_eq!(state.radii[4], 0.25);
        assert_eq!(state.radii[7], 0.25);
        assert_eq!(state.radii[0], 0.0);
        assert!(state.take_slider_commit(true).is_none());
        let commit = state
            .take_slider_commit(false)
            .expect("release emits commit");
        assert_eq!(
            commit.edges,
            ["top_front", "top_right", "top_back", "top_left"]
        );
        assert_eq!(commit.radius, 0.25);
        assert!(state.take_slider_commit(false).is_none());
        let command = commit.command(7);
        assert_eq!(command["cmd"], "set_edge_radius");
        assert_eq!(command["id"], 7);
        assert_eq!(command["radius"], 0.25);
        assert_eq!(command["edges"][0], "top_front");
        assert_eq!(command["edges"].as_array().map(Vec::len), Some(4));
    }

    #[test]
    fn edges_keep_independent_radii_across_group_changes() {
        let mut state = EdgeRadiiState::default();
        state.toggle_edge(0);
        state.set_slider(0.1);
        let _ = state.take_slider_commit(false);

        state.select_group(&VERTICAL_EDGES);
        assert!(state.selected[0] && state.selected[3]);
        assert_eq!(state.slider, 0.1);
        state.set_slider(0.2);
        let _ = state.take_slider_commit(false);
        assert_eq!(state.radii[0], 0.2);
        assert_eq!(state.radii[3], 0.2);
        assert_eq!(state.radii[4], 0.0);

        state.select_group(&BOTTOM_EDGES);
        state.set_slider(0.05);
        let _ = state.take_slider_commit(false);
        assert_eq!(state.radii[8], 0.05);
        assert_eq!(state.radii[11], 0.05);
        assert_eq!(state.radii[0], 0.2);
    }

    #[test]
    fn all_and_reset_cover_the_twelve_edges() {
        let mut state = EdgeRadiiState::default();
        state.select_group(&ALL_EDGES);
        assert_eq!(state.selected_names().len(), EDGE_COUNT);
        state.set_slider(0.5);
        let _ = state.take_slider_commit(false);
        assert!(state.has_rounding());
        let reset = state.reset_all();
        assert_eq!(reset.radius, 0.0);
        assert_eq!(reset.edges, EDGE_NAMES.to_vec());
        assert!(!state.has_rounding());
        assert_eq!(state.radii, [0.0; EDGE_COUNT]);
    }
}
