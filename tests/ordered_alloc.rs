use piiguard::{Analyzer, Finding, PatternRecognizer, Recognizer};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
thread_local! {
    static COST: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}
struct Measuring;
fn account(size: usize) {
    COST.with(|s| {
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

#[test]
fn already_ordered_findings_reuse_storage() {
    const N: usize = 1024;
    let a = Analyzer::builder()
        .with_recognizer(PatternRecognizer::new("FIXTURE", "marker", 0.9).unwrap())
        .build()
        .unwrap();
    let mut max_bytes = 0;
    for prefix in ["text ", "界🙂 "] {
        let unit = format!("{prefix}marker ");
        let text = unit.repeat(N);
        let expected: Vec<_> = (0..N)
            .map(|i| Finding {
                entity: "FIXTURE".into(),
                start: i * unit.len() + prefix.len(),
                end: i * unit.len() + prefix.len() + 6,
                char_start: i * unit.chars().count() + prefix.chars().count(),
                char_end: i * unit.chars().count() + prefix.chars().count() + 6,
                score: 0.9,
            })
            .collect();
        assert_eq!(a.analyze(&text), expected);
        COST.with(|s| s.set(Some((0, 0))));
        let result = a.analyze(&text);
        let (requests, bytes) = COST.with(|s| s.replace(None).unwrap());
        assert_eq!(result, expected);
        eprintln!(
            "prefix={prefix:?} requests={requests} bytes={bytes} finding_size={}",
            std::mem::size_of::<Finding>()
        );
        // Entity strings, the growing Vec and Regex state still allocate.
        // A second 1024-Finding vector should not be allocated.
        max_bytes = max_bytes.max(bytes);
    }
    assert!(max_bytes < N * (2 * std::mem::size_of::<Finding>() + 16) + 4096);
}

#[derive(Clone)]
struct Fixture(Vec<Finding>);
impl Recognizer for Fixture {
    fn entity(&self) -> &str {
        "FIXTURE"
    }
    fn find(&self, _: &str, out: &mut Vec<Finding>) {
        out.extend(self.0.iter().cloned());
    }
}

#[test]
fn ordered_and_overlap_selection_preserve_priority() {
    let text = "a界bc🙂d";
    let boundaries: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    // Independent greedy oracle: priority rank, then all accepted intervals.
    // Positive lengths only; explicit zero-width control below.
    let mut seed = 12345u64;
    for trial in 0..512 {
        let mut findings = Vec::new();
        for i in 0..(trial % 13) {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let start = seed as usize % (boundaries.len() - 1);
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let end = start + 1 + seed as usize % (boundaries.len() - start - 1);
            let score = [0.5, 0.6, 0.9][(seed >> 32) as usize % 3];
            findings.push(Finding::new(
                format!("F{i}"),
                boundaries[start],
                boundaries[end],
                score,
            ));
        }
        if trial % 4 == 0 {
            findings.sort_by_key(|f| f.start);
        }
        let analyzer = Analyzer::builder()
            .with_recognizer(Fixture(findings.clone()))
            .build()
            .unwrap();
        let mut candidates = findings;
        candidates.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then((b.end - b.start).cmp(&(a.end - a.start)))
                .then(a.start.cmp(&b.start))
        });
        let mut expected: Vec<Finding> = vec![];
        for mut f in candidates {
            if expected
                .iter()
                .all(|k| k.end <= f.start || f.end <= k.start)
            {
                f.char_start = text[..f.start].chars().count();
                f.char_end = text[..f.end].chars().count();
                expected.push(f);
            }
        }
        expected.sort_by_key(|f| f.start);
        assert_eq!(analyzer.analyze(text), expected, "trial {trial}");
    }
    let zero = Finding::new("ZERO", 0, 0, 0.9);
    let a = Analyzer::builder()
        .with_recognizer(Fixture(vec![zero.clone()]))
        .build()
        .unwrap();
    assert_eq!(a.analyze(text), vec![zero]);
}

#[test]
fn heavily_filtered_results_do_not_retain_raw_capacity() {
    let a = Analyzer::builder()
        .with_recognizer(PatternRecognizer::new("FIXTURE", "skip|keep", 0.9).unwrap())
        .allow(&["skip"])
        .build()
        .unwrap();
    for n in [0, 1, 8, 64] {
        let text = format!("{}{}", "skip ".repeat(4096), "keep ".repeat(n));
        let result = a.analyze(&text);
        assert_eq!(result.len(), n);
        assert!(
            result.capacity() <= n.saturating_mul(2),
            "n={n} capacity={}",
            result.capacity()
        );
    }
}
