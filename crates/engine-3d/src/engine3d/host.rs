//! Host winit del motor 3D: event loop, input, overlay y arranque del estado.

mod app_state;
mod commands;
mod cursor_events;
mod drag;
mod frame_update;
mod input;
mod input_injection;
mod lifecycle;
mod render;
mod runner;
mod window_event;

pub use app_state::{App, LiveFrameMetrics};
pub use input_injection::InjectedInput;
#[cfg(not(target_os = "android"))]
pub use runner::run;
#[cfg(target_os = "android")]
pub use runner::{run, run_android};
