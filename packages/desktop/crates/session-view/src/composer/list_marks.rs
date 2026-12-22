//! Personal patch: list lines in the prompt draw indented, a `-` item with a bullet. The prompt's
//! text stays literal Markdown; only what is drawn changes.

use std::ops::Range;

/// A wide space leads every list line, a half-wide one stands for each column of its own indent.
const LEAD: char = '\u{2003}';
const STEP: char = '\u{2002}';

fn fence(line: &str) -> Option<(char, usize)> {
    let ch = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let width = line.chars().take_while(|&c| c == ch).count();
    (width >= 3).then_some((ch, width))
}

fn ordered(marker: &str) -> bool {
    marker.strip_suffix(['.', ')']).is_some_and(|d| (1..=9).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()))
}

/// What to draw in place of each list line's indent and marker.
pub(super) fn marks(text: &str) -> Vec<(Range<usize>, String)> {
    items(text).into_iter().map(|(_, range, drawn)| (range, drawn)).collect()
}

/// Where each list line's wrapped lines start: under its text, past the drawn marker and the
/// space after it. Indexed by the text's lines; a line that is no list item keeps the edge.
pub(super) fn wraps(text: &str, font: rune::TextStyle) -> Vec<rune::LineLayout> {
    let mut out = Vec::new();
    for (line, _, drawn) in items(text) {
        out.resize(line, rune::LineLayout::default());
        out.push(rune::LineLayout { first_line_x: 0.0, wrap_x: lead_width(&drawn, font), nowrap: false });
    }
    out
}

/// The width of a drawn marker and its space. Measured before a letter: a space that ends a text
/// measures as nothing. The few markers a prompt has are measured once per size.
fn lead_width(drawn: &str, font: rune::TextStyle) -> f32 {
    thread_local! {
        static WIDTHS: std::cell::RefCell<std::collections::HashMap<(String, u32), f32>> = Default::default();
    }
    WIDTHS.with_borrow_mut(|widths| {
        if widths.len() > 256 {
            widths.clear();
        }
        *widths.entry((drawn.to_owned(), font.size.to_bits())).or_insert_with(|| {
            let wide = |t: &str| rune::text::measure(t, &[], font, None).0;
            (wide(&format!("{drawn} x")) - wide("x")).max(0.0)
        })
    })
}

/// Each list line: its index among the text's lines, the range of its indent and marker, and
/// what is drawn there.
fn items(text: &str) -> Vec<(usize, Range<usize>, String)> {
    let mut out = Vec::new();
    let mut open: Option<(char, usize)> = None;
    let mut at = 0;
    for (index, line) in text.split('\n').enumerate() {
        let start = at;
        at += line.len() + 1;
        let item = line.trim_start_matches([' ', '\t']);
        if let Some((ch, width)) = open {
            let rest = item.trim_start_matches(ch);
            if item.len() - rest.len() >= width && rest.trim().is_empty() {
                open = None;
            }
            continue;
        }
        if let Some(f) = fence(item) {
            open = Some(f);
            continue;
        }
        let Some((marker, _)) = item.split_once([' ', '\t']) else { continue };
        let shown = match marker {
            "-" => "\u{2022}",
            m if ordered(m) => m,
            _ => continue,
        };
        let indent = &line[..line.len() - item.len()];
        let mut drawn = String::from(LEAD);
        for c in indent.chars() {
            for _ in 0..if c == '\t' { 4 } else { 1 } {
                drawn.push(STEP);
            }
        }
        drawn.push_str(shown);
        out.push((index, start..start + indent.len() + marker.len(), drawn));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::marks;

    #[test]
    fn dash_and_numbers_only() {
        let text = "- a\n  - b\n+ c\n* d\n1. e\ntext\n-x\n```\n- f\n```\n- g";
        let got = marks(text);
        let drawn: Vec<(&str, &str)> = got.iter().map(|(r, s)| (&text[r.clone()], s.as_str())).collect();
        assert_eq!(
            drawn,
            vec![("-", "\u{2003}\u{2022}"), ("  -", "\u{2003}\u{2002}\u{2002}\u{2022}"), ("1.", "\u{2003}1."), ("-", "\u{2003}\u{2022}")]
        );
        assert_eq!(got.last().unwrap().0.start, text.len() - 3);
        let lines: Vec<usize> = super::items(text).iter().map(|(line, ..)| *line).collect();
        assert_eq!(lines, vec![0, 1, 4, 10]);
    }
}
