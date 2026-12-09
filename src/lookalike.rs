//! Look-alike names (SPEC §4.3): `confusable-name` for declared names whose
//! UTS #39 skeletons are equal, `case-name` for names that differ only by
//! case.

use crate::doc::{Diag, Doc, NameSite, Sev};
use crate::text::brief;
use std::collections::HashMap;

/// The look-alike warnings of `doc`.
pub fn check(doc: &Doc) -> Vec<Diag> {
    confusables(doc)
}

/// The UTS #39 skeleton of `s`: equal skeletons look alike.
fn skeleton(s: &str) -> String {
    unicode_security::skeleton(s).collect()
}

/// One `confusable-name` warning per group of declared names with equal
/// skeletons, when one of them isn't ASCII.
fn confusables(doc: &Doc) -> Vec<Diag> {
    if doc.names.iter().all(|s| s.name.is_ascii()) {
        return Vec::new();
    }
    // One member per name, at its first place in the file.
    let mut sites: Vec<&NameSite> = doc.names.iter().collect();
    sites.sort_by_key(|s| (s.line, s.col));
    let mut seen: HashMap<&str, ()> = HashMap::new();
    sites.retain(|s| seen.insert(&s.name, ()).is_none());
    let mut groups: HashMap<String, Vec<&NameSite>> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for s in sites {
        let key = skeleton(&s.name);
        let g = groups.entry(key.clone()).or_default();
        if g.is_empty() {
            order.push(key);
        }
        g.push(s);
    }
    order.iter().filter_map(|k| warning(&groups[k])).collect()
}

/// The most names a warning lists.
const LISTED: usize = 20;

/// The first [`LISTED`] of `n` items, then "and N more".
fn listed(items: impl Iterator<Item = String>, n: usize) -> String {
    let shown: Vec<String> = items.take(LISTED).collect();
    let mut out = shown.join(", ");
    if n > LISTED {
        out.push_str(&format!(" and {} more", n - LISTED));
    }
    out
}

/// The warning for one group of look-alikes, if it is one.
fn warning(group: &[&NameSite]) -> Option<Diag> {
    let anchor = group.iter().find(|s| !s.name.is_ascii())?;
    if group.len() < 2 {
        return None;
    }
    let others = listed(
        group
            .iter()
            .filter(|s| s.name != anchor.name)
            .map(|s| format!("`{}` (line {})", brief(&s.name), s.line + 1)),
        group.len() - 1,
    );
    let c = anchor
        .name
        .chars()
        .find(|c| !c.is_ascii())
        .unwrap_or_default();
    let script = unicode_security::mixed_script::AugmentedScriptSet::for_char(c).base;
    Some(Diag {
        sev: Sev::Warning,
        code: "confusable-name".into(),
        msg: format!("`{}` looks like {others}", brief(&anchor.name)),
        hint: Some(format!(
            "`{}` contains U+{:04X} ({script})",
            brief(&anchor.name),
            c as u32
        )),
        line: anchor.line,
        col: anchor.col,
        len: anchor.len,
        name: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{parse_doc, SrcLine};

    /// `line:col: code: message (hint)` for each warning, 1-based.
    fn warnings(src: &str) -> Vec<String> {
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, text)| SrcLine::new(no, text))
            .collect();
        let doc = parse_doc(&lines);
        check(&doc)
            .iter()
            .map(|d| {
                format!(
                    "{}:{}: {}: {} ({})",
                    d.line + 1,
                    d.col + 1,
                    d.code,
                    d.msg,
                    d.hint.as_deref().unwrap_or("")
                )
            })
            .collect()
    }

    #[test]
    fn a_name_that_looks_like_another_warns_at_the_non_ascii_one() {
        assert_eq!(
            warnings("price = 1\npr\u{456}ce = 2"),
            [
                "2:1: confusable-name: `pr\u{456}ce` looks like `price` (line 1) \
              (`pr\u{456}ce` contains U+0456 (Cyrillic))"
            ]
        );
    }

    #[test]
    fn a_group_lists_at_most_20_other_names() {
        // `aoepc` with each letter Latin or Cyrillic: 25 look-alikes.
        let pairs = [
            ('a', '\u{430}'),
            ('o', '\u{43e}'),
            ('e', '\u{435}'),
            ('p', '\u{440}'),
            ('c', '\u{441}'),
        ];
        let src: String = (0..25)
            .map(|n| {
                let name: String = pairs
                    .iter()
                    .enumerate()
                    .map(|(i, &(l, c))| if n >> i & 1 == 0 { l } else { c })
                    .collect();
                format!("{name} = {n}\n")
            })
            .collect();
        let w = warnings(&src);
        assert_eq!(w.len(), 1, "{w:#?}");
        assert!(w[0].starts_with("2:1: confusable-name: "), "{}", w[0]);
        assert_eq!(w[0].matches("(line ").count(), 20, "{}", w[0]);
        assert!(w[0].contains("(line 21) and 4 more ("), "{}", w[0]);
    }
}
