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

#[test]
fn repeated_entity_counters_do_not_allocate_a_key_on_every_import() {
    let entity = "SYNTHETIC_LABEL".repeat(16);
    let n = 4096;
    let entries: Vec<_> = (1..=n)
        .map(|i| VaultEntry {
            placeholder: format!("<{entity}_{i}>"),
            entity: entity.clone(),
            value: format!("sample-{i}"),
        })
        .collect();
    let expected = entries.clone();
    let (vault, count, bytes) = measure(|| Vault::from(entries));
    eprintln!("import requests={count} bytes={bytes}");
    assert_eq!(vault.entries(), expected);
    for e in &expected {
        assert_eq!(vault.original(&e.placeholder), Some(e.value.as_str()));
    }
    assert!(count < 3 * n, "allocated {count} times");
}

#[test]
fn repeated_entity_counters_do_not_allocate_keys_for_each_new_value() {
    let entity = "SYNTHETIC_LABEL".repeat(16);
    let n = 2048;
    let mut input = String::new();
    let mut expected = String::new();
    let mut findings = Vec::new();
    for i in 0..n {
        let start = input.len();
        input.push_str(&format!("sample-{i}"));
        findings.push(Finding::new(&entity, start, input.len(), 1.0));
        input.push('|');
        expected.push_str(&format!("<{entity}_{}>|", i + 1));
    }
    let mut vault = Vault::new();
    let (out, count, bytes) =
        measure(|| redact(&input, &findings, Action::Pseudonymize(&mut vault)));
    eprintln!("new values requests={count} bytes={bytes}");
    assert_eq!(out, expected);
    assert_eq!(restore(&out, &vault), input);
    assert_eq!(vault.len(), n);
    assert!(count < 8 * n, "allocated {count} times");
}

#[test]
fn imported_counters_preserve_maxima_and_new_placeholder_order() {
    for entity in ["", "标签", "TOKEN", "TOKEN_1", "TYPE{A}"] {
        let entries = vec![
            VaultEntry {
                placeholder: format!("<{entity}_9>"),
                entity: entity.into(),
                value: "first".into(),
            },
            VaultEntry {
                placeholder: format!("<{entity}_2>"),
                entity: entity.into(),
                value: "second".into(),
            },
            VaultEntry {
                placeholder: format!("<{entity}_7>"),
                entity: entity.into(),
                value: "first".into(),
            },
        ];
        let mut vault = Vault::from(entries.clone());
        let input = format!("<{entity}_10>|first|new");
        let a = input.find("|first").unwrap() + 1;
        let b = input.find("|new").unwrap() + 1;
        let findings = [
            Finding::new(entity, a, a + 5, 1.0),
            Finding::new(entity, b, b + 3, 1.0),
        ];
        let expected = format!("<{entity}_10>|<{entity}_7>|<{entity}_11>");
        let out = redact(&input, &findings, Action::Pseudonymize(&mut vault));
        assert_eq!(out, expected);
        assert_eq!(restore(&out, &vault), input);
        assert_eq!(&vault.entries()[..3], entries);
        assert_eq!(vault.original(&format!("<{entity}_9>")), Some("first"));
        assert_eq!(vault.original(&format!("<{entity}_11>")), Some("new"));
    }
}
