use piiguard::{Action, Finding, Vault, VaultEntry, redact, restore};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static MEASURE: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}
struct Alloc;
unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if MEASURE.get() {
            COUNT.set(COUNT.get() + 1);
            BYTES.set(BYTES.get() + layout.size());
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if MEASURE.get() {
            COUNT.set(COUNT.get() + 1);
            BYTES.set(BYTES.get() + size);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Alloc = Alloc;

fn measure<T>(f: impl FnOnce() -> T) -> (T, usize, usize) {
    COUNT.set(0);
    BYTES.set(0);
    MEASURE.set(true);
    let result = f();
    MEASURE.set(false);
    (result, COUNT.get(), BYTES.get())
}

fn collision_case(entity: &str, occupied: usize, first_counter: usize) -> (usize, usize) {
    let mut vault = if first_counter == 0 {
        Vault::new()
    } else {
        Vault::from(vec![VaultEntry {
            placeholder: format!("<{entity}_{first_counter}>"),
            entity: entity.to_owned(),
            value: "old-item".into(),
        }])
    };
    let mut input = String::new();
    for n in first_counter + 1..=first_counter + occupied {
        input.push_str(&format!("<{entity}_{n}>|"));
    }
    let first = input.len();
    input.push_str("new-item|new-item|next-item");
    let repeated = first + "new-item|".len();
    let next = repeated + "new-item|".len();
    let findings = [
        Finding::new(entity, first, first + 8, 1.0),
        Finding::new(entity, repeated, repeated + 8, 1.0),
        Finding::new(entity, next, next + 9, 1.0),
    ];
    let n = first_counter + occupied + 1;
    let expected = format!(
        "{}<{entity}_{n}>|<{entity}_{n}>|<{entity}_{}>",
        &input[..first],
        n + 1
    );
    let (redacted, requests, bytes) =
        measure(|| redact(&input, &findings, Action::Pseudonymize(&mut vault)));
    assert_eq!(redacted, expected);
    assert_eq!(
        vault.entries().len(),
        if first_counter == 0 { 2 } else { 3 }
    );
    assert_eq!(vault.original(&format!("<{entity}_{n}>")), Some("new-item"));
    assert_eq!(
        vault.original(&format!("<{entity}_{}>", n + 1)),
        Some("next-item")
    );
    assert_eq!(restore(&redacted, &vault), input);
    eprintln!(
        "occupied={occupied} initial={first_counter} entity={entity:?}: requests={requests} bytes={bytes}"
    );
    (requests, bytes)
}

#[test]
fn occupied_literal_placeholders_reuse_the_candidate_buffer() {
    let (requests, _) = collision_case("EMAIL", 1024, 0);
    assert!(
        requests < 100,
        "allocated {requests} times while skipping occupied literals"
    );
}

#[test]
fn exact_numbering_and_roundtrip_controls() {
    for entity in ["EMAIL", "标签", "TYPE_1"] {
        for (occupied, first_counter) in [(0, 0), (1, 0), (9, 0), (99, 0), (11, 89), (0, 999)] {
            collision_case(entity, occupied, first_counter);
        }
    }
}
