use piiguard::{Action, Analyzer, Vault, redact, restore};

// Published test cards, not live account numbers:
// https://docs.stripe.com/testing?testing-method=card-numbers#cards
const CARDS: [&str; 6] = [
    "4242424242424242",
    "5555555555554444",
    "2223003122003222",
    "6011111111111117",
    "3566002020360505",
    "4000056655665556",
];

fn grouped(value: &str) -> String {
    value
        .as_bytes()
        .chunks(4)
        .map(|s| std::str::from_utf8(s).unwrap())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn adjacent_grouped_cards_preserve_spans_and_redaction() {
    let analyzer = Analyzer::builder()
        .with_builtin(&["CREDIT_CARD"])
        .build()
        .unwrap();
    let prefix = "λ 卡号：";
    let suffix = "。";
    for i in 0..CARDS.len() {
        let first = grouped(CARDS[i]);
        let next = CARDS[(i + 1) % CARDS.len()];
        for second in [next.to_string(), grouped(next)] {
            let text = format!("{prefix}{first} {second}{suffix}");
            let findings = analyzer.analyze(&text);
            let actual: Vec<_> = findings
                .iter()
                .map(|f| (f.start, f.end, f.char_start, f.char_end))
                .collect();
            let p = prefix.chars().count();
            assert!(
                findings
                    .iter()
                    .all(|f| f.entity == "CREDIT_CARD" && f.score == 0.95)
            );
            assert_eq!(
                actual,
                [
                    (prefix.len(), prefix.len() + first.len(), p, p + first.len()),
                    (
                        prefix.len() + first.len() + 1,
                        text.len() - suffix.len(),
                        p + first.len() + 1,
                        p + first.len() + 1 + second.len()
                    )
                ]
            );
            assert_eq!(
                redact(&text, &findings, Action::Mask { ch: '*' }),
                format!(
                    "{prefix}{} {}{suffix}",
                    "*".repeat(first.len()),
                    "*".repeat(second.len())
                )
            );
            let mut vault = Vault::new();
            let pseudo = redact(&text, &findings, Action::Pseudonymize(&mut vault));
            assert_eq!(
                pseudo,
                format!("{prefix}<CREDIT_CARD_1> <CREDIT_CARD_2>{suffix}")
            );
            assert_eq!(restore(&pseudo, &vault), text);
        }
    }
}

#[test]
fn recovery_does_not_slice_longer_or_invalid_runs() {
    let analyzer = Analyzer::builder()
        .with_builtin(&["CREDIT_CARD"])
        .build()
        .unwrap();
    let first = grouped(CARDS[0]);
    let second = grouped(CARDS[1]);
    // Existing misses should not be turned into partial masking of a larger
    // number run or a pair lacking two issuer/Luhn-valid values.
    for text in [
        format!("x{first} {second}"),
        format!("{first} {second}x"),
        format!("0 {first} {second}"),
        format!("{first} {second} 0"),
        format!("{first} {}", "5555 5555 5555 4445"),
        format!("{first} 0000 0000 0000 0000"),
        format!("{first} {second} {}", grouped(CARDS[2])),
        "0000 ".repeat(16_384),
    ] {
        assert!(analyzer.analyze(&text).is_empty());
    }
}

#[test]
fn recovery_uses_existing_allow_threshold_and_context_rules() {
    let first = grouped(CARDS[0]);
    let second = CARDS[1];
    let text = format!("card: {first} {second}; alice@example.com");
    let analyzer = Analyzer::builder()
        .with_builtin(&["CREDIT_CARD", "EMAIL"])
        .threshold(0.9)
        .allow(&[first.as_str()])
        .build()
        .unwrap();
    let hits = analyzer.analyze(&text);
    assert_eq!(hits.len(), 2);
    assert_eq!(&text[hits[0].start..hits[0].end], second);
    assert_eq!(hits[0].score, 0.95);
    assert_eq!(hits[1].entity, "EMAIL");
    assert_eq!(&text[hits[1].start..hits[1].end], "alice@example.com");
    assert_eq!(hits[1].score, 0.9);

    // The first value is still suppressed when it directly follows an order
    // field; the second uses its own unchanged context-scoring rule.
    let text = format!("order={first} {second}");
    let analyzer = Analyzer::builder()
        .with_builtin(&["CREDIT_CARD"])
        .build()
        .unwrap();
    let hits = analyzer.analyze(&text);
    assert_eq!(hits.len(), 1);
    assert_eq!(&text[hits[0].start..hits[0].end], second);
    assert_eq!(hits[0].score, 0.7);
}
