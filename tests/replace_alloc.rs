use piiguard::{Action, Finding, redact};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static MEASURE: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Alloc;
unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if MEASURE.get() {
            COUNT.set(COUNT.get() + 1);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Alloc = Alloc;

#[test]
fn repeated_replacements_do_not_allocate_each_placeholder() {
    let text = "synthetic".repeat(4096);
    let findings: Vec<_> = (0..4096)
        .map(|i| Finding::new("TOKEN", i * 9, (i + 1) * 9, 1.0))
        .collect();
    let expected = "<TOKEN_1>".repeat(4096);
    COUNT.set(0);
    MEASURE.set(true);
    let out = redact(&text, &findings, Action::Replace);
    MEASURE.set(false);
    let count = COUNT.get();
    assert_eq!(out, expected);
    eprintln!("replace allocations={count}");
    assert!(count < 64, "allocated {count} times");
}

#[test]
fn replace_formats_entity_and_decimal_number_exactly() {
    let mut input = String::new();
    let mut expected = String::new();
    let mut findings = Vec::new();
    for entity in ["TOKEN", "标签", "", "TOKEN_1", "a{b}"] {
        for i in (1..=128).chain([1, 10, 100, 1]) {
            let value = format!("item-{i}");
            let start = input.len();
            input.push_str(&value);
            findings.push(Finding::new(entity, start, input.len(), 1.0));
            input.push('｜');
            expected.push_str(&format!("<{entity}_{i}>｜"));
        }
    }
    assert_eq!(redact(&input, &findings, Action::Replace), expected);
}
