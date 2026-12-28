use piiguard::{StreamRestorer, Vault, VaultEntry, restore};

fn entry(placeholder: &str, value: &str) -> VaultEntry {
    VaultEntry {
        placeholder: placeholder.into(),
        entity: "TEST".into(),
        value: value.into(),
    }
}

#[test]
fn nested_imported_prefixes_match_first_close_at_every_split() {
    let vault = Vault::from(vec![
        entry("<outer<内>", "outer"),
        entry("<内>", "inner"),
        entry("<<x>", "double"),
        entry("<nested<orphan>", "nested"),
        entry("<x>", "x"),
        entry("<unreachable>tail>", "never"),
        entry("<内>suffix>", "never either"),
    ]);
    for (text, expected) in [
        ("前<outer<内>后<x>", "前outer后x"),
        ("<<x><x>", "doublex"),
        ("<nested<orphan>", "nested"),
        ("<unknown<内>tail", "<unknowninnertail"),
        ("<unreachable>tail>", "<unreachable>tail>"),
        ("<outer<内", "<outer<内"),
        ("literal <no > <outer<内>", "literal <no > outer"),
    ] {
        assert_eq!(restore(text, &vault), expected);
        let boundaries: Vec<_> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        for &a in &boundaries {
            for &b in boundaries.iter().filter(|&&b| b >= a) {
                let mut stream = StreamRestorer::new(&vault);
                let actual = stream.push(&text[..a])
                    + &stream.push(&text[a..b])
                    + &stream.push(&text[b..])
                    + &stream.finish();
                assert_eq!(actual, expected, "{text:?} splits {a}, {b}");
            }
        }
    }
}
