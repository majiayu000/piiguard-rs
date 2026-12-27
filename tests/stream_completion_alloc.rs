use piiguard::{StreamRestorer, Vault, VaultEntry, restore};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static LARGE: Cell<Option<usize>> = const { Cell::new(None) };
}
fn account(size: usize) {
    if size >= 65536 {
        let _ = LARGE.try_with(|c| {
            if let Some(n) = c.get() {
                c.set(Some(n + size));
            }
        });
    }
}
struct Alloc;
unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        account(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, old: Layout, size: usize) -> *mut u8 {
        account(size);
        unsafe { System.realloc(p, old, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOC: Alloc = Alloc;

fn vault() -> Vault {
    Vault::from(vec![
        VaultEntry {
            placeholder: "<SYNTHETIC_1>".into(),
            entity: "SYNTHETIC".into(),
            value: "invented".into(),
        },
        VaultEntry {
            placeholder: "<SYNTHETIC_123456789>".into(),
            entity: "SYNTHETIC".into(),
            value: "other".into(),
        },
    ])
}
#[test]
fn completing_prefix_does_not_copy_large_literal_suffix_twice() {
    let vault = vault();
    let suffix = "λ".repeat(65536);
    let chunk = format!("IC_1>{suffix}");
    let expected = restore(&format!("<SYNTHET{chunk}"), &vault);
    let mut r = StreamRestorer::new(&vault);
    assert_eq!(r.push("<SYNTHET"), "");
    LARGE.set(Some(0));
    let actual = r.push(&chunk);
    let measured = LARGE.replace(None).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(r.finish(), "");
    eprintln!(
        "large requested bytes={measured}, output bytes={}",
        actual.len()
    );
    assert!(measured <= actual.len());
}
#[test]
fn completion_and_fallbacks_match_whole_restore() {
    let vault = vault();
    for text in [
        "<SYNTHETIC_1>plain suffix padding padding padding",
        "<SYNTHETIC_1>plain <SYNTHETIC_1>",
        "<SYNTHETIC_7>not known; long suffix",
        "<SYNTHETIC_123456789>尾",
        "<SYNTHETIC_1>",
        "<SYNTHETIC_1",
        "<SYNTHETIC_1> > other plain padding",
    ] {
        for i in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
            let mut r = StreamRestorer::new(&vault);
            let actual = r.push(&text[..i]) + &r.push(&text[i..]) + &r.finish();
            assert_eq!(actual, restore(text, &vault));
        }
    }
}
