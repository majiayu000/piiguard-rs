#![cfg(feature = "serde")]

use piiguard::{Action, Finding, Vault, VaultEntry, redact, restore};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static TRACK: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

struct Alloc;

fn account(size: usize) {
    let _ = TRACK.try_with(|state| {
        if let Some((count, bytes)) = state.get() {
            state.set(Some((count + 1, bytes + size)));
        }
    });
}

unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        account(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        account(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        account(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Alloc = Alloc;

#[test]
fn serialization_borrows_entries_without_cloning_indices() {
    let entries: Vec<_> = (1..=4096)
        .map(|n| VaultEntry {
            placeholder: format!("<TOKEN_{n}>"),
            entity: "TOKEN".into(),
            value: format!("synthetic-雪-{n}"),
        })
        .collect();
    let vault = Vault::from(entries.clone());
    // Preallocate the actual output to isolate allocations from the serializer.
    let expect = serde_json::to_vec_pretty(&entries).unwrap();
    let mut output = Vec::with_capacity(expect.len());
    let ptr = output.as_ptr();
    TRACK.with(|state| state.set(Some((0, 0))));
    let result = serde_json::to_writer_pretty(&mut output, &vault);
    let (requests, bytes) = TRACK.with(|state| state.replace(None).unwrap());
    result.unwrap();
    assert_eq!(output, expect);
    assert_eq!(output.as_ptr(), ptr);
    eprintln!(
        "vault JSON bytes={} requests={requests} allocated={bytes}",
        output.len()
    );
    assert_eq!((requests, bytes), (0, 0));
}

#[test]
fn serialization_preserves_order_duplicates_escapes_and_restore() {
    let entries = vec![
        VaultEntry {
            placeholder: "<标签_4>".into(),
            entity: "标签".into(),
            value: "雪\n\"\\🎵".into(),
        },
        VaultEntry {
            placeholder: "<TOKEN_2>".into(),
            entity: "TOKEN".into(),
            value: "same".into(),
        },
        VaultEntry {
            placeholder: "<TOKEN_7>".into(),
            entity: "TOKEN".into(),
            value: "same".into(),
        },
    ];
    for entries in [Vec::new(), entries] {
        let vault = Vault::from(entries.clone());
        assert_eq!(
            serde_json::to_string(&vault).unwrap(),
            serde_json::to_string(&entries).unwrap()
        );
        let json = serde_json::to_string_pretty(&vault).unwrap();
        assert_eq!(json, serde_json::to_string_pretty(&entries).unwrap());
        let mut restored: Vault = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.entries(), entries);
        for e in &entries {
            assert_eq!(restored.original(&e.placeholder), Some(e.value.as_str()));
        }
        let text = "same new";
        let findings = [
            Finding::new("TOKEN", 0, 4, 1.0),
            Finding::new("TOKEN", 5, 8, 1.0),
        ];
        let out = redact(text, &findings, Action::Pseudonymize(&mut restored));
        let expected = if entries.is_empty() {
            "<TOKEN_1> <TOKEN_2>"
        } else {
            "<TOKEN_7> <TOKEN_8>"
        };
        assert_eq!(out, expected);
        assert_eq!(restore(&out, &restored), text);
    }
}
