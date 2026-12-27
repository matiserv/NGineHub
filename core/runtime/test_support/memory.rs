//! Koszt gorącej ścieżki na bieżącym wątku, również przy równoległych testach.
//! Wspólny licznik testów sterowników i sieci.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

thread_local! {
    static COST: Cell<(u64,usize)> = const { Cell::new((0,0)) };
}

struct Counter;

#[global_allocator]
static COUNTER: Counter = Counter;

fn record(size: usize) {
    let (calls, bytes) = COST.get();
    COST.set((calls + 1, bytes + size));
}

// SAFETY: identyczne argumenty i wynik co w System. Licznik nie alokuje.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

pub(crate) fn measure(work: impl FnOnce()) -> (u64, usize) {
    let (a, b) = COST.get();
    work();
    let (c, d) = COST.get();
    (c - a, d - b)
}
