use piiguard::{Vault, VaultEntry, restore};
use std::time::Instant;

fn entry(placeholder: &str, value: &str) -> VaultEntry {
    VaultEntry {
        placeholder: placeholder.into(),
        entity: "TOKEN".into(),
        value: value.into(),
    }
}

// Previous implementation is the compatibility oracle, including first-close
// matching on imported mappings which may contain more than one opener.
fn reference(text: &str, vault: &Vault) -> String {
    let max = vault
        .entries()
        .iter()
        .map(|e| e.placeholder.len())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    let mut rest = text;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let tail = &rest[lt..];
        let hit = tail
            .char_indices()
            .take_while(|(i, _)| *i < max)
            .find(|(_, c)| *c == '>')
            .and_then(|(gt, _)| vault.original(&tail[..=gt]).map(|v| (gt, v)));
        match hit {
            Some((gt, v)) => {
                out.push_str(v);
                rest = &tail[gt + 1..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[test]
fn first_close_and_nested_imported_mappings_preserve_contract() {
    let vault = Vault::from(vec![
        entry("<a>", "短"),
        entry("<<a>", "outer"),
        entry("<内>", "😀"),
        entry("<a>b>", "unreachable"),
        entry("<>", "empty"),
        entry("<o<内>", "nested"),
        entry("<😀>", "emoji"),
        entry("<😀x>", "long"),
        entry("<<内>", "second"),
    ]);
    let segments = [
        "a", "<", ">", "内", "😀", "o", "x", "<a>", "<<a>", "<😀x>", "<>", "plain",
    ];
    for x in segments {
        for y in segments {
            for z in segments {
                let s = format!("{x}{y}{z}");
                assert_eq!(restore(&s, &vault), reference(&s, &vault), "{s:?}");
            }
        }
    }
    let unmatched = "<".repeat(20) + "😀<内>><a>";
    assert_eq!(restore(&unmatched, &vault), reference(&unmatched, &vault));
    assert_eq!(restore("<<<😀><a>", &Vault::new()), "<<<😀><a>");
}

#[test]
#[ignore = "manual performance measurement; elapsed times are not CI gates"]
fn measure_long_literal_opener_run() {
    let long = format!("<{}>", "标".repeat(1365));
    let vault = Vault::from(vec![entry(&long, "long"), entry("<a>", "value")]);
    let input = format!(
        "{}>{}<a>{}",
        "<".repeat(24576),
        "字".repeat(512),
        "<".repeat(24576)
    );
    let expected = format!(
        "{}>{}value{}",
        "<".repeat(24576),
        "字".repeat(512),
        "<".repeat(24576)
    );
    let start = Instant::now();
    let out = restore(&input, &vault);
    let elapsed = start.elapsed();
    assert_eq!(out, expected);
    eprintln!(
        "long opener run: {} bytes, {} us",
        input.len(),
        elapsed.as_micros()
    );
    let control = "<a> normal text ".repeat(8192);
    let start = Instant::now();
    let out = restore(&control, &vault);
    let healthy_elapsed = start.elapsed();
    assert_eq!(out, "value normal text ".repeat(8192));
    eprintln!(
        "ordinary placeholders: {} bytes, {} us",
        control.len(),
        healthy_elapsed.as_micros()
    );
}
