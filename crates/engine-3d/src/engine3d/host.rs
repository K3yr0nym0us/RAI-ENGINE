//! Host winit del motor 3D: event loop, input, overlay y arranque del estado.

mod app_state;
mod commands;
mod drag;
mod input;
mod lifecycle;
mod render;
mod runner;
mod window_event;

pub use app_state::{App, LiveFrameMetrics};
pub use runner::run;
