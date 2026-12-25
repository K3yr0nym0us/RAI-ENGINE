use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TouchAction {
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    Jump,
    Action,
    Pause,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchPoint {
    pub id: u64,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchEvent {
    pub id: u64,
    pub phase: TouchPhase,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TouchControlsState {
    pub move_center: Option<(f32, f32)>,
    pub move_pointer: Option<u64>,
    pub look_pointer: Option<u64>,
    pub look_last: Option<(f32, f32)>,
    pub look_delta: (f32, f32),
    pub pressed: HashSet<TouchAction>,
    pub pause_requested: bool,
    pub jump_requested: bool,
    pub action_requested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchLayout {
    pub width: f32,
    pub height: f32,
    pub joystick_radius: f32,
    pub button_size: f32,
}

impl TouchLayout {
    pub fn new(width: f32, height: f32) -> Self {
        let min_dim = width.min(height).max(1.0);
        Self {
            width,
            height,
            joystick_radius: (min_dim * 0.14).clamp(72.0, 160.0),
            button_size: (min_dim * 0.10).clamp(56.0, 120.0),
        }
    }

    pub fn joystick_center(&self) -> (f32, f32) {
        (
            self.joystick_radius * 1.25,
            self.height - self.joystick_radius * 1.25,
        )
    }

    pub fn jump_rect(&self) -> (f32, f32, f32, f32) {
        let s = self.button_size;
        (self.width - s * 1.5, self.height - s * 2.2, s, s)
    }

    pub fn action_rect(&self) -> (f32, f32, f32, f32) {
        let s = self.button_size;
        (self.width - s * 2.8, self.height - s * 1.2, s, s)
    }

    pub fn pause_rect(&self) -> (f32, f32, f32, f32) {
        let s = (self.button_size * 0.75).clamp(44.0, 96.0);
        (self.width - s - 16.0, 16.0, s, s)
    }
}

fn contains(rect: (f32, f32, f32, f32), x: f32, y: f32) -> bool {
    x >= rect.0 && x <= rect.0 + rect.2 && y >= rect.1 && y <= rect.1 + rect.3
}

pub fn apply_touch_event(state: &mut TouchControlsState, layout: TouchLayout, ev: TouchEvent) {
    match ev.phase {
        TouchPhase::Started => on_start(state, layout, ev),
        TouchPhase::Moved => on_move(state, layout, ev),
        TouchPhase::Ended | TouchPhase::Cancelled => on_end(state, layout, ev),
    }
}

fn on_start(state: &mut TouchControlsState, layout: TouchLayout, ev: TouchEvent) {
    if contains(layout.pause_rect(), ev.x, ev.y) {
        state.pause_requested = true;
        return;
    }
    if contains(layout.jump_rect(), ev.x, ev.y) {
        state.pressed.insert(TouchAction::Jump);
        state.jump_requested = true;
        return;
    }
    if contains(layout.action_rect(), ev.x, ev.y) {
        state.pressed.insert(TouchAction::Action);
        state.action_requested = true;
        return;
    }

    let (cx, cy) = layout.joystick_center();
    let dx = ev.x - cx;
    let dy = ev.y - cy;
    if dx * dx + dy * dy <= (layout.joystick_radius * 1.8).powi(2) && state.move_pointer.is_none() {
        state.move_pointer = Some(ev.id);
        state.move_center = Some((cx, cy));
        update_move_axes(state, layout, ev.x, ev.y);
        return;
    }

    // Right side: camera look.
    if ev.x >= layout.width * 0.45 && state.look_pointer.is_none() {
        state.look_pointer = Some(ev.id);
        state.look_last = Some((ev.x, ev.y));
    }
}

fn on_move(state: &mut TouchControlsState, layout: TouchLayout, ev: TouchEvent) {
    if Some(ev.id) == state.move_pointer {
        update_move_axes(state, layout, ev.x, ev.y);
        return;
    }
    if Some(ev.id) == state.look_pointer {
        if let Some((lx, ly)) = state.look_last {
            state.look_delta.0 += ev.x - lx;
            state.look_delta.1 += ev.y - ly;
        }
        state.look_last = Some((ev.x, ev.y));
    }
}

fn on_end(state: &mut TouchControlsState, layout: TouchLayout, ev: TouchEvent) {
    if Some(ev.id) == state.move_pointer {
        state.move_pointer = None;
        state.move_center = None;
        state.pressed.remove(&TouchAction::MoveUp);
        state.pressed.remove(&TouchAction::MoveDown);
        state.pressed.remove(&TouchAction::MoveLeft);
        state.pressed.remove(&TouchAction::MoveRight);
        return;
    }
    if Some(ev.id) == state.look_pointer {
        state.look_pointer = None;
        state.look_last = None;
        return;
    }
    // Button releases: if ended outside still release; simple model.
    if contains(layout.jump_rect(), ev.x, ev.y) || state.jump_requested {
        state.pressed.remove(&TouchAction::Jump);
    }
    if contains(layout.action_rect(), ev.x, ev.y) || state.action_requested {
        state.pressed.remove(&TouchAction::Action);
    }
}

fn update_move_axes(state: &mut TouchControlsState, layout: TouchLayout, x: f32, y: f32) {
    let (cx, cy) = state
        .move_center
        .unwrap_or_else(|| layout.joystick_center());
    let dx = x - cx;
    let dy = y - cy;
    let dead = layout.joystick_radius * 0.20;
    state.pressed.remove(&TouchAction::MoveLeft);
    state.pressed.remove(&TouchAction::MoveRight);
    state.pressed.remove(&TouchAction::MoveUp);
    state.pressed.remove(&TouchAction::MoveDown);
    if dx.abs() > dead {
        if dx < 0.0 {
            state.pressed.insert(TouchAction::MoveLeft);
        } else {
            state.pressed.insert(TouchAction::MoveRight);
        }
    }
    if dy.abs() > dead {
        // Screen Y grows downward: up means moving finger above center.
        if dy < 0.0 {
            state.pressed.insert(TouchAction::MoveUp);
        } else {
            state.pressed.insert(TouchAction::MoveDown);
        }
    }
}

pub fn take_look_delta(state: &mut TouchControlsState) -> (f32, f32) {
    let d = state.look_delta;
    state.look_delta = (0.0, 0.0);
    d
}

pub fn movement_axes(state: &TouchControlsState) -> (f32, f32) {
    let x = (if state.pressed.contains(&TouchAction::MoveRight) {
        1.0
    } else {
        0.0
    }) - (if state.pressed.contains(&TouchAction::MoveLeft) {
        1.0
    } else {
        0.0
    });
    let y = (if state.pressed.contains(&TouchAction::MoveUp) {
        1.0
    } else {
        0.0
    }) - (if state.pressed.contains(&TouchAction::MoveDown) {
        1.0
    } else {
        0.0
    });
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> TouchLayout {
        TouchLayout::new(1920.0, 1080.0)
    }

    #[test]
    fn joystick_left_and_up() {
        let mut st = TouchControlsState::default();
        let l = layout();
        let (cx, cy) = l.joystick_center();
        apply_touch_event(
            &mut st,
            l,
            TouchEvent {
                id: 1,
                phase: TouchPhase::Started,
                x: cx - 80.0,
                y: cy - 80.0,
            },
        );
        assert!(st.pressed.contains(&TouchAction::MoveLeft));
        assert!(st.pressed.contains(&TouchAction::MoveUp));
        assert_eq!(movement_axes(&st), (-1.0, 1.0));
        apply_touch_event(
            &mut st,
            l,
            TouchEvent {
                id: 1,
                phase: TouchPhase::Ended,
                x: cx - 80.0,
                y: cy - 80.0,
            },
        );
        assert!(st.pressed.is_empty());
    }

    #[test]
    fn look_drag_produces_delta() {
        let mut st = TouchControlsState::default();
        let l = layout();
        apply_touch_event(
            &mut st,
            l,
            TouchEvent {
                id: 2,
                phase: TouchPhase::Started,
                x: 1400.0,
                y: 500.0,
            },
        );
        apply_touch_event(
            &mut st,
            l,
            TouchEvent {
                id: 2,
                phase: TouchPhase::Moved,
                x: 1430.0,
                y: 490.0,
            },
        );
        let d = take_look_delta(&mut st);
        assert_eq!(d, (30.0, -10.0));
        assert_eq!(take_look_delta(&mut st), (0.0, 0.0));
    }

    #[test]
    fn jump_and_pause_buttons() {
        let mut st = TouchControlsState::default();
        let l = layout();
        let jr = l.jump_rect();
        apply_touch_event(
            &mut st,
            l,
            TouchEvent {
                id: 3,
                phase: TouchPhase::Started,
                x: jr.0 + 5.0,
                y: jr.1 + 5.0,
            },
        );
        assert!(st.pressed.contains(&TouchAction::Jump));
        assert!(st.jump_requested);
        let pr = l.pause_rect();
        apply_touch_event(
            &mut st,
            l,
            TouchEvent {
                id: 4,
                phase: TouchPhase::Started,
                x: pr.0 + 2.0,
                y: pr.1 + 2.0,
            },
        );
        assert!(st.pause_requested);
    }
}
