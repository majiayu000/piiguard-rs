use piiguard::{Action, Finding, Vault, VaultEntry, redact, restore};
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
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if MEASURE.get() {
            COUNT.set(COUNT.get() + 1);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Alloc = Alloc;

#[test]
fn repeated_pseudonyms_do_not_allocate_a_placeholder_copy() {
    let text = "synthetic".repeat(4096);
    let findings: Vec<_> = (0..4096)
        .map(|i| Finding::new("TOKEN", i * 9, (i + 1) * 9, 1.0))
        .collect();
    let entries = vec![VaultEntry {
        placeholder: "<TOKEN_1>".into(),
        entity: "TOKEN".into(),
        value: "synthetic".into(),
    }];
    let mut vault = Vault::from(entries.clone());
    COUNT.set(0);
    MEASURE.set(true);
    let out = redact(&text, &findings, Action::Pseudonymize(&mut vault));
    MEASURE.set(false);
    let count = COUNT.get();
    eprintln!("pseudonym allocations={count}");
    assert_eq!(out, "<TOKEN_1>".repeat(4096));
    assert_eq!(vault.entries(), entries);
    assert_eq!(restore(&out, &vault), text);
    assert!(count <= 2 * findings.len() + 16, "allocated {count} times");
}

#[test]
fn new_and_existing_pseudonyms_keep_the_same_vault_and_text_order() {
    let mut vault = Vault::from(vec![VaultEntry {
        placeholder: "<标签_9>".into(),
        entity: "标签".into(),
        value: "existing".into(),
    }]);
    let mut input = String::from("<标签_10>｜");
    let mut expected = input.clone();
    let mut findings = Vec::new();
    for i in 0..=128 {
        let (entity, value, placeholder) = if i == 0 {
            ("标签", "existing".to_owned(), "<标签_9>".to_owned())
        } else {
            ("标签", format!("item-{i}"), format!("<标签_{}>", i + 10))
        };
        let start = input.len();
        input.push_str(&value);
        findings.push(Finding::new(entity, start, input.len(), 1.0));
        input.push('｜');
        expected.push_str(&placeholder);
        expected.push('｜');
    }
    for (entity, value, placeholder) in [
        ("OTHER", "item-1", "<OTHER_1>"),
        ("标签", "item-1", "<标签_11>"),
        ("标签", "existing", "<标签_9>"),
        ("OTHER", "item-1", "<OTHER_1>"),
    ] {
        let start = input.len();
        input.push_str(value);
        findings.push(Finding::new(entity, start, input.len(), 1.0));
        input.push('｜');
        expected.push_str(placeholder);
        expected.push('｜');
    }
    let out = redact(&input, &findings, Action::Pseudonymize(&mut vault));
    assert_eq!(out, expected);
    assert_eq!(restore(&out, &vault), input);
    assert_eq!(vault.len(), 130);
    assert_eq!(vault.entries()[0].placeholder, "<标签_9>");
    for (i, e) in vault.entries()[1..129].iter().enumerate() {
        assert_eq!(e.placeholder, format!("<标签_{}>", i + 11));
        assert_eq!(e.entity, "标签");
        assert_eq!(e.value, format!("item-{}", i + 1));
    }
    assert_eq!(vault.entries()[129].placeholder, "<OTHER_1>");
    assert_eq!(vault.original("<OTHER_1>"), Some("item-1"));
}

#[test]
fn borrowed_pseudonym_lookup_reuses_value_keys_across_entities() {
    let entities = ["TOKEN", "标签", "TOKEN_EXT", ""];
    let values = ["invented", "合成", "sample_1", "sample_2"];
    let mut entries = Vec::new();
    for entity in entities {
        for (i, value) in values.iter().enumerate() {
            entries.push(VaultEntry {
                placeholder: format!("<{entity}_{}>", i + 1),
                entity: entity.into(),
                value: (*value).into(),
            });
        }
    }
    // Imports preserve their entry order and use the last duplicate key.
    entries.push(VaultEntry {
        placeholder: "<TOKEN_9>".into(),
        entity: "TOKEN".into(),
        value: "invented".into(),
    });
    let mut vault = Vault::from(entries.clone());
    let mut input = String::new();
    let mut expected = String::new();
    let mut findings = Vec::new();
    for i in 0..4096 {
        let entity = entities[i % entities.len()];
        let value = values[(i / entities.len()) % values.len()];
        let start = input.len();
        input.push_str(value);
        findings.push(Finding::new(entity, start, input.len(), 1.0));
        input.push('|');
        let e = entries
            .iter()
            .rev()
            .find(|e| e.entity == entity && e.value == value)
            .unwrap();
        expected.push_str(&e.placeholder);
        expected.push('|');
    }
    COUNT.set(0);
    MEASURE.set(true);
    let out = redact(&input, &findings, Action::Pseudonymize(&mut vault));
    MEASURE.set(false);
    let count = COUNT.get();
    eprintln!("borrowed-key allocations={count}");
    assert_eq!(out, expected);
    assert_eq!(vault.entries(), entries);
    assert_eq!(restore(&out, &vault), input);
    assert!(count <= 16, "allocated {count} times");
    let out = redact(
        "fresh",
        &[Finding::new("TOKEN", 0, 5, 1.0)],
        Action::Pseudonymize(&mut vault),
    );
    assert_eq!(out, "<TOKEN_10>");
    assert_eq!(restore(&out, &vault), "fresh");
    assert_eq!(&vault.entries()[..entries.len()], entries);
}
