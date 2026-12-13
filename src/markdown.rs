//! Finding the `vinex` blocks of a Markdown document (SPEC §14.5) with a
//! CommonMark parser, and mapping their content back to the file's bytes.

/// A fenced code block whose info string's first word is `vinex`.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The rest of the info string, trimmed: `""`, `"isolated"`, `"skip"`, …
    /// Untrimmed when the fence line has a lone CR (which it keeps).
    pub attr: String,
    /// 0-based line of the opening fence.
    pub fence: usize,
    /// Content lines, in order.
    pub lines: Vec<Line>,
    /// Every content line is the rest of its own file line from its column,
    /// on the lines right after the fence, so writes can be mapped back.
    /// Not so when CommonMark expands a partial tab into spaces.
    pub exact: bool,
    /// Inside a list item or a blockquote, not at the top level.
    pub nested: bool,
    /// Whether a closing fence ends the block; an unclosed one runs to the
    /// end of the document (or of its container).
    pub closed: bool,
}

/// One content line: its 0-based file line, the byte column its text starts
/// at, and the text (CommonMark's content of that line).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub no: usize,
    pub col: usize,
    pub text: String,
}

/// The `vinex` blocks of `src`, whose lines are `lines` (without endings)
/// ending with `endings`, as `files::from_text` split them. A leading byte
/// order mark is skipped (§14.5), as `from_text` skips it from `lines`.
pub fn blocks(src: &str, lines: &[String], endings: &[&str]) -> Vec<Block> {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
    // CommonMark renderers skip the mark; pulldown-cmark reads it as text,
    // which turns a fence on the first line into a paragraph.
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut starts = Vec::with_capacity(lines.len());
    let mut at = 0;
    for (l, e) in lines.iter().zip(endings) {
        starts.push(at);
        at += l.len() + e.len();
    }
    let line_of = |off: usize| starts.partition_point(|&s| s <= off).saturating_sub(1);
    // A CRLF line's text ends before its `\r`; an empty one starts there.
    let finish = |(start, text): (usize, String)| {
        let no = line_of(start);
        Line {
            no,
            col: (start - starts[no]).min(lines[no].len()),
            text,
        }
    };
    let mut out = Vec::new();
    // The block being read, and the content line being built: its start
    // offset and text.
    let mut open: Option<Block> = None;
    let mut cur: Option<(usize, String)> = None;
    // Open tags around the current event: a fence is at the top level when
    // there are none.
    let mut depth = 0usize;
    for (event, range) in Parser::new(src).into_offset_iter() {
        let outer = depth;
        match &event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                // A lone CR doesn't end the fence line, and the parser drops
                // it from the info string: keep it in the attribute so a
                // `vinex` fence written that way is an error, not lost.
                let raw = src[range.start..].split('\n').next().unwrap_or("");
                // A CR before the line's LF is its CRLF ending, not a lone CR.
                let ended = src[range.start + raw.len()..].starts_with('\n');
                let raw = match raw.strip_suffix('\r') {
                    Some(r) if ended => r,
                    _ => raw,
                };
                let raw = raw.trim_start_matches(['`', '~']);
                let cr = raw.contains('\r')
                    && raw
                        .split('\r')
                        .next()
                        .and_then(|h| h.split_whitespace().next())
                        == Some("vinex");
                let mut words = info.splitn(2, char::is_whitespace);
                let first = words.next().unwrap_or("");
                // `vinex` in another case, with an invisible or reordering
                // character in it, or a look-alike of it looks like a vinex fence: it is one, with a
                // bad attribute (its whole info string), never prose (§4.2,
                // §14.5).
                // So is `vinex` joined to an attribute by punctuation
                // (`vinex,isolated`) or braced (`{vinex}`): a typo.
                let head = first
                    .trim_start_matches(['{', '.'])
                    .split(|c: char| c.is_ascii_punctuation())
                    .next()
                    .unwrap_or("");
                let disguised =
                    first != "vinex" && (looks_like_vinex(first) || looks_like_vinex(head));
                if cr || first == "vinex" || disguised {
                    let attr = if cr {
                        raw.trim_start()["vinex".len()..].to_string()
                    } else if disguised {
                        info.trim().to_string()
                    } else {
                        words.next().unwrap_or("").trim().to_string()
                    };
                    open = Some(Block {
                        attr,
                        fence: line_of(range.start),
                        lines: Vec::new(),
                        exact: true,
                        nested: outer > 0,
                        closed: true,
                    });
                }
            }
            Event::Text(text) => {
                let Some(block) = open.as_mut() else { continue };
                let mut off = range.start;
                for piece in text.split_inclusive('\n') {
                    let (_, buf) = cur.get_or_insert_with(|| (off, String::new()));
                    buf.push_str(piece.strip_suffix('\n').unwrap_or(piece));
                    if piece.ends_with('\n') {
                        block.lines.extend(cur.take().map(finish));
                    }
                    off += piece.len();
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(mut block) = open.take() {
                    block.lines.extend(cur.take().map(finish));
                    // A closing fence is the block's last line, after the
                    // fence and the content.
                    let last = line_of(range.end.saturating_sub(1).max(range.start));
                    block.closed =
                        last != block.fence && block.lines.last().map(|l| l.no) != Some(last);
                    // Blank lines are never written, so they needn't match.
                    block.exact = block.lines.iter().enumerate().all(|(i, l)| {
                        let file = lines[l.no].get(l.col..);
                        l.no == block.fence + 1 + i
                            && (file == Some(l.text.as_str())
                                || (l.text.trim().is_empty()
                                    && file.is_some_and(|f| f.trim().is_empty())))
                    });
                    out.push(block);
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether an info string's first word reads as `vinex`: in another
/// case, with invisible or reordering characters or marks in it, or as a
/// look-alike (UTS #39 skeleton after NFKC: `vіnex` with a Cyrillic `і`,
/// `ｖｉｎｅｘ`, `vınex`).
fn looks_like_vinex(word: &str) -> bool {
    use unicode_normalization::char::canonical_combining_class;
    use unicode_normalization::UnicodeNormalization;
    // A long word can't be one: no work for it.
    if word.chars().nth(64).is_some() {
        return false;
    }
    let bare: String = word
        .chars()
        .filter(|&c| crate::text::class(c).is_none())
        .nfkc()
        .nfd()
        .filter(|&c| canonical_combining_class(c) == 0)
        .collect();
    let skeleton = |s: &str| unicode_security::skeleton(s).collect::<String>();
    let lower = bare.to_lowercase();
    lower == "vinex"
        || skeleton(&lower) == skeleton("vinex")
        || skeleton(&bare.to_uppercase()) == skeleton("VINEX")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(src: &str) -> Vec<Block> {
        let f = crate::files::from_text(std::path::Path::new("d.md"), src, false);
        blocks(src, &f.lines, &f.endings)
    }

    fn line(no: usize, col: usize, text: &str) -> Line {
        Line {
            no,
            col,
            text: text.into(),
        }
    }

    #[test]
    fn a_fenced_vinex_block_and_its_content_lines() {
        let b = of("Prose.\n\n```vinex\nx = 1\n  y\n```\n");
        assert_eq!(
            b,
            vec![Block {
                attr: String::new(),
                fence: 2,
                lines: vec![line(3, 0, "x = 1"), line(4, 0, "  y")],
                exact: true,
                nested: false,
                closed: true,
            }]
        );
    }

    #[test]
    fn an_unclosed_fence_runs_to_the_end_of_the_document() {
        let b = of("```vinex\nx = 1\ny = 2");
        assert_eq!(b[0].lines, vec![line(1, 0, "x = 1"), line(2, 0, "y = 2")]);
    }

    #[test]
    fn an_indented_fence_strips_up_to_its_indentation_from_each_line() {
        let b = of("  ```vinex\n  x = 1\n y = 2\n    z = 3\n  ```\n");
        assert_eq!(
            b[0].lines,
            vec![
                line(1, 2, "x = 1"),
                line(2, 1, "y = 2"),
                line(3, 2, "  z = 3")
            ]
        );
    }

    #[test]
    fn crlf_content_lines_leave_out_the_carriage_return() {
        let b = of("```vinex\r\nx = 1\r\n\r\ny = 2\r\n```\r\n");
        assert_eq!(
            b[0].lines,
            vec![line(1, 0, "x = 1"), line(2, 0, ""), line(3, 0, "y = 2")]
        );
    }

    #[test]
    fn a_partial_tab_cannot_be_mapped_back() {
        // Under a fence indented by 2, a leading tab becomes 2 spaces.
        let b = of("  ```vinex\n\tx = 1\n  ```\n");
        assert_eq!(b[0].lines[0].text, "  x = 1");
        assert!(!b[0].exact);
        // Under an unindented fence the tab is kept as it is.
        let b = of("```vinex\n\tx = 1\n```\n");
        assert_eq!(b[0].lines, vec![line(1, 0, "\tx = 1")]);
        assert!(b[0].exact);
    }

    #[test]
    fn fences_in_list_items_and_blockquotes_are_nested() {
        let b = of("- item\n\n  ```vinex\n  x = 1\n  ```\n\n> ```vinex\n> y\n> ```\n");
        assert_eq!(b.len(), 2);
        assert!(b.iter().all(|b| b.nested), "{b:?}");
        assert!(!of("```vinex\nx\n```\n")[0].nested);
    }

    #[test]
    fn a_block_knows_whether_it_was_closed() {
        for (src, closed) in [
            ("```vinex\nx\n```\n", true),
            ("```vinex\n```", true),
            ("````vinex\nx\n```\n", false),
            ("```vinex\nx\n", false),
            ("```vinex\nx\n\n", false),
            ("```vinex\n", false),
            ("```vinex", false),
        ] {
            assert_eq!(of(src)[0].closed, closed, "{src:?}");
        }
    }

    #[test]
    fn only_fences_whose_first_word_is_vinex_are_blocks() {
        for src in [
            "````markdown\n```vinex\nx = 1\n```\n````\n",
            "<div>\n```vinex\nx = 1\n```\n</div>\n",
            "    ```vinex\n    x = 1\n    ```\n",
            "\t```vinex\nx = 1\n```\n",
            "Inline ```vinex``` code.\n",
            "```vinexx\nx = 1\n```\n",
            "```python\nx = 1\n```\n",
        ] {
            assert_eq!(of(src), vec![], "{src:?}");
        }
        let b = of("~~~vinex\tisolated\nx\n~~~\n");
        assert_eq!(b[0].attr, "isolated");
    }

    #[test]
    fn a_leading_byte_order_mark_is_skipped() {
        // Fuzz finding: with the mark read as text, the first fence was a
        // paragraph and `<!f` an HTML block, which calc's `# => !x` (its `>`)
        // then closed, so a later fence became a block.
        let plain = "```vinex\nx = 1\n<!f\ny\n";
        let bom = format!("\u{feff}{plain}");
        let f = crate::files::from_text(std::path::Path::new("d.md"), &bom, false);
        assert_eq!(blocks(&bom, &f.lines, &f.endings), of(plain));
        assert_eq!(of(plain)[0].lines.len(), 3);
    }

    #[test]
    fn a_tab_on_a_blank_line_leaves_the_block_writable() {
        // vinex never writes into a blank line, so it needn't map back.
        let b = of("  ```vinex\n  x = 1 + 1\n\t\n  ```\n");
        assert!(b[0].exact, "{b:?}");
    }
}
