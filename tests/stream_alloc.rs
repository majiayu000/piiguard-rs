use piiguard::{StreamRestorer, Vault, VaultEntry, restore};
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

fn vault() -> Vault {
    Vault::from(vec![VaultEntry {
        placeholder: "<TOKEN_1>".into(),
        entity: "TOKEN".into(),
        value: "invented".into(),
    }])
}

#[test]
fn complete_chunks_do_not_need_an_intermediate_copy() {
    let vault = vault();
    let chunk = format!("{} <TOKEN_1>", "λ".repeat(2048));
    let expected = restore(&chunk, &vault);
    let mut stream = StreamRestorer::new(&vault);
    BYTES.set(0);
    MEASURE.set(true);
    for _ in 0..1024 {
        assert_eq!(stream.push(&chunk), expected);
    }
    MEASURE.set(false);
    let bytes = BYTES.get();
    eprintln!("complete-chunk allocated bytes={bytes}");
    assert!(bytes <= chunk.len() * 1024, "allocated {bytes} bytes");
    assert_eq!(stream.finish(), "");
}

#[test]
fn all_utf8_chunk_boundaries_preserve_output() {
    let vault = vault();
    for source in [
        "",
        "no placeholder",
        "λ <TOKEN_1> Ω",
        "<TOKEN_1><TOKEN_1>",
        "<UNKNOWN> <TOKEN_1> <<TOKEN_1>",
        "prefix <TOK",
        "<TOKEN_1><TO",
    ] {
        let boundaries: Vec<_> = (0..=source.len())
            .filter(|i| source.is_char_boundary(*i))
            .collect();
        for &a in &boundaries {
            for &b in boundaries.iter().filter(|&&b| b >= a) {
                let mut stream = StreamRestorer::new(&vault);
                let mut actual = stream.push(&source[..a]);
                actual.push_str(&stream.push(""));
                actual.push_str(&stream.push(&source[a..b]));
                actual.push_str(&stream.push(&source[b..]));
                actual.push_str(&stream.finish());
                assert_eq!(actual, restore(source, &vault));
            }
        }
    }
}

#[test]
fn fragmented_prefixes_keep_the_pending_allocation() {
    let entity = "SYNTHETIC";
    let placeholder = format!("<{entity}_12345>");
    let vault = Vault::from(vec![VaultEntry {
        placeholder: placeholder.clone(),
        entity: entity.into(),
        value: "invented".into(),
    }]);
    let iterations = 1024;
    let mut stream = StreamRestorer::new(&vault);
    BYTES.set(0);
    MEASURE.set(true);
    for _ in 0..iterations {
        for i in 0..placeholder.len() {
            let out = stream.push(&placeholder[i..i + 1]);
            if i + 1 == placeholder.len() {
                assert_eq!(out, "invented");
            } else {
                assert_eq!(out, "");
                assert_eq!(stream.push(""), "");
            }
        }
    }
    MEASURE.set(false);
    let bytes = BYTES.get();
    eprintln!("fragmented-prefix allocated bytes={bytes}");
    assert!(bytes <= iterations * 128, "allocated {bytes} bytes");
    assert_eq!(stream.finish(), "");
}

#[test]
fn fragmented_unicode_prefixes_emit_only_after_resolving() {
    let vault = Vault::from(vec![VaultEntry {
        placeholder: "<短_1>".into(),
        entity: "短".into(),
        value: "invented".into(),
    }]);
    let mut stream = StreamRestorer::new(&vault);
    assert_eq!(stream.push("左 <"), "左 ");
    assert_eq!(stream.push("短"), "");
    assert_eq!(stream.push("_"), "");
    assert_eq!(stream.push(""), "");
    assert_eq!(stream.push("1"), "");
    assert_eq!(stream.push("> 右"), "invented 右");
    assert_eq!(stream.push("<短"), "");
    assert_eq!(stream.push("_9"), "<短_9");
    assert_eq!(stream.push(">"), ">");
    assert_eq!(stream.push("<短"), "");
    assert_eq!(stream.finish(), "<短");
}
