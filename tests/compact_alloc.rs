mod support;

use piiguard::{Analyzer, Finding};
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

fn measure(a: &Analyzer, text: &str) -> (Vec<Finding>, usize, usize) {
    COUNT.set(0);
    BYTES.set(0);
    MEASURE.set(true);
    let result = a.analyze(text);
    MEASURE.set(false);
    (result, COUNT.get(), BYTES.get())
}

#[test]
fn unformatted_rejected_candidates_do_not_allocate_compact_strings() {
    // Impossible or invalid synthetic values, chosen to reach the validators.
    let n = 1024;
    let mut worst = 0;
    for (entity, value) in [
        ("CN_PHONE", "15400000000"),
        ("CREDIT_CARD", "0000000000000001"),
        ("CN_BANK_CARD", "0000000000000001"),
    ] {
        let a = Analyzer::builder().with_builtin(&[entity]).build().unwrap();
        let text = format!("λ {value}|").repeat(n);
        assert!(a.analyze(&text).is_empty()); // warm the regex cache
        let (out, count, bytes) = measure(&a, &text);
        eprintln!("{entity} rejected requests={count} bytes={bytes}");
        assert!(out.is_empty());
        worst = worst.max(count);
    }
    assert!(worst < n / 2, "allocated {worst} times for one recognizer");
}

#[test]
fn compact_and_grouped_candidates_preserve_public_findings() {
    let bank = support::unionpay();
    let grouped_bank = format!(
        "{}-{}-{}-{}-{}",
        &bank[..4],
        &bank[4..8],
        &bank[8..12],
        &bank[12..16],
        &bank[16..]
    );
    for (entity, value, score) in [
        ("CN_PHONE", "13812345678", 0.55),
        ("CN_PHONE", "+8613812345678", 0.55),
        ("CN_PHONE", "0086 138 1234 5678", 0.55),
        ("CN_PHONE", "138-1234-5678", 0.55),
        ("CREDIT_CARD", "4111111111111111", 0.7),
        ("CREDIT_CARD", "4111 1111 1111 1111", 0.7),
        ("CREDIT_CARD", "4111-1111-1111-1111", 0.7),
        ("CN_BANK_CARD", bank.as_str(), 0.45),
        ("CN_BANK_CARD", grouped_bank.as_str(), 0.45),
    ] {
        let a = Analyzer::builder()
            .with_builtin(&[entity])
            .threshold(0.0)
            .build()
            .unwrap();
        let text = format!("λ {value} Ω");
        let expected = Finding {
            entity: entity.into(),
            start: 3,
            end: 3 + value.len(),
            char_start: 2,
            char_end: 2 + value.chars().count(),
            score,
        };
        assert_eq!(a.analyze(&text), vec![expected.clone()], "{value}");
        let text = format!("{text}|").repeat(1024);
        let warm = a.analyze(&text);
        let (out, count, bytes) = measure(&a, &text);
        eprintln!(
            "{entity} len={} accepted requests={count} bytes={bytes}",
            value.len()
        );
        assert_eq!(out, warm);
        assert_eq!(out.len(), 1024);
        for f in out {
            assert_eq!(&text[f.start..f.end], value);
            assert_eq!(f.score, score);
        }
    }
}
