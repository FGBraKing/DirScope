//! Scan-phase live-heap probe (ADR-0025). Opt-in via `--features heap-bench`; not part of the production binary.
//!
//! Usage: heap-bench <shape> <size> [top-files] [files-per-dir]
//!   shape       `deep` for a binary tree (size = depth, dirs = 2^(size+1)-1),
//!               `flat` for one wide level (size = leaf directories, dirs = size+1), or
//!               `files` for flat directories each holding `files-per-dir` files
//!   top-files   retained Top-N candidates per directory, default 10
//!   files-per-dir  files in each directory of the `files` shape, default 20
//!
//! The tree is generated in memory by `dirscope-core::test_util` with `MemFs`, so no on-disk
//! fixture is required. The scan is serial so the allocator's high-water mark is unambiguous.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicI64, Ordering};

/// Signed byte counter. Allocation adds `layout.size()`, deallocation subtracts it.
static LIVE: AtomicI64 = AtomicI64::new(0);
/// High-water mark of LIVE relative to the post-build baseline, updated on every allocation.
static PEAK_DELTA: AtomicI64 = AtomicI64::new(0);
/// LIVE value captured after tree construction, so `MemFs` itself is excluded.
static BASELINE: AtomicI64 = AtomicI64::new(0);

struct CountingAllocator;

/// Record an allocation. Track the high-water mark only on increases: deallocation lowers LIVE,
/// so a peak cannot be created by a deallocation.
fn record(amount: i64) {
    let now = LIVE.fetch_add(amount, Ordering::Relaxed) + amount;
    if amount > 0 {
        let delta = now - BASELINE.load(Ordering::Relaxed);
        PEAK_DELTA.fetch_max(delta, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record(layout.size() as i64);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        record(-(layout.size() as i64));
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            record((new_size as i64) - (layout.size() as i64));
        }
        new_ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            record(layout.size() as i64);
        }
        ptr
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Binary tree with `depth` levels below `/w`: 2^(depth+1)-1 directories, no files.
fn build_deep_tree(depth: u32) -> dirscope_core::test_util::MemFs {
    let mut builder = dirscope_core::test_util::MemFs::builder().dir("/w");
    let mut frontier = vec!["/w".to_owned()];
    for _ in 0..depth {
        let mut next = Vec::with_capacity(frontier.len() * 2);
        for parent in &frontier {
            for leaf in ["a", "b"] {
                let path = format!("{parent}/{leaf}");
                builder = builder.dir(&path);
                next.push(path);
            }
        }
        frontier = next;
    }
    builder.build()
}

/// One wide level under `/w`: `dirs` leaf directories with short paths.
fn build_flat_tree(dirs: usize) -> dirscope_core::test_util::MemFs {
    let mut builder = dirscope_core::test_util::MemFs::builder().dir("/w");
    for index in 0..dirs {
        builder = builder.dir(&format!("/w/d{index}"));
    }
    builder.build()
}

/// Flat directories each holding `per_dir` files: exercises the Top-N candidate path.
fn build_file_tree(dirs: usize, per_dir: usize) -> dirscope_core::test_util::MemFs {
    let mut builder = dirscope_core::test_util::MemFs::builder().dir("/w");
    for index in 0..dirs {
        let dir = format!("/w/d{index}");
        builder = builder.dir(&dir);
        for file in 0..per_dir {
            builder = builder.file(&format!("{dir}/f{file}"), 4096);
        }
    }
    builder.build()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: heap-bench <deep|flat|files> <size> [top-files] [files-per-dir]");
        std::process::exit(2);
    }
    let shape = args[0].as_str();
    let size: usize = args[1].parse().expect("size must be a number");
    let top_files: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(10);
    let files_per_dir: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(20);
    // Construction allocates the MemFs tree; exclude it from the scan measurement.
    let fs = match shape {
        "deep" => build_deep_tree(size as u32),
        "flat" => build_flat_tree(size),
        "files" => build_file_tree(size, files_per_dir),
        _ => {
            eprintln!("unknown shape: {shape}; use deep, flat or files");
            std::process::exit(2);
        }
    };
    BASELINE.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
    PEAK_DELTA.store(0, Ordering::Relaxed);

    let dirs = dirscope_core::test_util::scan_in_memory(fs, top_files);
    let peak = PEAK_DELTA.load(Ordering::Relaxed);
    let live_after = LIVE.load(Ordering::Relaxed) - BASELINE.load(Ordering::Relaxed);
    let node_size = dirscope_core::test_util::dir_node_size();

    println!(
        "shape={shape} size={size} dirs={dirs} top_files={top_files} files_per_dir={files_per_dir} jobs=1"
    );
    println!("dir_node_size_bytes={node_size}");
    println!("peak_live_heap_delta_bytes={peak}");
    println!("live_heap_after_scan_bytes={live_after}");
    println!("peak_bytes_per_dir={:.1}", peak as f64 / dirs.max(1) as f64);
    println!(
        "live_after_bytes_per_dir={:.1}",
        live_after as f64 / dirs.max(1) as f64
    );
}
