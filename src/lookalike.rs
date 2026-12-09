//! Look-alike names (SPEC §4.3): `confusable-name` for declared names whose
//! UTS #39 skeletons are equal, `case-name` for names that differ only by
//! case.

use crate::doc::{Diag, Doc, NameKind, NameSite, Sev};
use crate::functions::BUILTINS;
use crate::text::brief;
use crate::units::Registry;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The look-alike warnings of `doc`.
pub fn check(doc: &Doc) -> Vec<Diag> {
    confusables(doc)
}

/// The UTS #39 skeleton of `s`: equal skeletons look alike.
fn skeleton(s: &str) -> String {
    unicode_security::skeleton(s).collect()
}

/// A name compared with the others: declared (`site`) or built in.
struct Member<'a> {
    name: &'a str,
    site: Option<&'a NameSite>,
    /// "function" or "unit" for a built-in name.
    builtin: &'static str,
    /// Function names are case-insensitive: compared in lower and upper
    /// case (`аbs` and `АВЅ` both look like `ABS`).
    function: bool,
}

impl Member<'_> {
    fn keys(&self, skeleton: impl Fn(&str) -> String) -> Vec<String> {
        if self.function {
            vec![
                skeleton(&self.name.to_lowercase()),
                skeleton(&self.name.to_uppercase()),
            ]
        } else {
            vec![skeleton(self.name)]
        }
    }

    fn shown(&self) -> String {
        match self.site {
            Some(s) => format!("`{}` (line {})", brief(self.name), s.line + 1),
            None => format!("the built-in {} `{}`", self.builtin, self.name),
        }
    }
}

/// Built-in names: functions and units (all ASCII), in a stable order.
fn builtins() -> &'static [(String, &'static str)] {
    static NAMES: OnceLock<Vec<(String, &'static str)>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut units: Vec<String> = Registry::new().names().map(String::from).collect();
        units.sort();
        let fns = BUILTINS.iter().map(|f| (f.to_string(), "function"));
        fns.chain(units.into_iter().map(|u| (u, "unit"))).collect()
    })
}

/// The skeleton of an ASCII name, character by character (the same as
/// [`skeleton`]: `ascii_skeletons_are_skeletons`).
fn ascii_skeleton(s: &str) -> String {
    static TABLE: OnceLock<Vec<String>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0..128u8)
            .map(|b| skeleton(&(b as char).to_string()))
            .collect()
    });
    s.bytes().map(|b| table[b as usize].as_str()).collect()
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// One `confusable-name` warning per group of names with equal skeletons —
/// the names the file declares and the built-in ones — when one of them
/// isn't ASCII.
fn confusables(doc: &Doc) -> Vec<Diag> {
    if doc.names.iter().all(|s| s.name.is_ascii()) {
        return Vec::new();
    }
    // One member per name, at its first place in the file; a declared
    // function hides the built-in one it names.
    let mut sites: Vec<&NameSite> = doc.names.iter().collect();
    sites.sort_by_key(|s| (s.line, s.col));
    let mut seen: HashSet<Cow<str>> = HashSet::new();
    let mut members: Vec<Member> = Vec::new();
    for s in sites {
        let function = s.kind == NameKind::Function;
        let id = if function {
            s.name.to_uppercase().into()
        } else {
            Cow::from(s.name.as_str())
        };
        if seen.insert(id) {
            members.push(Member {
                name: &s.name,
                site: Some(s),
                builtin: "",
                function,
            });
        }
    }
    for (name, builtin) in builtins() {
        if seen.insert(name.into()) {
            let function = *builtin == "function";
            members.push(Member {
                name,
                site: None,
                builtin,
                function,
            });
        }
    }
    // Look-alikes of the names that aren't ASCII (the only ones that can
    // warn), then the ASCII names that look like one of them.
    let mut parent: Vec<usize> = (0..members.len()).collect();
    let mut owner: HashMap<String, usize> = HashMap::new();
    for (i, m) in members
        .iter()
        .enumerate()
        .filter(|(_, m)| !m.name.is_ascii())
    {
        for k in m.keys(skeleton) {
            let o = *owner.entry(k).or_insert(i);
            let (a, b) = (find(&mut parent, o), find(&mut parent, i));
            parent[b] = a;
        }
    }
    for (i, m) in members
        .iter()
        .enumerate()
        .filter(|(_, m)| m.name.is_ascii())
    {
        for k in m.keys(ascii_skeleton) {
            if let Some(&o) = owner.get(&k) {
                let (a, b) = (find(&mut parent, o), find(&mut parent, i));
                parent[b] = a;
            }
        }
    }
    // The groups of more than one name, in the order of their first name.
    let roots: Vec<usize> = (0..members.len()).map(|i| find(&mut parent, i)).collect();
    let mut size = vec![0usize; members.len()];
    for &r in &roots {
        size[r] += 1;
    }
    let mut groups: HashMap<usize, Vec<&Member>> = HashMap::new();
    let mut order = Vec::new();
    for (m, &r) in members.iter().zip(&roots).filter(|(_, &r)| size[r] > 1) {
        let g = groups.entry(r).or_default();
        if g.is_empty() {
            order.push(r);
        }
        g.push(m);
    }
    order.iter().filter_map(|r| warning(&groups[r])).collect()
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
fn warning(group: &[&Member]) -> Option<Diag> {
    // Built-in names are ASCII: a name that isn't is declared.
    let at = group.iter().position(|m| !m.name.is_ascii())?;
    let (anchor, site) = (group[at], group[at].site?);
    let others = listed(
        group
            .iter()
            .enumerate()
            .filter(|&(k, _)| k != at)
            .map(|(_, m)| m.shown()),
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
        msg: format!("`{}` looks like {others}", brief(anchor.name)),
        hint: Some(format!(
            "`{}` contains U+{:04X} ({script})",
            brief(anchor.name),
            c as u32
        )),
        line: site.line,
        col: site.col,
        len: site.len,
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

    #[test]
    fn names_that_look_like_built_in_functions_and_units_warn() {
        let w = warnings("fn \u{410}\u{412}\u{405}(x) = x\n\u{455} = 1\nunit \u{455}\u{435}at");
        assert_eq!(w.len(), 2, "{w:#?}");
        assert!(
            w[0].starts_with("1:4: confusable-name: `\u{410}\u{412}\u{405}` looks like the built-in function `ABS` ("),
            "{}",
            w[0]
        );
        assert!(
            w[1].starts_with("2:1: confusable-name: `\u{455}` looks like the built-in unit `s` ("),
            "{}",
            w[1]
        );
        // A declared function hides the built-in one; ASCII names alone
        // never warn.
        assert_eq!(
            warnings("fn abs(x) = x\nfn sum(x) = x\nrn = 1\nm = 2"),
            [""; 0]
        );
    }

    #[test]
    fn ascii_skeletons_are_skeletons() {
        for a in 0..128u8 {
            for b in 0..128u8 {
                let s = String::from_utf8(vec![a, b]).unwrap();
                assert_eq!(ascii_skeleton(&s), skeleton(&s), "{s:?}");
            }
        }
    }
}
