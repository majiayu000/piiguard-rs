//! 内存映射表：占位符 `<ENTITY_n>` ↔ 原值。不做持久化；CLI 通过 serde 存成 JSON 文件。

use std::collections::HashMap;
use std::fmt::Write;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct VaultEntry {
    pub placeholder: String,
    pub entity: String,
    pub value: String,
}

#[derive(Debug, Clone, Default)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(from = "Vec<VaultEntry>")
)]
pub struct Vault {
    entries: Vec<VaultEntry>,
    // Index by entity first so an existing value can be looked up by borrowed strings.
    by_value: HashMap<String, HashMap<String, usize>>,
    by_placeholder: HashMap<String, usize>,
    counters: HashMap<String, usize>,
    max_placeholder_len: usize,
    max_nested_placeholder_len: usize,
}

pub(crate) fn placeholder(entity: &str, n: usize) -> String {
    format!("<{entity}_{n}>")
}

impl Vault {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[VaultEntry] {
        &self.entries
    }

    /// 占位符对应的原值。
    pub fn original(&self, placeholder: &str) -> Option<&str> {
        self.by_placeholder
            .get(placeholder)
            .map(|&i| self.entries[i].value.as_str())
    }

    pub(crate) fn max_placeholder_len(&self) -> usize {
        self.max_placeholder_len
    }

    pub(crate) fn max_nested_placeholder_len(&self) -> usize {
        self.max_nested_placeholder_len
    }

    /// 同一 (entity, value) 始终得到同一占位符；新分配时跳过 `avoid` 里已出现的占位符，
    /// 保证原文中字面存在的 `<EMAIL_1>` 不会在还原时被误替换。
    pub(crate) fn pseudonym(&mut self, entity: &str, value: &str, avoid: &str) -> &str {
        if let Some(&i) = self
            .by_value
            .get(entity)
            .and_then(|values| values.get(value))
        {
            return &self.entries[i].placeholder;
        }
        let counter = match self.counters.get_mut(entity) {
            Some(counter) => counter,
            None => self.counters.entry(entity.to_owned()).or_insert(0),
        };
        *counter += 1;
        let mut ph = placeholder(entity, *counter);
        while avoid.contains(&ph) {
            *counter += 1;
            // A document containing existing literal placeholders can occupy
            // many consecutive numbers. Reuse the rejected candidate buffer.
            ph.clear();
            write!(&mut ph, "<{entity}_{}>", *counter).expect("writing to a String cannot fail");
        }
        let i = self.entries.len();
        self.insert(VaultEntry {
            placeholder: ph,
            entity: entity.to_owned(),
            value: value.to_owned(),
        });
        &self.entries[i].placeholder
    }

    fn insert(&mut self, e: VaultEntry) {
        self.index_entry(&e, self.entries.len());
        self.entries.push(e);
    }

    fn index_entry(&mut self, e: &VaultEntry, i: usize) {
        let n = e
            .placeholder
            .strip_suffix('>')
            .and_then(|p| p.rsplit_once('_'))
            .and_then(|(_, n)| n.parse::<usize>().ok())
            .unwrap_or(0);
        if let Some(counter) = self.counters.get_mut(e.entity.as_str()) {
            *counter = (*counter).max(n);
        } else {
            self.counters.insert(e.entity.clone(), n);
        }
        self.max_placeholder_len = self.max_placeholder_len.max(e.placeholder.len());
        if let Some(tail) = e.placeholder.strip_prefix('<')
            && tail
                .split('>')
                .next()
                .is_some_and(|prefix| prefix.contains('<'))
        {
            self.max_nested_placeholder_len =
                self.max_nested_placeholder_len.max(e.placeholder.len());
        }
        if let Some(values) = self.by_value.get_mut(e.entity.as_str()) {
            values.insert(e.value.clone(), i);
        } else {
            self.by_value
                .insert(e.entity.clone(), HashMap::from([(e.value.clone(), i)]));
        }
        self.by_placeholder.insert(e.placeholder.clone(), i);
    }
}

// The wire format is the ordered entry sequence. Serialize it by reference
// instead of cloning the vault (including its internal lookup tables) to
// convert it into an owned Vec.
#[cfg(feature = "serde")]
impl serde::Serialize for Vault {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.entries.serialize(serializer)
    }
}

impl From<Vec<VaultEntry>> for Vault {
    fn from(entries: Vec<VaultEntry>) -> Self {
        let mut v = Vault::new();
        // Build the indices in the existing order, then take ownership of
        // the original entry buffer rather than growing a second vector.
        for (i, e) in entries.iter().enumerate() {
            v.index_entry(e, i);
        }
        v.entries = entries;
        v
    }
}

impl From<Vault> for Vec<VaultEntry> {
    fn from(v: Vault) -> Self {
        v.entries
    }
}
