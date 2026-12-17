//! Deferred destruction of GPU resources whose handles were dropped while
//! frames may still reference them.
//!
//! Each swapchain drives a frame stream: the main `SharedGpu` swapchain and
//! every `PresentTarget` register their own stream. A retired resource
//! snapshots the active streams at drop time and only becomes destroyable once
//! each of them has completed [`FRAMES_IN_FLIGHT`] successful fence waits
//! (both frame slots are then guaranteed done), or immediately after a
//! device-wide idle wait.

use super::*;

/// Frame stream owned by the main `SharedGpu` swapchain.
pub(crate) const MAIN_STREAM: FrameStreamId = 0;

pub(crate) type FrameStreamId = u64;

/// Raw handles and allocation of a resource waiting to be destroyed.
pub(crate) enum RetiredResource {
    Buffer {
        buffer: vk::Buffer,
        allocation: Option<Allocation>,
    },
    Image {
        image: vk::Image,
        view: vk::ImageView,
        layer_views: Vec<vk::ImageView>,
        allocation: Option<Allocation>,
    },
}

#[derive(Clone, Copy)]
struct StreamMark {
    stream: FrameStreamId,
    boundary: u64,
}

struct RetiredEntry<T> {
    marks: Vec<StreamMark>,
    resource: T,
}

struct StreamState {
    completed_boundaries: u64,
    in_flight: [bool; FRAMES_IN_FLIGHT],
}

/// Pure queue/clock logic behind deferred retirement.
pub(crate) struct RetirementQueue<T> {
    next_stream: FrameStreamId,
    streams: std::collections::BTreeMap<FrameStreamId, StreamState>,
    pending: Vec<RetiredEntry<T>>,
}

impl<T> RetirementQueue<T> {
    pub(crate) fn new() -> Self {
        let mut queue = Self {
            next_stream: 0,
            streams: std::collections::BTreeMap::new(),
            pending: Vec::new(),
        };
        let main = queue.register_stream();
        debug_assert_eq!(main, MAIN_STREAM);
        queue
    }

    /// Registers a new frame stream (a secondary swapchain) and returns its id.
    pub(crate) fn register_stream(&mut self) -> FrameStreamId {
        let id = self.next_stream;
        self.next_stream += 1;
        self.streams.insert(
            id,
            StreamState {
                completed_boundaries: 0,
                in_flight: [false; FRAMES_IN_FLIGHT],
            },
        );
        id
    }

    /// Removes a frame stream. Call only after device idle, or with no pending
    /// retired resources referencing it: marks on a missing stream are never
    /// considered satisfied by frame boundaries.
    pub(crate) fn unregister_stream(&mut self, stream: FrameStreamId) {
        self.streams.remove(&stream);
    }

    /// Flags a frame slot as having submitted GPU work (before `queue_submit` so
    /// a concurrent retirement cannot miss it).
    pub(crate) fn note_submitted(&mut self, stream: FrameStreamId, slot: usize) {
        if let Some(state) = self.streams.get_mut(&stream) {
            state.in_flight[slot] = true;
        }
    }

    /// Clears a slot whose `queue_submit` failed: no GPU work is in flight.
    pub(crate) fn note_submit_failed(&mut self, stream: FrameStreamId, slot: usize) {
        if let Some(state) = self.streams.get_mut(&stream) {
            state.in_flight[slot] = false;
        }
    }

    /// Records a successful frame-boundary wait (`wait_for_fences` after the
    /// slot fence signaled): the slot's submitted work is complete and the
    /// stream's clock advances one boundary.
    pub(crate) fn note_frame_boundary(&mut self, stream: FrameStreamId, slot: usize) {
        if let Some(state) = self.streams.get_mut(&stream) {
            state.in_flight[slot] = false;
            state.completed_boundaries = state.completed_boundaries.saturating_add(1);
        }
    }

    /// Enqueues a resource for deferred destruction. Active streams are
    /// captured at their current clock; the main stream is always tracked so a
    /// resource retired between frames still waits for both of its slots.
    pub(crate) fn retire(&mut self, resource: T) {
        let mut marks = Vec::new();
        for (&stream, state) in &self.streams {
            if stream == MAIN_STREAM || state.in_flight.iter().any(|&busy| busy) {
                marks.push(StreamMark {
                    stream,
                    boundary: state.completed_boundaries,
                });
            }
        }
        self.pending.push(RetiredEntry { marks, resource });
    }

    /// Extracts resources whose required streams have all advanced
    /// [`FRAMES_IN_FLIGHT`] boundaries since retirement.
    pub(crate) fn take_ready(&mut self) -> Vec<T> {
        let pending = std::mem::take(&mut self.pending);
        let mut ready = Vec::new();
        let mut keep = Vec::with_capacity(pending.len());
        for entry in pending {
            if Self::is_ready(&self.streams, &entry.marks) {
                ready.push(entry.resource);
            } else {
                keep.push(entry);
            }
        }
        self.pending = keep;
        ready
    }

    /// Drains everything after a successful device-wide idle wait: all
    /// submitted work finished, so every pending resource is safe.
    pub(crate) fn drain_after_idle(&mut self) -> Vec<T> {
        for state in self.streams.values_mut() {
            state.in_flight = [false; FRAMES_IN_FLIGHT];
        }
        self.pending.drain(..).map(|entry| entry.resource).collect()
    }

    fn is_ready(
        streams: &std::collections::BTreeMap<FrameStreamId, StreamState>,
        marks: &[StreamMark],
    ) -> bool {
        marks.iter().all(|mark| {
            let Some(state) = streams.get(&mark.stream) else {
                return false;
            };
            state.completed_boundaries >= mark.boundary.saturating_add(FRAMES_IN_FLIGHT as u64)
        })
    }

    #[cfg(test)]
    fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

/// Destroys device objects and frees their allocations. The allocator lock is
/// recovered if poisoned so leaked guards never strand GPU memory.
pub(crate) fn destroy_retired_resources(
    device: &ash::Device,
    allocator: &Mutex<Allocator>,
    resources: Vec<RetiredResource>,
) {
    if resources.is_empty() {
        return;
    }
    let mut allocator = allocator
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    for resource in resources {
        let allocation = match resource {
            RetiredResource::Buffer { buffer, allocation } => {
                unsafe {
                    device.destroy_buffer(buffer, None);
                }
                allocation
            }
            RetiredResource::Image {
                image,
                view,
                layer_views,
                allocation,
            } => {
                unsafe {
                    for layer_view in layer_views {
                        device.destroy_image_view(layer_view, None);
                    }
                    device.destroy_image_view(view, None);
                    device.destroy_image(image, None);
                }
                allocation
            }
        };
        if let Some(allocation) = allocation
            && let Err(error) = allocator.free(allocation)
        {
            log::error!("[vulkan] no se pudo liberar un recurso retirado: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RetirementQueue;

    #[test]
    fn retired_between_frames_waits_both_main_boundaries() {
        let mut queue = RetirementQueue::new();

        queue.retire(1u32);
        assert_eq!(queue.pending_len(), 1);

        queue.note_frame_boundary(0, 0);
        assert!(queue.take_ready().is_empty());

        queue.note_frame_boundary(0, 1);
        assert_eq!(queue.take_ready(), vec![1]);
        assert_eq!(queue.pending_len(), 0);
    }

    #[test]
    fn active_secondary_stream_also_requires_its_own_boundaries() {
        let mut queue = RetirementQueue::new();
        let aux = queue.register_stream();
        queue.note_submitted(aux, 0);
        queue.retire(7u32);

        queue.note_frame_boundary(0, 0);
        queue.note_frame_boundary(0, 1);
        assert!(queue.take_ready().is_empty());

        queue.note_frame_boundary(aux, 1);
        assert!(queue.take_ready().is_empty());

        queue.note_frame_boundary(aux, 0);
        assert_eq!(queue.take_ready(), vec![7]);
    }

    #[test]
    fn idle_secondary_stream_does_not_block_retirement() {
        let mut queue = RetirementQueue::new();
        let _idle_aux = queue.register_stream();
        queue.retire(3u32);

        queue.note_frame_boundary(0, 0);
        queue.note_frame_boundary(0, 1);
        assert_eq!(queue.take_ready(), vec![3]);
    }

    #[test]
    fn device_idle_drains_pending_and_clears_in_flight_streams() {
        let mut queue = RetirementQueue::new();
        let aux = queue.register_stream();
        queue.note_submitted(aux, 0);
        queue.retire(5u32);

        queue.note_frame_boundary(0, 0);
        queue.note_frame_boundary(0, 1);
        assert!(queue.take_ready().is_empty());

        assert_eq!(queue.drain_after_idle(), vec![5]);

        // The idle wait completed the secondary stream's work too, so a new
        // retirement no longer waits on it.
        queue.retire(6u32);
        queue.note_frame_boundary(0, 0);
        queue.note_frame_boundary(0, 1);
        assert_eq!(queue.take_ready(), vec![6]);
    }

    #[test]
    fn failed_submit_does_not_keep_stream_blocking() {
        let mut queue = RetirementQueue::new();
        let aux = queue.register_stream();
        queue.note_submitted(aux, 0);
        queue.note_submit_failed(aux, 0);
        queue.retire(9u32);

        queue.note_frame_boundary(0, 0);
        queue.note_frame_boundary(0, 1);
        assert_eq!(queue.take_ready(), vec![9]);
    }

    #[test]
    fn unregistered_stream_marks_are_never_satisfied_by_boundaries() {
        let mut queue = RetirementQueue::new();
        let aux = queue.register_stream();
        queue.note_submitted(aux, 0);
        queue.retire(11u32);
        queue.unregister_stream(aux);

        queue.note_frame_boundary(0, 0);
        queue.note_frame_boundary(0, 1);
        assert!(queue.take_ready().is_empty());
        assert_eq!(queue.drain_after_idle(), vec![11]);
    }
}
