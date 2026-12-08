pub fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Up to three names close to `name`.
pub fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a String>) -> Vec<String> {
    let max = if name.chars().count() <= 3 { 1 } else { 2 };
    let mut c: Vec<(usize, &String)> = candidates
        .map(|k| (levenshtein(&k.to_lowercase(), &name.to_lowercase()), k))
        .filter(|(d, _)| *d <= max)
        .collect();
    c.sort();
    c.dedup();
    c.into_iter().take(3).map(|(_, k)| k.clone()).collect()
}

/// `B2`, `AA10`: an Excel-style cell reference.
pub fn is_cell_ref(s: &str) -> bool {
    let letters = s.chars().take_while(|c| c.is_ascii_uppercase()).count();
    let rest = &s[letters..];
    (1..=3).contains(&letters)
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit())
        && !rest.starts_with('0')
}

/// `B2` → (column 2, row 2), both 1-based.
pub fn parse_cell_ref(s: &str) -> Option<(usize, usize)> {
    if !is_cell_ref(s) {
        return None;
    }
    let letters: String = s.chars().take_while(|c| c.is_ascii_uppercase()).collect();
    let mut col = 0usize;
    for c in letters.chars() {
        col = col * 26 + (c as usize - 'A' as usize + 1);
    }
    let row: usize = s[letters.len()..].parse().ok()?;
    Some((col, row))
}

pub fn cell_name(col: usize, row: usize) -> String {
    let mut letters = String::new();
    let mut c = col;
    while c > 0 {
        let r = (c - 1) % 26;
        letters.insert(0, (b'A' + r as u8) as char);
        c = (c - 1) / 26;
    }
    format!("{letters}{row}")
}

pub fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// Splits a line into code and comment at the first `#` outside a string.
pub fn split_comment(line: &str) -> (&str, Option<&str>) {
    let mut in_str = false;
    let mut escape = false;
    for (i, c) in line.char_indices() {
        if in_str {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
        } else if c == '#' {
            return (&line[..i], Some(&line[i..]));
        }
    }
    (line, None)
}

/// Net count of open `(` and `[` outside strings.
pub fn bracket_depth(code: &str) -> i32 {
    let mut depth = 0;
    let mut in_str = false;
    let mut escape = false;
    for c in code.chars() {
        if in_str {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ => {}
        }
    }
    depth
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cells() {
        assert!(is_cell_ref("B2"));
        assert!(is_cell_ref("AA10"));
        assert!(!is_cell_ref("b2"));
        assert!(!is_cell_ref("B0"));
        assert!(!is_cell_ref("price"));
        assert_eq!(parse_cell_ref("AA10"), Some((27, 10)));
        assert_eq!(cell_name(27, 10), "AA10");
    }
}
