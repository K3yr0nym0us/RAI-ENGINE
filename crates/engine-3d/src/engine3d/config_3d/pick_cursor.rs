//! Coalescing of cursor-driven picking: hover and tool previews are resolved
//! at most once per rendered frame with the latest pointer position, and hover
//! picking is suspended (cleared, then re-picked on stop) while the camera is
//! being flown or looked around.

use super::*;

/// Action the engine resolves for one rendered frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum CursorPickAction {
    None,
    Hover(f32, f32),
    ClearHover,
}

/// Pure frame-coalescing state for hover and tool-preview picks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CursorPickState {
    hover_pending: Option<(f32, f32)>,
    hover_last: Option<(f32, f32)>,
    tool_pending: Option<(f32, f32)>,
    hover_suspended: bool,
}

impl CursorPickState {
    /// Records a cursor move eligible for hover without picking yet. Keeps
    /// the last position even while suspended so stopping the flight re-picks.
    pub(crate) fn record_hover(&mut self, pos: (f32, f32)) {
        self.hover_last = Some(pos);
        self.hover_pending = (!self.hover_suspended).then_some(pos);
    }

    /// Records a cursor move for the active tool preview (ghost/sculpt/cut/
    /// terraform cursor). Only the latest position before the frame is kept.
    pub(crate) fn record_tool(&mut self, pos: (f32, f32)) {
        self.tool_pending = Some(pos);
    }

    pub(crate) fn take_tool_pending(&mut self) -> Option<(f32, f32)> {
        self.tool_pending.take()
    }

    /// Takes the pending tool preview unless picking is suspended (flying).
    pub(crate) fn take_tool_pending_unless(&mut self, suspended: bool) -> Option<(f32, f32)> {
        if suspended {
            None
        } else {
            self.tool_pending.take()
        }
    }

    /// Single decision for this frame. While `camera_flying` the hover is
    /// cleared and pending moves are dropped; the first frame after it stops
    /// re-picks at the last known cursor position.
    pub(crate) fn next_action(&mut self, camera_flying: bool) -> CursorPickAction {
        if camera_flying {
            self.hover_pending = None;
            self.hover_suspended = true;
            return CursorPickAction::ClearHover;
        }
        if let Some(pos) = self.hover_pending.take() {
            self.hover_suspended = false;
            return CursorPickAction::Hover(pos.0, pos.1);
        }
        if self.hover_suspended {
            self.hover_suspended = false;
            if let Some(pos) = self.hover_last {
                return CursorPickAction::Hover(pos.0, pos.1);
            }
        }
        CursorPickAction::None
    }
}

impl State {
    pub(crate) fn record_hover_cursor(&mut self, pos: (f32, f32)) {
        self.cursor_pick.record_hover(pos);
    }

    pub(crate) fn record_tool_cursor(&mut self, pos: (f32, f32)) {
        self.cursor_pick.record_tool(pos);
    }

    /// Applies any pending tool-preview move now, so a click/sculpt press uses
    /// the exact pointer position even when the frame has not run yet.
    pub(crate) fn flush_pending_tool_cursor(&mut self) {
        if let Some((x, y)) = self.cursor_pick.take_tool_pending() {
            self.update_tool_overlay_cursor_3d(x, y);
        }
    }

    /// Runs at most one hover pick and one tool-preview update per frame.
    pub(crate) fn update_cursor_pick(&mut self, camera_flying: bool) {
        if self.is_preview_playing() || self.player_ui_edit_active {
            return;
        }
        if let Some((x, y)) = self.cursor_pick.take_tool_pending_unless(camera_flying) {
            self.update_tool_overlay_cursor_3d(x, y);
        }
        match self.cursor_pick.next_action(camera_flying) {
            CursorPickAction::Hover(x, y) => self.update_hover(x, y),
            CursorPickAction::ClearHover => self.clear_cursor_hover(),
            CursorPickAction::None => {}
        }
    }

    fn clear_cursor_hover(&mut self) {
        let had_hover = self.hovered_entity.take().is_some();
        self.hovered_emitter = None;
        self.hovered_gizmo_axis = None;
        if had_hover {
            send_event(&EngineEvent::EntityUnhovered);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_moves_before_a_frame_resolve_once_at_the_latest_position() {
        let mut state = CursorPickState::default();
        state.record_hover((1.0, 2.0));
        state.record_hover((30.0, 40.0));
        state.record_hover((100.0, 120.0));
        assert_eq!(
            state.next_action(false),
            CursorPickAction::Hover(100.0, 120.0)
        );
        assert_eq!(state.next_action(false), CursorPickAction::None);
    }

    #[test]
    fn flying_clears_hover_and_stops_picking() {
        let mut state = CursorPickState::default();
        state.record_hover((10.0, 20.0));
        assert_eq!(state.next_action(true), CursorPickAction::ClearHover);
        state.record_hover((50.0, 60.0));
        assert_eq!(state.next_action(true), CursorPickAction::ClearHover);
        assert_eq!(state.next_action(true), CursorPickAction::ClearHover);
    }

    #[test]
    fn stopping_the_flight_repicks_at_the_last_cursor_position() {
        let mut state = CursorPickState::default();
        state.record_hover((10.0, 20.0));
        assert_eq!(state.next_action(true), CursorPickAction::ClearHover);
        state.record_hover((50.0, 60.0));
        assert_eq!(state.next_action(true), CursorPickAction::ClearHover);
        assert_eq!(
            state.next_action(false),
            CursorPickAction::Hover(50.0, 60.0),
            "re-pick once when the camera stops"
        );
        assert_eq!(state.next_action(false), CursorPickAction::None);
    }

    #[test]
    fn stopping_without_movement_still_repicks_at_the_last_position() {
        let mut state = CursorPickState::default();
        state.record_hover((10.0, 20.0));
        assert_eq!(
            state.next_action(false),
            CursorPickAction::Hover(10.0, 20.0)
        );
        assert_eq!(state.next_action(true), CursorPickAction::ClearHover);
        assert_eq!(
            state.next_action(false),
            CursorPickAction::Hover(10.0, 20.0)
        );
        assert_eq!(state.next_action(false), CursorPickAction::None);
    }

    #[test]
    fn tool_preview_moves_coalesce_and_keep_the_latest() {
        let mut state = CursorPickState::default();
        state.record_tool((1.0, 1.0));
        state.record_tool((8.0, 9.0));
        assert_eq!(state.take_tool_pending(), Some((8.0, 9.0)));
        assert_eq!(state.take_tool_pending(), None);
    }

    #[test]
    fn tool_preview_pick_waits_while_flying_and_resolves_once_after() {
        let mut state = CursorPickState::default();
        state.record_tool((4.0, 5.0));
        state.record_tool((12.0, 14.0));
        assert_eq!(state.take_tool_pending_unless(true), None);
        assert_eq!(state.take_tool_pending_unless(true), None);
        assert_eq!(state.take_tool_pending_unless(false), Some((12.0, 14.0)));
        assert_eq!(state.take_tool_pending_unless(false), None);
    }
}
