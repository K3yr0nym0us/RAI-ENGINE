//! Per-pass memo of model local bounds by model path. Fixed inline storage:
//! a picking pass over the entities never allocates.

type LocalBounds = Option<([f32; 3], [f32; 3])>;

#[derive(Clone, Copy)]
pub(crate) struct CachedBounds {
    pub(crate) bounds: LocalBounds,
    pub(crate) fbx: bool,
}

/// Local bounds by model path for one pass over the entities. It borrows the
/// `State` it was filled from, so nothing can change while it is alive.
pub(crate) struct ModelBoundsMemo<'a> {
    entries: [Option<(&'a str, CachedBounds)>; 64],
    len: usize,
}

impl Default for ModelBoundsMemo<'_> {
    fn default() -> Self {
        Self {
            entries: [None; 64],
            len: 0,
        }
    }
}

impl<'a> ModelBoundsMemo<'a> {
    pub(crate) fn resolve_cached(
        &mut self,
        path: &'a str,
        resolve: impl FnOnce() -> LocalBounds,
    ) -> CachedBounds {
        if let Some((_, cached)) = self.entries[..self.len]
            .iter()
            .flatten()
            .find(|(key, _)| *key == path)
        {
            return *cached;
        }
        let cached = CachedBounds {
            bounds: resolve(),
            fbx: crate::engine3d::config_3d::is_fbx_model_path(path),
        };
        if self.len < self.entries.len() {
            self.entries[self.len] = Some((path, cached));
            self.len += 1;
        }
        cached
    }

    #[cfg(test)]
    pub(crate) fn resolve(
        &mut self,
        path: &'a str,
        resolve: impl FnOnce() -> LocalBounds,
    ) -> LocalBounds {
        self.resolve_cached(path, resolve).bounds
    }
}
