//! Scoped fan-out for the pure per-row work of one plugin call.
//!
//! Threads live only for the duration of the call (joined before returning), so
//! nothing can outlive the loaded library.

use std::num::NonZeroUsize;
use std::thread;

/// Upper bound of threads per call.
const MAX_THREADS: usize = 8;

/// Leaves two logical cores to the host's render and UI threads.
fn thread_count() -> usize {
    thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .saturating_sub(2)
        .clamp(1, MAX_THREADS)
}

/// Splits `out` into rows of `row_len` items and calls `fill(row_index, row)`
/// for each. Rows are independent, so the result does not depend on the number
/// of threads.
pub(crate) fn fill_rows<T: Send>(
    out: &mut [T],
    row_len: usize,
    fill: impl Fn(usize, &mut [T]) + Sync,
) {
    if row_len == 0 || out.is_empty() {
        return;
    }
    let rows = out.len().div_ceil(row_len);
    let rows_per_thread = rows.div_ceil(thread_count());
    let run = |first_row: usize, block: &mut [T]| {
        for (offset, row) in block.chunks_mut(row_len).enumerate() {
            fill(first_row + offset, row);
        }
    };
    thread::scope(|scope| {
        let mut blocks = out.chunks_mut(rows_per_thread * row_len).enumerate();
        let own = blocks.next();
        for (index, block) in blocks {
            scope.spawn(move || run(index * rows_per_thread, block));
        }
        if let Some((_, block)) = own {
            run(0, block);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::fill_rows;

    #[test]
    fn every_row_is_filled_once_with_its_index() {
        for rows in [1, 7, 35, 64] {
            let mut out = vec![usize::MAX; rows * 3];
            fill_rows(&mut out, 3, |row, items| items.fill(row));
            let expected: Vec<usize> = (0..rows).flat_map(|row| [row; 3]).collect();
            assert_eq!(out, expected);
        }
    }
}
