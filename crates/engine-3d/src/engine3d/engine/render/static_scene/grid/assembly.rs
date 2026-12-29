//! Batches assembled from the grid, kept between frames.
//!
//! An assembly first plans each batch as runs of instances of the cells, then
//! copies only the runs that moved or changed since the previous one.

use std::collections::HashMap;
use std::sync::OnceLock;

use bytemuck::Zeroable;
use rayon::prelude::*;

use super::{DrawClass, DrawKey};
use crate::engine3d::ecs::EntityId;
use crate::engine3d::engine::render::batches::{PartitionedBatches, SceneInstanceBatch};
use crate::engine3d::engine::render::shadow_cull::{CasterRange, push_range};
use crate::engine3d::mesh::InstanceData;

/// Fewer instances than this are copied on the calling thread.
const PARALLEL_MIN: usize = 4096;
/// Runs a thread takes at least, most of them being short.
const RUNS_PER_TASK: usize = 8;
/// Past a few threads the copy is bound by the memory bus.
const MAX_THREADS: usize = 4;

/// Consecutive instances of one group of a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Run {
    pub cell: u32,
    pub group: u32,
    pub first: u32,
    pub count: u32,
    /// Changes with the content of the cell.
    pub version: u64,
    /// Position in the batch, set by [`Assembly::add`].
    pub at: u32,
}

#[derive(Default)]
struct Plan {
    runs: Vec<Run>,
    /// What the batch holds.
    previous: Vec<Run>,
    len: u32,
}

/// Where the instances of a caster batch are.
pub(crate) struct CasterList {
    /// Full detail mesh, to draw coarser variants in far cascades.
    pub mesh_idx: usize,
    pub ranges: Vec<CasterRange>,
}

#[derive(Default)]
pub(crate) struct Assembly {
    pub batches: PartitionedBatches,
    /// Shadow culling data of each batch of `batches.opaque`.
    pub casters: Vec<CasterList>,
    index: HashMap<(DrawKey, u8), usize>,
    /// Plan of every batch, one list per [`DrawClass`].
    plans: [Vec<Plan>; 3],
    /// `(grid revision, view signature)` they were built from.
    pub stamp: Option<(u64, u64)>,
}

impl Assembly {
    /// Starts a new plan; the batches keep their instances until [`Self::copy`].
    pub(super) fn begin(&mut self) {
        for plan in self.plans.iter_mut().flatten() {
            std::mem::swap(&mut plan.runs, &mut plan.previous);
            plan.runs.clear();
            plan.len = 0;
        }
        for list in &mut self.casters {
            list.ranges.clear();
        }
    }

    /// Batch of `key` at `level` within the list of its class.
    pub(super) fn batch_of(
        &mut self,
        key: DrawKey,
        level: u8,
        variant: &impl Fn(usize, u8) -> usize,
    ) -> usize {
        let list = match key.class {
            DrawClass::Caster => &mut self.batches.opaque,
            DrawClass::NoShadow => &mut self.batches.opaque_no_shadow,
            DrawClass::Blend => &mut self.batches.transparent,
        };
        *self.index.entry((key, level)).or_insert_with(|| {
            list.push(SceneInstanceBatch {
                mesh_idx: variant(key.mesh_idx, level),
                texture_layer: key.layer,
                probe_layer: key.probe,
                lod: level,
                albedo: key.albedo,
                instances: Vec::new(),
                entity_ids: Vec::new(),
                forward_count: 0,
            });
            self.plans[key.class as usize].push(Plan::default());
            if key.class == DrawClass::Caster {
                self.casters.push(CasterList {
                    mesh_idx: key.mesh_idx,
                    ranges: Vec::new(),
                });
            }
            list.len() - 1
        })
    }

    /// Plans a run at the end of a batch; `area` covers its instances.
    pub(super) fn add(&mut self, class: DrawClass, batch: usize, mut run: Run, area: CasterRange) {
        let plan = &mut self.plans[class as usize][batch];
        run.at = plan.len;
        plan.len += run.count;
        if class == DrawClass::Caster {
            let range = CasterRange {
                start: run.at,
                count: run.count,
                ..area
            };
            push_range(&mut self.casters[batch].ranges, range);
        }
        match plan.runs.last_mut() {
            Some(last)
                if last.cell == run.cell
                    && last.group == run.group
                    && last.first + last.count == run.first =>
            {
                last.count += run.count;
            }
            _ => plan.runs.push(run),
        }
    }

    /// What is planned so far is the forward prefix of every batch.
    pub(super) fn close_forward(&mut self) {
        let batches = &mut self.batches;
        let lists = [
            &mut batches.opaque,
            &mut batches.opaque_no_shadow,
            &mut batches.transparent,
        ];
        for (list, plans) in lists.into_iter().zip(&self.plans) {
            for (batch, plan) in list.iter_mut().zip(plans) {
                batch.forward_count = plan.len as usize;
            }
        }
    }

    /// Brings the batches up to the plan. `source` gives the ids and instances
    /// of a group of a cell.
    pub(super) fn copy<'a>(
        &mut self,
        source: impl Fn(u32, u32) -> (&'a [EntityId], &'a [InstanceData]),
    ) {
        #[cfg(feature = "profiling")]
        puffin::profile_scope!("scene/cache_copy");
        let mut jobs = Vec::new();
        let mut dirty = 0;
        let batches = &mut self.batches;
        let lists = [
            &mut batches.opaque,
            &mut batches.opaque_no_shadow,
            &mut batches.transparent,
        ];
        for (list, plans) in lists.into_iter().zip(&self.plans) {
            for (batch, plan) in list.iter_mut().zip(plans) {
                let len = plan.len as usize;
                batch.instances.resize(len, InstanceData::zeroed());
                batch.entity_ids.resize(len, 0);
                let mut instances = batch.instances.as_mut_slice();
                let mut ids = batch.entity_ids.as_mut_slice();
                let mut split = 0;
                for (i, run) in plan.runs.iter().enumerate() {
                    // Same instances at the same place: already there.
                    if plan.previous.get(i) == Some(run) {
                        continue;
                    }
                    let (skip, count) = (run.at as usize - split, run.count as usize);
                    let (_, tail) = std::mem::take(&mut instances).split_at_mut(skip);
                    let (to, rest) = tail.split_at_mut(count);
                    instances = rest;
                    let (_, tail) = std::mem::take(&mut ids).split_at_mut(skip);
                    let (to_ids, rest) = tail.split_at_mut(count);
                    ids = rest;
                    split = run.at as usize + count;
                    dirty += count;

                    let (from_ids, from) = source(run.cell, run.group);
                    let first = run.first as usize;
                    jobs.push(Job {
                        to,
                        to_ids,
                        from: &from[first..first + count],
                        from_ids: &from_ids[first..first + count],
                    });
                }
            }
        }
        match copy_pool() {
            Some(pool) if dirty >= PARALLEL_MIN => pool.install(|| {
                jobs.par_iter_mut()
                    .with_min_len(RUNS_PER_TASK)
                    .for_each(Job::apply);
            }),
            _ => jobs.iter_mut().for_each(Job::apply),
        }
    }
}

struct Job<'to, 'from> {
    to: &'to mut [InstanceData],
    to_ids: &'to mut [EntityId],
    from: &'from [InstanceData],
    from_ids: &'from [EntityId],
}

impl Job<'_, '_> {
    fn apply(&mut self) {
        self.to.copy_from_slice(self.from);
        self.to_ids.copy_from_slice(self.from_ids);
    }
}

/// Threads of the frame copy. Not the global pool: a load running there would
/// stall the frame.
fn copy_pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let threads = (cores / 2).min(MAX_THREADS);
        if threads < 2 {
            return None;
        }
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("rai-scene-copy-{index}"))
            .build()
            .ok()
    })
    .as_ref()
}
