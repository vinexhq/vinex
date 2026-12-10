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

/// Up to three names close to `name` (ignoring case): within one edit for
/// names of up to three characters, two otherwise; closest first, then by
/// name. Cheap per candidate (no allocation for ASCII names, and a
/// candidate whose length is too different is skipped at once), since a
/// file can have many unknown names and many names to suggest.
pub fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a String>) -> Vec<String> {
    let target: Vec<char> = name.to_lowercase().chars().collect();
    let max = if name.chars().count() <= 3 { 1 } else { 2 };
    let mut chars = Vec::new();
    let mut rows = (Vec::new(), Vec::new());
    let mut c: Vec<(usize, &String)> = candidates
        .filter_map(|k| {
            chars.clear();
            if k.is_ascii() {
                chars.extend(k.chars().map(|c| c.to_ascii_lowercase()));
            } else {
                chars.extend(k.to_lowercase().chars());
            }
            within(&chars, &target, max, &mut rows).map(|d| (d, k))
        })
        .collect();
    c.sort();
    c.dedup();
    c.into_iter().take(3).map(|(_, k)| k.clone()).collect()
}

/// The edit distance between `a` and `b` if it is at most `max`, with the
/// two rows of the table to work in.
fn within(
    a: &[char],
    b: &[char],
    max: usize,
    rows: &mut (Vec<usize>, Vec<usize>),
) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let (prev, cur) = rows;
    prev.clear();
    prev.extend(0..=b.len());
    for i in 1..=a.len() {
        cur.clear();
        cur.push(i);
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur.push((prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost));
        }
        if cur.iter().min().is_some_and(|&m| m > max) {
            return None;
        }
        std::mem::swap(prev, cur);
    }
    Some(prev[b.len()]).filter(|&d| d <= max)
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

/// `A`, `XFD`: a whole column, one end of `A:C`.
pub fn is_col_ref(s: &str) -> bool {
    (1..=3).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_uppercase())
}

/// `1`, `12`: a whole row, one end of `1:3`.
pub fn is_row_ref(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && !s.starts_with('0')
}

/// Whether `a:b` is a grid range: two cells, two columns or two rows.
pub fn is_range(a: &str, b: &str) -> bool {
    (is_cell_ref(a) && is_cell_ref(b))
        || (is_col_ref(a) && is_col_ref(b))
        || (is_row_ref(a) && is_row_ref(b))
}

/// `B2` → (column 2, row 2), both 1-based.
pub fn parse_cell_ref(s: &str) -> Option<(usize, usize)> {
    if !is_cell_ref(s) {
        return None;
    }
    let letters = s.bytes().take_while(u8::is_ascii_uppercase).count();
    let row: usize = s[letters..].parse().ok()?;
    Some((col_number(&s[..letters]), row))
}

/// Excel's sheet size: columns up to XFD, rows up to 1,048,576 (§10.1).
pub const MAX_GRID_COL: usize = 16_384;
pub const MAX_GRID_ROW: usize = 1_048_576;

/// Why the cell, column or row reference `s` is outside Excel's sheet:
/// "past column XFD" or "past row 1,048,576"; `None` when it is inside (or
/// is no reference).
pub fn past_sheet(s: &str) -> Option<&'static str> {
    let letters = s.bytes().take_while(u8::is_ascii_uppercase).count();
    let (col, row) = s.split_at(letters);
    let past_col = (1..=3).contains(&letters) && col_number(col) > MAX_GRID_COL;
    let past_row = is_row_ref(row) && (row.len() > 7 || row.parse::<usize>().ok()? > MAX_GRID_ROW);
    if !(is_cell_ref(s) || is_col_ref(s) || is_row_ref(s)) {
        None
    } else if past_col {
        Some("past column XFD")
    } else if past_row {
        Some("past row 1,048,576")
    } else {
        None
    }
}

/// `A` → 1, `XFD` → 16,384.
fn col_number(letters: &str) -> usize {
    letters
        .bytes()
        .fold(0, |col, b| col * 26 + usize::from(b - b'A') + 1)
}

/// The cells of the grid range `a:b`: first and last column, first and last
/// row, 1-based. A whole column (`A:A`) runs from row 1 to `last.0`, the
/// grid's last declared row; a whole row (`1:1`) from column A to `last.1`,
/// its last declared column (§10.1).
/// An empty grid's whole columns and rows hold no cell: the last row or
/// column is then before the first.
pub fn range_bounds(a: &str, b: &str, last: (usize, usize)) -> Option<[usize; 4]> {
    let span = |x: usize, y: usize| (x.min(y), x.max(y));
    let ((c1, c2), (r1, r2)) = if is_col_ref(a) && is_col_ref(b) {
        (span(col_number(a), col_number(b)), (1, last.0))
    } else if is_row_ref(a) && is_row_ref(b) {
        ((1, last.1), span(a.parse().ok()?, b.parse().ok()?))
    } else {
        let ((c1, r1), (c2, r2)) = (parse_cell_ref(a)?, parse_cell_ref(b)?);
        (span(c1, c2), span(r1, r2))
    };
    Some([c1, c2, r1, r2])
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
    fn closest_finds_names_within_one_or_two_edits_ignoring_case() {
        let names: Vec<String> = [
            "price", "Prices", "pride", "rice", "x", "xy", "abc", "ΣIGMA",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(closest("prise", names.iter()), ["price", "pride", "Prices"]);
        assert_eq!(closest("xz", names.iter()), ["x", "xy"]);
        assert_eq!(closest("abd", names.iter()), ["abc"]);
        assert_eq!(closest("sigma", names.iter()), ["ΣIGMA"]);
        assert!(closest("zzzzzz", names.iter()).is_empty());
    }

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

/// A fast hasher for keys vinex makes itself from a file's structure (row,
/// column and node indices), as rustc's `FxHasher`. A file chooses how many
/// rows and columns it has, not the keys' bits, so the default hasher's
/// defence against chosen collisions isn't needed where this is used.
#[derive(Default, Clone, Copy)]
pub struct FastHasher(u64);

impl FastHasher {
    fn add(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

impl std::hash::Hasher for FastHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(word));
        }
    }
    fn write_u8(&mut self, n: u8) {
        self.add(u64::from(n));
    }
    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    fn write_isize(&mut self, n: isize) {
        self.add(n as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// A `HashMap` with [`FastHasher`].
pub type FastMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<FastHasher>>;
