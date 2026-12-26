use piiguard::{Analyzer, Finding, PatternRecognizer};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
thread_local! {
    static REQUESTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}
struct Measuring;
fn account(size: usize) {
    let _ = REQUESTS.try_with(|s| {
        if let Some((n, b)) = s.get() {
            s.set(Some((n + 1, b + size)));
        }
    });
}
unsafe impl GlobalAlloc for Measuring {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        account(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        account(n);
        unsafe { System.realloc(p, l, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static ALLOC: Measuring = Measuring;

fn measure(a: &Analyzer, text: &str) -> (Vec<Finding>, usize, usize) {
    REQUESTS.with(|s| s.set(Some((0, 0))));
    let found = a.analyze(text);
    let (n, b) = REQUESTS.with(|s| s.replace(None).unwrap());
    (found, n, b)
}

#[test]
fn ascii_context_windows_do_not_allocate_lowercase_strings() {
    // The IP is RFC 5737 documentation-only; the version context correctly
    // suppresses such synthetic input at the default threshold.
    const N: usize = 1024;
    let a = Analyzer::builder()
        .with_builtin(&["IP_ADDRESS"])
        .build()
        .unwrap();
    let mut max = 0;
    for name in ["version", "VERSION", "VeRsIoN"] {
        let text = format!("marker {name}=192.0.2.1 | ").repeat(N);
        assert!(a.analyze(&text).is_empty());
        let (found, count, bytes) = measure(&a, &text);
        eprintln!("name={name} rejected={N} requests={count} bytes={bytes}");
        assert!(found.is_empty());
        max = max.max(count);
    }
    // Findings themselves and their growing result vector still allocate.
    // The positive and negative windows must not add two allocations each.
    assert!(max < N * 2, "context window allocations remain: {max}");
}

#[test]
fn context_scores_and_offsets_preserve_window_and_unicode_rules() {
    let recognizer = PatternRecognizer::new("FIXTURE", "marker", 0.5)
        .unwrap()
        .context(&["tag", "İ", "ΟΣ", "标记"], 0.25)
        .negative_context(&["ver", "版本", "İ"], 0.125);
    let a = Analyzer::builder()
        .with_recognizer(recognizer)
        .threshold(0.0)
        .build()
        .unwrap();
    let cases = [
        ("marker".into(), 0.5),
        ("tag marker".into(), 0.75),
        ("TAG marker".into(), 0.75),
        ("TaG marker".into(), 0.75),
        (format!("tag{}marker", " ".repeat(29)), 0.75),
        (format!("tag{}marker", " ".repeat(30)), 0.5),
        ("ver=marker".into(), 0.375),
        ("VER=marker".into(), 0.375),
        ("server marker".into(), 0.5),
        ("tag ver:marker".into(), 0.625),
        ("版本：marker".into(), 0.375),
        ("标记 marker".into(), 0.75),
        ("İ：marker".into(), 0.625),
        ("ΟΣ marker".into(), 0.75),
        (format!("标记{}marker", "界".repeat(29) + " "), 0.75),
        (format!("标记{}marker", "界".repeat(30) + " "), 0.5),
        (format!("{}ver=marker", "a".repeat(13)), 0.5),
        (format!("{} ver=marker", "a".repeat(13)), 0.375),
    ];
    for (text, score) in cases {
        let start = text.find("marker").unwrap();
        assert_eq!(
            a.analyze(&text),
            vec![Finding {
                entity: "FIXTURE".to_owned(),
                start,
                end: start + 6,
                char_start: text[..start].chars().count(),
                char_end: text[..start].chars().count() + 6,
                score,
            }],
            "{text:?}"
        );
    }
}
