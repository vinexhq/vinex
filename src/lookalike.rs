//! Look-alike names (SPEC §4.3): `confusable-name` for declared names whose
//! UTS #39 skeletons are equal, `case-name` for names that differ only by
//! case.

use crate::doc::{Diag, Doc, NameKind, NameSite, Sev};
use crate::functions::BUILTINS;
use crate::text::brief;
use crate::units::Registry;
use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use unicode_normalization::{IsNormalized, UnicodeNormalization};
use unicode_security::mixed_script::AugmentedScriptSet;

/// The look-alike warnings of `doc`.
pub fn check(doc: &Doc) -> Vec<Diag> {
    let mut out = confusables(doc);
    out.extend(case_names(doc));
    out.sort_by_key(|d| (d.line, d.col));
    out
}

/// `s` under Unicode default case folding, for comparing names: equal
/// for names that differ only by case. Lowercase of uppercase of
/// lowercase, character by character, makes `ß`, `ẞ` and `SS` one name, and
/// `σ`, `ς` and `Σ`; the dotless `ı` folds to itself, as Unicode has it.
fn fold(s: &str) -> Cow<'_, str> {
    if s.is_ascii() {
        return if s.bytes().any(|b| b.is_ascii_uppercase()) {
            s.to_ascii_lowercase().into()
        } else {
            s.into()
        };
    }
    let mut folded = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            folded.push(c.to_ascii_lowercase());
        } else if c == '\u{131}' {
            folded.push(c);
        } else {
            folded.extend(
                c.to_lowercase()
                    .flat_map(char::to_uppercase)
                    .flat_map(char::to_lowercase),
            );
        }
    }
    if unicode_normalization::is_nfc_quick(folded.chars()) == IsNormalized::Yes {
        return folded.into();
    }
    folded.nfc().collect::<String>().into()
}

/// Where a name is declared, for `case-name`: top-level names, units, the
/// parameters of one function and the columns of one table are each a
/// scope.
fn scope(kind: NameKind) -> NameKind {
    match kind {
        NameKind::Value | NameKind::Function | NameKind::Table | NameKind::Grid => NameKind::Value,
        k => k,
    }
}

/// A scope and a name in it, case-folded.
type Folded<'a> = (NameKind, Cow<'a, str>);

/// One `case-name` warning per group of names in one scope that differ
/// only by case, at its second name.
fn case_names(doc: &Doc) -> Vec<Diag> {
    let mut sites: Vec<&NameSite> = doc.names.iter().collect();
    sites.sort_by_key(|s| (s.line, s.col));
    // Each name's first place, by scope and folded name; the groups of
    // more than one name, in the order of their second; the names in them
    // (each once per scope, at its first place).
    let mut first: HashMap<Folded, (&NameSite, Option<usize>)> = HashMap::new();
    let mut groups: Vec<Vec<&NameSite>> = Vec::new();
    let mut seen: HashSet<(NameKind, &str)> = HashSet::new();
    // Names shorter than three characters are notation (`T` and `t`).
    for s in sites
        .into_iter()
        .filter(|s| s.name.chars().nth(2).is_some())
    {
        let scope = scope(s.kind);
        match first.entry((scope, fold(&s.name))) {
            Entry::Vacant(v) => {
                v.insert((s, None));
            }
            Entry::Occupied(mut o) => {
                let (f, g) = o.get_mut();
                if f.name == s.name {
                    continue;
                }
                match g {
                    None => {
                        seen.insert((scope, &f.name));
                        seen.insert((scope, &s.name));
                        groups.push(vec![f, s]);
                        *g = Some(groups.len() - 1);
                    }
                    Some(i) => {
                        if seen.insert((scope, &s.name)) {
                            groups[*i].push(s);
                        }
                    }
                }
            }
        }
    }
    groups
        .iter()
        .map(|g| {
            let anchor = g[1];
            let others = listed(
                g.iter()
                    .enumerate()
                    .filter(|&(k, _)| k != 1)
                    .map(|(_, s)| format!("`{}` (line {})", brief(&s.name), s.line + 1)),
                g.len() - 1,
            );
            Diag {
                sev: Sev::Warning,
                code: "case-name".into(),
                msg: format!(
                    "`{}` differs only by case from {others}",
                    brief(&anchor.name)
                ),
                hint: Some("names are case-sensitive: these are different names".into()),
                line: anchor.line,
                col: anchor.col,
                len: anchor.len,
                name: Some(named(
                    &anchor.name,
                    g.iter()
                        .enumerate()
                        .filter(|&(k, _)| k != 1)
                        .map(|(_, s)| s.name.as_str()),
                )),
            }
        })
        .collect()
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
    /// A built-in function: those names are case-insensitive, so it is
    /// compared in lower and upper case (`аbs` and `АВЅ` both look like
    /// `ABS`). Declared names, functions included, are compared as written.
    function: bool,
    /// A declared unit's plural (`seats` for `unit seat`), compared too.
    plural: Option<String>,
}

impl<'a> Member<'a> {
    fn keys(&self, skeletons: &mut Skeletons) -> Vec<String> {
        if self.function {
            vec![
                skeletons.of(&self.name.to_lowercase()),
                skeletons.of(&self.name.to_uppercase()),
            ]
        } else {
            let mut keys = vec![skeletons.of(self.name)];
            keys.extend(self.plural.as_deref().map(|p| skeletons.of(p)));
            keys
        }
    }

    /// The form of it that `like` looks like: its plural, or a built-in
    /// function's lowercase or uppercase.
    fn form(&self, like: &str) -> Cow<'a, str> {
        let k = skeleton(like);
        let plural = self.plural.as_deref().filter(|p| skeleton(p) == k);
        if let Some(p) = plural {
            return p.to_string().into();
        }
        if self.function {
            let lower = self.name.to_lowercase();
            if skeleton(&lower) == k {
                return lower.into();
            }
            return self.name.to_uppercase().into();
        }
        self.name.into()
    }

    /// How it is named in a warning about `like`, a name that looks like
    /// it (by its plural, for a unit whose plural `like` looks like).
    fn shown(&self, like: &str) -> String {
        match (self.site, &self.plural) {
            (Some(s), Some(p)) if skeleton(p) == skeleton(like) => format!(
                "`{}` (plural of `{}`, line {})",
                brief(p),
                brief(self.name),
                s.line + 1
            ),
            (Some(s), _) => format!("`{}` (line {})", brief(self.name), s.line + 1),
            (None, _) => format!("the built-in {} `{}`", self.builtin, self.name),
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

/// Skeletons, character by character where that gives the same string:
/// when no character of the name or of its prototype has a canonical
/// combining class, so the normalisations reorder nothing
/// (`cached_skeletons_are_skeletons`). Names are short and repeat their
/// characters; the full skeleton costs much more.
#[derive(Default)]
struct Skeletons {
    /// A character's skeleton, or `None` where it has a combining mark.
    chars: HashMap<char, Option<String>>,
}

impl Skeletons {
    fn of(&mut self, s: &str) -> String {
        static ASCII: OnceLock<Vec<String>> = OnceLock::new();
        let ascii = ASCII.get_or_init(|| {
            (0..128u8)
                .map(|b| skeleton(&char::from(b).to_string()))
                .collect()
        });
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            if c.is_ascii() {
                out.push_str(&ascii[c as usize]);
                continue;
            }
            let one = self.chars.entry(c).or_insert_with(|| {
                let simple = |s: &str| {
                    s.chars()
                        .nfd()
                        .all(|c| unicode_normalization::char::canonical_combining_class(c) == 0)
                };
                let k = skeleton(&c.to_string());
                (simple(&c.to_string()) && simple(&k)).then_some(k)
            });
            match one {
                Some(k) => out.push_str(k),
                None => return skeleton(s),
            }
        }
        out
    }
}

/// Joins the groups of `a` and `b`.
fn union(parent: &mut [usize], a: usize, b: usize) {
    let (a, b) = (find(parent, a), find(parent, b));
    parent[b] = a;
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
fn confusables<'a>(doc: &'a Doc) -> Vec<Diag> {
    if doc.names.iter().all(|s| s.name.is_ascii()) {
        return Vec::new();
    }
    // A unit's plural is its own when the registry gives it to it.
    let member = |s: &'a NameSite| Member {
        name: &s.name,
        site: Some(s),
        builtin: "",
        function: false,
        plural: (s.kind == NameKind::Unit)
            .then(|| format!("{}s", s.name))
            .filter(|p| doc.reg.resolve(p) == Some(s.name.as_str())),
    };
    let mut sites: Vec<&NameSite> = doc.names.iter().collect();
    sites.sort_by_key(|s| (s.line, s.col));
    // Each declared name once, at its first place in the file: those that
    // aren't ASCII (only a group with one of them warns), then the ASCII
    // names that look like one of them; then the built-in names that do.
    let mut skeletons = Skeletons::default();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut members: Vec<Member> = Vec::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut owner: HashMap<String, usize> = HashMap::new();
    for s in sites.iter().filter(|s| !s.name.is_ascii()) {
        let m = member(s);
        if seen.insert(m.name) {
            let i = members.len();
            parent.push(i);
            for k in m.keys(&mut skeletons) {
                let o = *owner.entry(k).or_insert(i);
                union(&mut parent, o, i);
            }
            members.push(m);
        }
    }
    let ascii = sites
        .iter()
        .filter(|s| s.name.is_ascii())
        .map(|s| member(s));
    let builtin = builtins().iter().map(|(name, kind)| Member {
        name,
        site: None,
        builtin: kind,
        function: *kind == "function",
        plural: None,
    });
    for m in ascii.chain(builtin) {
        let alike: Vec<usize> = m
            .keys(&mut skeletons)
            .iter()
            .filter_map(|k| owner.get(k).copied())
            .collect();
        if alike.is_empty() || m.site.is_some() && !seen.insert(m.name) {
            continue;
        }
        let i = members.len();
        parent.push(i);
        for o in alike {
            union(&mut parent, o, i);
        }
        members.push(m);
    }
    // Groups of more than one name, each in the order of the file (the
    // built-in names last), in the order of their first name.
    let roots: Vec<usize> = (0..members.len()).map(|i| find(&mut parent, i)).collect();
    let mut size = vec![0usize; members.len()];
    for &r in &roots {
        size[r] += 1;
    }
    let mut at: Vec<Option<usize>> = vec![None; members.len()];
    let mut groups: Vec<Vec<&Member>> = Vec::new();
    for (m, &r) in members.iter().zip(&roots).filter(|(_, &r)| size[r] > 1) {
        let g = *at[r].get_or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(m);
    }
    let place = |m: &Member| m.site.map_or((1, 0, 0), |s| (0, s.line, s.col));
    for g in &mut groups {
        g.sort_by_key(|m| place(m));
    }
    groups.sort_by_key(|g| place(g[0]));
    groups.iter().filter_map(|g| warning(g)).collect()
}

/// The most names a warning lists.
const LISTED: usize = 20;

/// A warning's `name` (§14.3): the name it is on, then at most [`LISTED`]
/// others, comma-separated.
fn named<'a>(first: &'a str, others: impl Iterator<Item = &'a str>) -> String {
    std::iter::once(first)
        .chain(others.take(LISTED))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The first [`LISTED`] of `n` items, then "and N more".
fn listed(items: impl Iterator<Item = String>, n: usize) -> String {
    let shown: Vec<String> = items.take(LISTED).collect();
    let mut out = shown.join(", ");
    if n > LISTED {
        out.push_str(&format!(" and {} more", n - LISTED));
    }
    out
}

/// How many characters of `name` are not in its main script: those of a
/// script other than the one most of its letters are in (`größе`, with a
/// Cyrillic `е`, has 1; `größe` and `Δ` alone have 0).
fn mixed(name: &str) -> usize {
    let mut counts = HashMap::new();
    let mut total = 0;
    for c in name.chars() {
        let script = AugmentedScriptSet::for_char(c).base;
        if !script.is_common() && !script.is_inherited() {
            total += 1;
            *counts.entry(script).or_insert(0) += 1;
        }
    }
    total - counts.values().max().copied().unwrap_or(0)
}

/// The warning for one group of look-alikes, if it is one: on the declared
/// name that mixes scripts most (the later one if several do), compared
/// with the name that mixes them least (the first one if several do).
fn warning(group: &[&Member]) -> Option<Diag> {
    // Built-in names are ASCII: a name that isn't is declared.
    let at = (0..group.len())
        .filter(|&k| !group[k].name.is_ascii())
        .max_by_key(|&k| mixed(group[k].name))?;
    let (anchor, site) = (group[at], group[at].site?);
    let like = (0..group.len())
        .filter(|&k| k != at)
        .min_by_key(|&k| mixed(group[k].name))?;
    let others = listed(
        group
            .iter()
            .enumerate()
            .filter(|&(k, _)| k != at)
            .map(|(_, m)| m.shown(anchor.name)),
        group.len() - 1,
    );
    // The first character where the two differ.
    let form = group[like].form(anchor.name);
    let same = anchor
        .name
        .chars()
        .zip(form.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let differs = anchor.name.chars().nth(same);
    let hint = match (differs, form.chars().nth(same)) {
        (Some(a), Some(b)) => format!(
            "`{}` has U+{:04X} ({}) where {} has U+{:04X}",
            brief(anchor.name),
            a as u32,
            AugmentedScriptSet::for_char(a).base,
            group[like].shown(anchor.name),
            b as u32
        ),
        _ => {
            let c = differs
                .filter(|c| !c.is_ascii())
                .or_else(|| anchor.name.chars().find(|c| !c.is_ascii()))
                .unwrap_or_default();
            format!(
                "`{}` contains U+{:04X} ({})",
                brief(anchor.name),
                c as u32,
                AugmentedScriptSet::for_char(c).base
            )
        }
    };
    Some(Diag {
        sev: Sev::Warning,
        code: "confusable-name".into(),
        msg: format!("`{}` looks like {others}", brief(anchor.name)),
        hint: Some(hint),
        line: site.line,
        col: site.col,
        len: site.len,
        name: Some(named(
            anchor.name,
            group
                .iter()
                .enumerate()
                .filter(|&(k, m)| k != at && m.site.is_some())
                .map(|(_, m)| m.name),
        )),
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
              (`pr\u{456}ce` has U+0456 (Cyrillic) where `price` (line 1) has U+0069)"
            ]
        );
    }

    #[test]
    fn the_warning_is_on_the_name_that_mixes_scripts_and_names_what_differs() {
        // The honest name may come second, and have letters that aren't
        // ASCII: the warning is on the one that mixes scripts, at the
        // character that differs.
        for (src, at, hint) in [
            (
                "gr\u{f6}\u{df}\u{435} = 2\ngr\u{f6}\u{df}e = 1",
                "1:1",
                "`gr\u{f6}\u{df}\u{435}` has U+0435 (Cyrillic) where `gr\u{f6}\u{df}e` (line 2) has U+0065",
            ),
            (
                "pre\u{e7}o = 1\npre\u{e7}\u{43e} = 2",
                "2:1",
                "`pre\u{e7}\u{43e}` has U+043E (Cyrillic) where `pre\u{e7}o` (line 1) has U+006F",
            ),
            (
                "\u{394}pr\u{456}ce = 1\n\u{394}price = 2",
                "1:1",
                "`\u{394}pr\u{456}ce` has U+0456 (Cyrillic) where `\u{394}price` (line 2) has U+0069",
            ),
            (
                "fn \u{430}bs(x) = x",
                "1:4",
                "`\u{430}bs` has U+0430 (Cyrillic) where the built-in function `ABS` has U+0061",
            ),
        ] {
            let w = warnings(src);
            assert_eq!(w.len(), 1, "{w:#?}");
            assert!(w[0].starts_with(&format!("{at}: confusable-name: ")), "{w:#?}");
            assert!(w[0].ends_with(&format!("({hint})")), "{w:#?}");
        }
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
        // On the last of those that mix scripts most (two Cyrillic letters
        // of five), compared with the all-Latin `aoepc`.
        assert!(w[0].starts_with("25:1: confusable-name: "), "{}", w[0]);
        assert_eq!(w[0].matches("(line ").count(), 20 + 1, "{}", w[0]);
        assert!(w[0].contains("(line 20) and 4 more ("), "{}", w[0]);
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
    fn a_decoy_with_a_functions_name_in_uppercase_silences_nothing() {
        // `РRICE` (Cyrillic Р) as a value, a parameter or a column, then
        // `fn рrice` (Cyrillic р): the function still looks like `price`.
        for decoy in [
            "\u{420}RICE = 1\n",
            "fn f(\u{420}RICE) = 1\n",
            "table t\n| \u{420}RICE |\n| 1 |\n\n",
        ] {
            let src = format!("price = 1\n{decoy}fn \u{440}rice(x) = x");
            let w = warnings(&src);
            assert!(
                w.iter()
                    .any(|w| w.contains("`\u{440}rice` looks like `price` (line 1)")
                        || w.contains("`price` (line 1)") && w.contains("`\u{440}rice`")),
                "{decoy:?}: {w:#?}"
            );
        }
        // A value named like a built-in function doesn't hide it.
        let w = warnings("ABS = 1\n\u{430}bs = 3");
        assert!(
            w.iter().any(|w| w.contains("the built-in function `ABS`")),
            "{w:#?}"
        );
    }

    #[test]
    fn a_declared_unit_is_compared_by_its_plural_too() {
        // `10 ѕeats` (Cyrillic ѕ) reads as `10 seats`, the plural of `seat`.
        let w = warnings("unit seat\nunit \u{455}eats = 2 seat");
        assert_eq!(w.len(), 1, "{w:#?}");
        assert!(
            w[0].starts_with(
                "2:6: confusable-name: `\u{455}eats` looks like `seats` (plural of `seat`, line 1)"
            ),
            "{w:#?}"
        );
        // One warning for a unit and its plural.
        assert_eq!(warnings("unit seat\nunit \u{455}eat").len(), 1);
    }

    #[test]
    fn a_warning_names_the_declared_names_it_is_about() {
        let doc = |src: &str| {
            let lines: Vec<SrcLine> = src
                .lines()
                .enumerate()
                .map(|(no, text)| SrcLine::new(no, text))
                .collect();
            parse_doc(&lines)
        };
        let names = |src: &str| -> Vec<Option<String>> {
            check(&doc(src)).into_iter().map(|d| d.name).collect()
        };
        // The name warned about first, then the others that are declared.
        assert_eq!(
            names("price = 1\npr\u{456}ce = 2\n\u{430}bs = 3"),
            [
                Some("pr\u{456}ce, price".to_string()),
                Some("\u{430}bs".to_string())
            ]
        );
        assert_eq!(
            names("Price = 1\nprice = 2"),
            [Some("price, Price".to_string())]
        );
    }

    #[test]
    fn cached_skeletons_are_skeletons() {
        // ASCII, letters, decomposable letters, combining marks (which
        // reorder), and characters whose prototype has a mark.
        let chars: Vec<char> = (0..128u8)
            .map(char::from)
            .chain([
                '\u{e9}', '\u{1ec7}', '\u{430}', '\u{456}', '\u{3a9}', '\u{2126}',
            ])
            .chain([
                '\u{301}',
                '\u{323}',
                '\u{302}',
                '\u{334}',
                '\u{1e9b}',
                '\u{1d68a}',
            ])
            .chain([
                '\u{fb01}', '\u{2460}', '\u{a7f2}', '\u{a4f}', '\u{1f1}', '\u{457}',
            ])
            .collect();
        let mut cache = Skeletons::default();
        for &a in &chars {
            for &b in &chars {
                for s in [format!("{a}{b}"), format!("{a}{b}{a}")] {
                    assert_eq!(cache.of(&s), skeleton(&s), "{s:?}");
                }
            }
        }
    }

    #[test]
    fn names_of_one_scope_that_differ_only_by_case_warn() {
        assert_eq!(
            warnings(
                "Price = 1\nprice = 2\ntable t\n| Total | total |\n| 1 | 2 |\n\
                 fn f(abc, ABC) = abc\nunit seat\nunit Seat"
            ),
            [
                "2:1: case-name: `price` differs only by case from `Price` (line 1) \
                 (names are case-sensitive: these are different names)",
                "4:11: case-name: `total` differs only by case from `Total` (line 4) \
                 (names are case-sensitive: these are different names)",
                "6:11: case-name: `ABC` differs only by case from `abc` (line 6) \
                 (names are case-sensitive: these are different names)",
                "8:6: case-name: `Seat` differs only by case from `seat` (line 7) \
                 (names are case-sensitive: these are different names)",
            ]
        );
        // Columns, parameters, units and top-level names are different
        // scopes; so are the columns of two tables.
        assert_eq!(
            warnings(
                "total = 1\nunit Total\nfn f(TOTAL) = 1\n\
                 table t\n| Total |\n| 1 |\n\ntable u\n| total |\n| 1 |"
            ),
            [""; 0]
        );
    }

    #[test]
    fn names_shorter_than_three_characters_may_differ_by_case() {
        // `T` and `t`, `m` and `M`: temperature and time, mass and molar
        // mass. Notation, not a slip.
        assert_eq!(
            warnings("T = 300\nt = 5\nm = 2\nM = 0.018\nVo = 1\nvo = 2\n\u{df} = 1\nSS = 2"),
            [""; 0]
        );
        assert_eq!(warnings("abc = 1\nABC = 2").len(), 1);
    }

    #[test]
    fn case_folding_equates_what_unicode_folds() {
        for (a, b) in [
            ("Price", "PRICE"),
            ("stra\u{df}e", "STRASSE"),
            ("stra\u{df}e", "STRA\u{1e9e}E"),
            ("\u{3c3}\u{3c2}", "\u{3a3}\u{3a3}"),
            ("\u{130}", "i\u{307}"),
            ("\u{1c4}", "\u{1c6}"),
            ("\u{13a0}", "\u{ab70}"),
            ("\u{10d0}", "\u{1c90}"),
            ("\u{1f0}", "J\u{30c}"),
        ] {
            assert_eq!(fold(a), fold(b), "{a} {b}");
        }
        for (a, b) in [("\u{131}", "i"), ("\u{131}", "I"), ("a", "\u{e4}")] {
            assert_ne!(fold(a), fold(b), "{a} {b}");
        }
    }
}
