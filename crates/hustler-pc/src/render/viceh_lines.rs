//! viceh-lines: what many threads write does not lie beside what all of them read.
//!
//! A processor's cache holds memory in lines of 64 bytes, and a line that one core writes is taken from all the others. However large the cache is
//! that they share, such a line goes from core to core, some hundred cycles each time. Eight recording threads and a dozen workers count what they do
//! some ten thousand times a frame, and the counts lay beside pointers that every draw reads.
//!
//! So a [`Count`] has a place for each thread, and what is written now and then is [`Own`]: on lines of its own.
use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Alone on its lines. (Two of them: the processor fetches the neighbour along.)
#[repr(align(128))]
#[derive(Default)]
pub(crate) struct Own<T>(pub(crate) T);

impl<T> Deref for Own<T> {
    type Target = T;
    #[inline(always)]
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for Own<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

/// So many threads count without meeting. (More of them share places; the sum is right all the same.)
const PLACES: usize = 32;

/// A number that threads add to, often, and somebody reads now and then.
#[derive(Default)]
pub(crate) struct Count([Own<AtomicU64>; PLACES]);

fn place() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static MINE: Cell<usize> = const { Cell::new(usize::MAX) };
    }
    MINE.with(|mine| {
        if mine.get() == usize::MAX {
            mine.set(NEXT.fetch_add(1, Ordering::Relaxed) % PLACES);
        }
        mine.get()
    })
}

impl Count {
    /// (With an order, as the counts it stands in for have one. The number that was there before is not known.)
    #[inline]
    pub(crate) fn fetch_add(&self, n: u64, order: Ordering) {
        self.0[place()].fetch_add(n, order);
    }

    pub(crate) fn load(&self, order: Ordering) -> u64 {
        self.0.iter().map(|c| c.load(order)).fold(0, u64::wrapping_add)
    }

    /// What was counted since the last time.
    pub(crate) fn take(&self) -> u64 {
        self.0.iter().map(|c| c.swap(0, Ordering::Relaxed)).fold(0, u64::wrapping_add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_threads_count_is_lost() {
        let count = Count::default();
        std::thread::scope(|s| {
            for n in 0..2 * PLACES as u64 {
                let count = &count;
                s.spawn(move || (0..1000).for_each(|_| count.fetch_add(n, Ordering::Relaxed)));
            }
        });
        let all = 1000 * (2 * PLACES as u64) * (2 * PLACES as u64 - 1) / 2;
        assert_eq!((count.load(Ordering::Relaxed), count.take(), count.take()), (all, all, 0));
    }

    #[test]
    fn neighbours_have_lines_of_their_own() {
        assert_eq!((size_of::<Own<u8>>(), align_of::<Own<u8>>(), size_of::<Count>()), (128, 128, 128 * PLACES));
    }
}
