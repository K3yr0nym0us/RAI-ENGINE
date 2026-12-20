//! UI modal capability ABI.
//!
//! Lets a plugin declare host-managed modal windows and handle their lifecycle
//! through a small JSON event channel. The host owns the native window; the
//! plugin owns the modal state and responds to events with JSON.
//!
//! Keeping the ABI JSON/string based avoids exposing egui or any Rust UI types
//! across the DLL boundary. The host renders the JSON as a declarative view
//! using the editor UI component catalog (see the editor's plugin modal
//! renderer), so plugin modals automatically match the editor theme, spacing
//! and controls.
//!
//! # JSON protocol (schema v1)
//!
//! ## Events sent by the host
//!
//! `modal_event` receives the modal id, an event name and a JSON payload:
//!
//! - `"open"`: once when the modal opens; payload `{}`. The response is the
//!   initial view. `"render"` is accepted as a fallback when `"open"` fails.
//! - `"action"`: user interaction. Payload:
//!   - `{"action":"click","id":"<node id>"}` for buttons, icon toggles and
//!     accordion headers (toggles also include `"value": <bool>`).
//!   - `{"action":"change","id":"<node id>","value": <string|bool|number|[r,g,b,a]>}`
//!     for inputs, switches, checkboxes, sliders, number fields, combos, tabs
//!     and pills.
//! - `"close"`: best-effort notification when the host closes the modal.
//!
//! The plugin answers every event with a view response, so it can update state
//! and return the new view in the same call.
//!
//! ## View response
//!
//! A UTF-8 JSON object (an array is accepted as a legacy body-only response):
//!
//! ```json
//! {
//!   "title": "Optional window title",
//!   "close": false,
//!   "error": "Optional error banner",
//!   "width": 520,
//!   "body": [ /* nodes */ ],
//!   "footer": [ /* action buttons, rendered outside the scroll area */ ]
//! }
//! ```
//!
//! Root keys: `title` updates the native window title; `close: true` closes the
//! modal; `error` shows a danger banner (null/absent clears it); `width` is the
//! preferred inner width in logical points (clamped by the host); `body` is the
//! scrollable node list; `footer` is a list of `button` nodes pinned to the
//! bottom with the primary/danger action rightmost.
//!
//! ## Nodes (`"type"` field)
//!
//! Text and readouts: `heading`/`title` (`text`), `text` (`text`), `caption`,
//! `note`, `hint`, `tiny`, `error` (`text`), `label_value` (`label`, `value`).
//!
//! Layout: `separator`, `space` (`amount`, clamped to 0..=12), `row`
//! (`top`: bool, `children`: nodes), `grid` (`columns`: 1..=6, `children`),
//! `accordion` (`id`, `title`, `icon`, `open`, `children`), `tabs`
//! (`id`, `active`, `tabs: [{id,label,icon?}]`, optional `width`).
//!
//! Controls (all require `id`; optional `enabled`, default true):
//! - `button`: `label`, `icon`, `style` (`primary`/`danger`/`secondary`),
//!   `variant` (`modal`/`wide`/`solid`/`icon`), `width`, `hint`.
//! - `input_text`: `label`, `value`, `placeholder`.
//! - `toggle`/`switch`: `label`, `value` (bool), `hint`.
//! - `checkbox`: `label`, `value` (bool), `hint`.
//! - `slider`/`number`: `label`, `value`, `min`, `max`, `step`, optional
//!   `left_label`/`right_label`.
//! - `number_input`: `label`, `value`, `min`, `max`, `step`.
//! - `combo`/`select`: `label`, `value`, `options: [{value,label}]`.
//! - `pills`/`tier`: `label`, `value`, `options: [{value,label}]`, `hint`.
//! - `icon_toggle`: `icon`, `value` (bool), `hint`.
//! - `color`: `label`, `value: [r,g,b,a]`.
//!
//! Icons are catalog names (for example `check`, `x`, `plus`, `trash`,
//! `warning`, `info`, `gear`, `save`, `folder`, `refresh`, `play`, `stop`,
//! `list`, `sliders`, `grid`, `eye`, `download`, `upload`, `copy`, `edit`,
//! `link`, `user`, `image`, `cube`, `globe`, `plug`, `package`, `clock`,
//! `lock`, `search`, `filter`). Unknown names render without icon.

/// Version of the UI modal ABI.
pub const ABI_VERSION: u32 = 1;

/// Maximum bytes accepted for modal ids/titles and initial event payloads.
pub const MAX_TEXT_BYTES: usize = 64 * 1024;

/// Maximum number of modals a plugin may declare.
pub const MAX_MODALS: u32 = 64;

/// Maximum accepted encoded response size for one modal event.
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

/// Modal behavior flags.
pub const UI_MODAL_FLAG_RESIZABLE: u32 = 1 << 0;

/// Status codes for UI modal calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Status {
    Ok = 0,
    NullArgument = 1,
    NotFound = 2,
    InvalidArgument = 3,
    BufferTooSmall = 4,
    InternalPanic = 5,
    Unsupported = 6,
}

/// Descriptor of one plugin-provided modal.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UiModalDescriptorV1 {
    /// Stable modal id within the plugin (UTF-8, not null-terminated).
    pub id_ptr: *const u8,
    pub id_len: usize,
    /// Human-readable title (UTF-8, not null-terminated).
    pub title_ptr: *const u8,
    pub title_len: usize,
    /// Preferred initial inner width in logical points.
    pub width: u32,
    /// Preferred initial inner height in logical points.
    pub height: u32,
    /// Bitmask of `UI_MODAL_FLAG_*`.
    pub flags: u32,
}

impl UiModalDescriptorV1 {
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            id_ptr: std::ptr::null(),
            id_len: 0,
            title_ptr: std::ptr::null(),
            title_len: 0,
            width: 0,
            height: 0,
            flags: 0,
        }
    }
}

/// Function table exported by a plugin that provides host-managed modals.
///
/// All string/buffer arguments are borrowed for the duration of the call only.
/// The plugin must not retain pointers passed by the host.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct UiModalApiV1 {
    /// Must equal [`ABI_VERSION`].
    pub abi_version: u32,

    /// Returns the number of modals declared by the plugin.
    pub modal_count: unsafe extern "C" fn() -> u32,

    /// Writes the descriptor for `index` into `out`.
    pub modal_get: unsafe extern "C" fn(index: u32, out: *mut UiModalDescriptorV1) -> i32,

    /// Handles a modal event.
    ///
    /// `modal_id_ptr/modal_id_len` identifies the modal.
    /// `event_ptr/event_len` is a UTF-8 event name (`"open"`, `"render"`,
    /// `"action"`, `"close"`).
    /// `payload_ptr/payload_len` is a UTF-8 JSON payload (may be empty).
    ///
    /// The plugin writes a UTF-8 JSON response into `response_ptr/response_cap`
    /// and returns the number of bytes written. On failure it returns the
    /// negative [`Status`] value (for example `-Status::BufferTooSmall as i64`)
    /// and may report the required size through `last_error`. A positive
    /// return value must not exceed `response_cap`.
    pub modal_event: unsafe extern "C" fn(
        modal_id_ptr: *const u8,
        modal_id_len: usize,
        event_ptr: *const u8,
        event_len: usize,
        payload_ptr: *const u8,
        payload_len: usize,
        response_ptr: *mut u8,
        response_cap: usize,
    ) -> i64,

    /// Copies the last human-readable error into `buffer`.
    pub last_error: unsafe extern "C" fn(buffer: *mut u8, cap: usize) -> usize,
}
