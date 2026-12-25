use piiguard::{Action, Finding, Vault, VaultEntry, redact, restore};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static MEASURE: Cell<bool> = const { Cell::new(false) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

struct Alloc;
unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if MEASURE.get() {
            BYTES.set(BYTES.get() + layout.size());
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
fn importing_owned_entries_reuses_their_storage() {
    let entries: Vec<_> = (1..=4096)
        .map(|i| VaultEntry {
            placeholder: format!("<TOKEN_{i}>"),
            entity: "TOKEN".into(),
            value: format!("synthetic-{i}"),
        })
        .collect();
    let storage = entries.as_ptr();
    BYTES.set(0);
    MEASURE.set(true);
    let vault = Vault::from(entries);
    MEASURE.set(false);
    eprintln!("import allocated bytes={}", BYTES.get());
    assert_eq!(vault.len(), 4096);
    for i in 1..=4096 {
        assert_eq!(
            vault.original(&format!("<TOKEN_{i}>")),
            Some(format!("synthetic-{i}").as_str())
        );
    }
    assert_eq!(vault.entries().as_ptr(), storage);
}

#[test]
fn imported_entries_keep_order_and_support_later_appends() {
    let entries = vec![
        VaultEntry {
            placeholder: "<标签_12>".into(),
            entity: "标签".into(),
            value: "invented".into(),
        },
        VaultEntry {
            placeholder: "<TOKEN_2>".into(),
            entity: "TOKEN".into(),
            value: "sample".into(),
        },
        VaultEntry {
            placeholder: "<TOKEN_8>".into(),
            entity: "TOKEN".into(),
            value: "sample".into(),
        },
    ];
    let mut vault = Vault::from(entries.clone());
    assert_eq!(vault.entries(), entries);
    let findings = [
        Finding::new("TOKEN", 0, 6, 1.0),
        Finding::new("TOKEN", 7, 11, 1.0),
    ];
    let out = redact("sample item", &findings, Action::Pseudonymize(&mut vault));
    assert_eq!(out, "<TOKEN_8> <TOKEN_9>");
    assert_eq!(restore(&out, &vault), "sample item");
    assert_eq!(vault.original("<TOKEN_2>"), Some("sample"));
    assert_eq!(vault.original("<标签_12>"), Some("invented"));
    assert_eq!(&vault.entries()[..3], entries);
    assert!(Vault::from(Vec::<VaultEntry>::new()).is_empty());
}
