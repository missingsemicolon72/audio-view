//! The real-time path must not allocate once it is running (§4.2, §8.2, G9).
//!
//! Measuring allocations needs a global allocator, which needs `unsafe`, and `viz-capture` is
//! the only crate allowed `unsafe` (G9). So this file checks the whole path a packet takes
//! after WASAPI hands it over: packet ring (with downmix) on the capture thread, then STFT
//! analysis on the analysis thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use viz_capture::packet_ring;
use viz_dsp::{Analyzer, DspConfig};

/// Stereo samples in one 10 ms WASAPI packet at 48 kHz (spike S2).
const PACKET_SAMPLES: usize = 960;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

/// Counts allocations made by the current thread while counting is switched on, so tests
/// running in parallel on other threads cannot disturb the result.
struct CountingAllocator;

fn note_allocation() {
    // `try_with`: allocations during thread teardown, after the thread-locals are gone, are
    // simply not counted.
    let _ = COUNTING.try_with(|on| {
        if on.get() {
            let _ = COUNT.try_with(|count| count.set(count.get() + 1));
        }
    });
}

// SAFETY: every method forwards to the system allocator with unchanged arguments, so this
// allocator gives exactly the guarantees `System` gives. The counting only touches
// const-initialised thread-locals, which never allocate, so it cannot recurse.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        // SAFETY: forwarded unchanged; the caller upholds `GlobalAlloc::alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        // SAFETY: forwarded unchanged; the caller upholds `GlobalAlloc::alloc_zeroed`'s contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` was returned by this allocator, that is by `System`, with this `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_allocation();
        // SAFETY: `ptr` and `layout` came from this allocator (`System`); the caller upholds
        // `GlobalAlloc::realloc`'s contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Number of allocations `f` makes on this thread.
fn allocations_during(f: impl FnOnce()) -> usize {
    COUNT.with(|count| count.set(0));
    COUNTING.with(|on| on.set(true));
    f();
    COUNTING.with(|on| on.set(false));
    COUNT.with(Cell::get)
}

#[test]
fn the_packet_path_allocates_nothing_once_running() {
    let mut analyzer = Analyzer::new(DspConfig::default()).unwrap();
    let (mut writer, mut reader) = packet_ring(48_000, 256);
    // One second of interleaved stereo at 48 kHz, delivered in 10 ms packets as WASAPI does.
    let stereo: Vec<f32> = (0..96_000).map(|i| 0.3 * (i as f32 * 0.01).sin()).collect();
    let mut frames = 0usize;
    let mut written = 0usize;
    analyzer.push(&[0.0; 4096], |_| {}); // fill the window once

    let count = allocations_during(|| {
        for (i, packet) in stereo.chunks(PACKET_SAMPLES).enumerate() {
            written += usize::from(writer.write(packet, 2, i as f64 * 0.01));
            reader.drain(|[first, second], _arrival| {
                analyzer.push(first, |_| frames += 1);
                analyzer.push(second, |_| frames += 1);
            });
        }
    });

    assert_eq!(written, 100, "every packet should fit");
    assert!(frames >= 90, "expected about 93 frames, got {frames}");
    assert_eq!(count, 0, "the packet path allocated {count} times");
}

#[test]
fn the_counter_catches_allocations() {
    // Shows the test above can fail: an allocation inside the window is counted.
    let count = allocations_during(|| {
        std::hint::black_box(vec![1u8; 64]);
    });
    assert!(count >= 1);
}
