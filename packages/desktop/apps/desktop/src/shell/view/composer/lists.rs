use rune::TextEdit;

// The prompt stores literal Markdown, not Rune's rich-text list blocks.
pub(super) fn line_break(edit: &mut TextEdit) -> bool {
    let (caret, end) = edit.range();
    if caret != end || edit.has_extra_carets() {
        return false;
    }
    let Some(before) = edit.text.get(..caret) else { return false };
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = &before[start..];
    let item = line.trim_start_matches([' ', '\t']);
    let indent = &line[..line.len() - item.len()];
    let Some((marker, body)) = item.split_once([' ', '\t']) else { return false };
    let next = match marker {
        "-" | "+" | "*" => marker.to_owned(),
        _ => {
            let Some(number) = ordered_number(marker) else { return false };
            format!("{}{}", number + 1, &marker[marker.len() - 1..])
        }
    };
    if in_fence(&before[..start]) || fence_open(body.trim_start()).is_some() {
        return false;
    }
    if body.trim().is_empty() {
        let tail = edit.text[caret..].split('\n').next().unwrap_or_default();
        if !tail.trim().is_empty() {
            return false;
        }
        edit.anchor = start;
        edit.focus = caret + tail.len();
        edit.insert_user("");
    } else {
        edit.insert_user(&format!("\n{indent}{next} "));
    }
    true
}

/// Tab and Shift+Tab on list lines: every line the selection touches moves a level in or out,
/// and the numbers of the lists it leaves and joins count on without a gap. `None` leaves the
/// key alone (no list line, a code block); `Some(false)` took it and changed nothing (the top
/// level). One step to undo, which puts the caret back where it was.
pub(super) fn shift(edit: &mut TextEdit, out: bool) -> Option<bool> {
    if edit.has_extra_carets() {
        return None;
    }
    let plan = plan_shift(&edit.text, edit.anchor, edit.focus, out)?;
    if plan.edits.is_empty() {
        return Some(false);
    }
    edit.undo_group(|edit| {
        // From the last line up, so the ranges above stay valid; each replaces a line's indent,
        // and its number where that changes.
        for (range, lead) in plan.edits.iter().rev() {
            edit.anchor = range.start;
            edit.focus = range.end;
            edit.insert_user(lead);
        }
        edit.set_selection(plan.anchor, plan.focus);
    });
    Some(true)
}

struct Shift {
    /// Each changed line's indent (and number) and what replaces it, in the text's order.
    edits: Vec<(std::ops::Range<usize>, String)>,
    anchor: usize,
    focus: usize,
}

/// A list line as the prompt draws one: `-` or a number, then a space. `+` and `*` are not.
struct Item {
    at: usize,
    /// The indent's bytes and its columns (a tab is four, as the prompt draws it).
    indent: usize,
    width: usize,
    marker: usize,
    /// A numbered item's number and the sign after it.
    number: Option<(u32, char)>,
}

fn item_of(line: &str, at: usize) -> Option<Item> {
    let item = line.trim_start_matches([' ', '\t']);
    let indent = line.len() - item.len();
    let (marker, body) = item.split_once([' ', '\t'])?;
    let number = if marker == "-" { None } else { Some((ordered_number(marker)?, marker.chars().last()?)) };
    if fence_open(body.trim_start()).is_some() {
        return None;
    }
    let width = line[..indent].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
    Some(Item { at, indent, width, marker: marker.len(), number })
}

/// Which list each item belongs to: items of one kind on one level, under one item above.
fn lists(items: &[Item], widths: &[usize]) -> Vec<usize> {
    let mut open: Vec<(usize, bool, usize)> = Vec::new();
    let mut ids = Vec::with_capacity(items.len());
    let mut next = 0;
    for (item, &width) in items.iter().zip(widths) {
        let numbered = item.number.is_some();
        while open.last().is_some_and(|top| top.0 > width) {
            open.pop();
        }
        let top = open.last().copied();
        match top {
            Some((w, kind, id)) if w == width && kind == numbered => ids.push(id),
            _ => {
                if top.is_some_and(|top| top.0 == width) {
                    open.pop();
                }
                open.push((width, numbered, next));
                ids.push(next);
                next += 1;
            }
        }
    }
    ids
}

fn plan_shift(text: &str, anchor: usize, focus: usize, out: bool) -> Option<Shift> {
    let (lo, hi) = (anchor.min(focus), anchor.max(focus));
    let start = text.get(..lo)?.rfind('\n').map_or(0, |i| i + 1);
    // A selection that ends at a line's start does not touch that line.
    let last = if hi > lo && text.get(..hi)?.ends_with('\n') { hi - 1 } else { hi };
    text.get(last..)?;
    if in_fence(&text[..start]) {
        return None;
    }
    let mut lines = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        lines.push((at, line));
        at += line.len() + 1;
    }
    let first = lines.iter().rposition(|&(at, _)| at <= start)?;
    let until = lines.iter().rposition(|&(at, _)| at <= last)?;
    if lines[first..=until].iter().any(|&(at, line)| item_of(line, at).is_none()) {
        return None;
    }
    // The list around them: up and down to a blank line or a paragraph. Indented text between
    // items belongs to the item above it.
    let part = |&(at, line): &(usize, &str)| {
        item_of(line, at).is_some() || (!line.trim().is_empty() && line.starts_with([' ', '\t']) && fence_open(line.trim_start()).is_none())
    };
    let top = first - lines[..first].iter().rev().take_while(|l| part(l)).count();
    let end = until + 1 + lines[until + 1..].iter().take_while(|l| part(l)).count();
    let mut items = Vec::new();
    let mut moved = Vec::new();
    for (index, &(at, line)) in lines.iter().enumerate().take(end).skip(top) {
        if let Some(item) = item_of(line, at) {
            items.push(item);
            moved.push((first..=until).contains(&index));
        }
    }
    let lead = moved.iter().position(|&m| m)?;
    let width = items[lead].width;
    let mut above = items[..lead].iter().rev();
    let by = if out {
        match above.find(|item| item.width < width) {
            Some(parent) => width - parent.width,
            None => width.min(2),
        }
    } else {
        // Under a number the text starts past its marker: `10. ` takes four columns, not two.
        match above.find(|item| item.width <= width) {
            Some(item) if item.width == width && item.number.is_some() => item.marker + 1,
            _ => 2,
        }
    };
    let widths: Vec<usize> = items
        .iter()
        .zip(&moved)
        .map(|(item, &m)| match (m, out) {
            (false, _) => item.width,
            (true, true) => item.width.saturating_sub(by),
            (true, false) => item.width + by,
        })
        .collect();
    if items.iter().zip(&widths).all(|(item, &w)| item.width == w) {
        return Some(Shift { edits: Vec::new(), anchor, focus });
    }
    // The numbers. Every list a moved item left or joined counts on from its start: where the
    // list it came from started, or at 1 where a moved item now leads.
    let old: Vec<usize> = lists(&items, &items.iter().map(|item| item.width).collect::<Vec<_>>());
    let new = lists(&items, &widths);
    let count = items.len();
    let mut starts: Vec<Option<u32>> = vec![None; count];
    let mut left = vec![false; count];
    let mut touched = vec![false; count];
    let mut signs: Vec<Option<char>> = vec![None; count];
    for (i, item) in items.iter().enumerate() {
        if let Some((number, sign)) = item.number {
            starts[old[i]].get_or_insert(number);
            if !moved[i] {
                signs[new[i]].get_or_insert(sign);
            }
        }
        left[old[i]] |= moved[i];
    }
    for i in 0..count {
        touched[new[i]] |= moved[i] || left[old[i]];
    }
    let mut counted: Vec<Option<u32>> = vec![None; count];
    let mut edits = Vec::new();
    let (mut new_anchor, mut new_focus) = (anchor as isize, focus as isize);
    for (i, item) in items.iter().enumerate() {
        let indent = match (moved[i], out) {
            (false, _) => None,
            (true, true) => Some(" ".repeat(widths[i])),
            (true, false) => Some(format!("{}{}", &text[item.at..item.at + item.indent], " ".repeat(by))),
        };
        let marker = item.number.filter(|_| touched[new[i]]).and_then(|(number, sign)| {
            let value = match counted[new[i]] {
                Some(before) => before.saturating_add(1),
                None if moved[i] => 1,
                None => starts[old[i]].unwrap_or(number),
            };
            counted[new[i]] = Some(value);
            let sign = if moved[i] { signs[new[i]].unwrap_or(sign) } else { sign };
            (value != number || sign != item.number?.1).then(|| format!("{value}{sign}"))
        });
        if indent.is_none() && marker.is_none() {
            continue;
        }
        // Replace as little as changes: the indent alone, or the number alone, or both.
        let from = if indent.is_some() { item.at } else { item.at + item.indent };
        let to = if marker.is_some() { item.at + item.indent + item.marker } else { item.at + item.indent };
        let lead = format!("{}{}", indent.as_deref().unwrap_or(""), marker.as_deref().unwrap_or(""));
        let grown = lead.len() as isize - (to - from) as isize;
        // The indent as it is after the change, up to which a caret inside it may stay.
        let keep = indent.as_ref().map_or(0, String::len);
        for (pos, moved_to) in [(anchor, &mut new_anchor), (focus, &mut new_focus)] {
            if pos >= to {
                *moved_to += grown;
            } else if pos >= from {
                // Inside the indent it stays, or ends up where a shorter indent ends; before a
                // number it stays before it, and inside one it goes behind the new one.
                let inside = pos - from;
                let mark = if indent.is_some() { item.indent } else { 0 };
                let lands = match inside.cmp(&mark) {
                    std::cmp::Ordering::Less => inside.min(keep),
                    std::cmp::Ordering::Equal => keep,
                    std::cmp::Ordering::Greater => lead.len(),
                };
                *moved_to += lands as isize - inside as isize;
            }
        }
        edits.push((from..to, lead));
    }
    Some(Shift { edits, anchor: new_anchor as usize, focus: new_focus as usize })
}

fn ordered_number(marker: &str) -> Option<u32> {
    let digits = marker.strip_suffix(['.', ')'])?;
    if !(1..=9).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn in_fence(prefix: &str) -> bool {
    let mut fence = None;
    for line in prefix.lines() {
        let line = line.trim_start();
        if let Some((ch, width)) = fence {
            let rest = line.trim_start_matches(ch);
            if line.len() - rest.len() >= width && rest.trim().is_empty() {
                fence = None;
            }
        } else {
            fence = fence_open(line).or_else(|| {
                // A fence can start directly after a list marker.
                let (marker, body) = line.split_once([' ', '\t'])?;
                if !matches!(marker, "-" | "+" | "*") {
                    ordered_number(marker)?;
                }
                fence_open(body.trim_start())
            });
        }
    }
    fence.is_some()
}

fn fence_open(line: &str) -> Option<(char, usize)> {
    let ch @ ('`' | '~') = line.chars().next()? else { return None };
    let rest = line.trim_start_matches(ch);
    let width = line.len() - rest.len();
    (width >= 3 && (ch != '`' || !rest.contains('`'))).then_some((ch, width))
}

#[cfg(test)]
mod tests {
    use super::plan_shift;

    /// `text` with `|` at the caret (or at both ends of the selection), after Tab or Shift+Tab.
    fn run(marked: &str, out: bool) -> Option<String> {
        let first = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 2);
        let second = marked[first + 1..].find('|').map_or(first, |i| first + i);
        let plan = plan_shift(&text, first, second, out)?;
        let mut got = text.clone();
        for (range, indent) in plan.edits.iter().rev() {
            got.replace_range(range.clone(), indent);
        }
        let (a, b) = (plan.anchor.min(plan.focus), plan.anchor.max(plan.focus));
        if a != b {
            got.insert(b, '|');
        }
        got.insert(a, '|');
        Some(got)
    }

    #[test]
    fn tab_moves_in() {
        assert_eq!(run("- a\n- b|", false).as_deref(), Some("- a\n  - b|"));
        assert_eq!(run("- a\n- |", false).as_deref(), Some("- a\n  - |"));
        assert_eq!(run("- a\n  - b|c", false).as_deref(), Some("- a\n    - b|c"));
        assert_eq!(run("|- a", false).as_deref(), Some("  |- a"));
    }

    #[test]
    fn numbers_take_their_marker_width() {
        assert_eq!(run("1. a\n2. b|", false).as_deref(), Some("1. a\n   1. b|"));
        assert_eq!(run("10. a\n- b|", false).as_deref(), Some("10. a\n    - b|"));
        assert_eq!(run("1. a\n   - b|", true).as_deref(), Some("1. a\n- b|"));
    }

    #[test]
    fn shift_tab_moves_out_and_stops_at_the_top() {
        assert_eq!(run("- a\n  - b|", true).as_deref(), Some("- a\n- b|"));
        assert_eq!(run("    - b|", true).as_deref(), Some("  - b|"));
        assert_eq!(run(" |  - b", true).as_deref(), Some(" |- b"));
        let top = run("- a|", true);
        assert_eq!(top.as_deref(), Some("- a|"));
        assert!(super::plan_shift("- a", 3, 3, true).unwrap().edits.is_empty());
    }

    #[test]
    fn a_selection_moves_every_line_and_keeps_its_text() {
        assert_eq!(run("- a\n- |b\n- c|\n- d", false).as_deref(), Some("- a\n  - |b\n  - c|\n- d"));
        assert_eq!(run("- a\n  - |b\n    - c|", true).as_deref(), Some("- a\n- |b\n  - c|"));
        assert_eq!(run("- a\n|- b\n|- c", false).as_deref(), Some("- a\n  |- b\n|- c"));
    }

    #[test]
    fn numbers_count_on_where_an_item_left_or_joined() {
        assert_eq!(run("1. a\n2. b\n3. c|\n4. d", false).as_deref(), Some("1. a\n2. b\n   1. c|\n3. d"));
        assert_eq!(run("10. a\n11. elf|", false).as_deref(), Some("10. a\n    1. elf|"));
        assert_eq!(run("1. a\n   1. b|\n   2. c\n2. d", true).as_deref(), Some("1. a\n2. b|\n   1. c\n3. d"));
        assert_eq!(run("1. a\n   1. x\n2. b|\n3. c", false).as_deref(), Some("1. a\n   1. x\n   2. b|\n2. c"));
        assert_eq!(run("1. a\n   1. x\n   2. y|\n2. b", true).as_deref(), Some("1. a\n   1. x\n2. y|\n3. b"));
    }

    #[test]
    fn a_start_a_sign_and_other_lists_stay() {
        // A list that starts past 1 keeps its start; the moved item leads its new list at 1.
        assert_eq!(run("5. a\n6. b|\n7. c", false).as_deref(), Some("5. a\n   1. b|\n6. c"));
        // The sign of the list it joins.
        assert_eq!(run("1) a\n   1) x\n2. b|", false).as_deref(), Some("1) a\n   1) x\n   2) b|"));
        // A list no item left or joined keeps its numbers, gaps and all.
        assert_eq!(run("1. a\n   2. x\n   5. y\n2. b\n3. c|", false).as_deref(), Some("1. a\n   2. x\n   5. y\n2. b\n   1. c|"));
        // Dashes stay dashes, and text under an item does not end its list.
        assert_eq!(run("1. a\n   more\n2. b\n- c|\n3. d", false).as_deref(), Some("1. a\n   more\n2. b\n   - c|\n3. d"));
        // The caret inside a number that changes lands behind the new one.
        assert_eq!(run("1. a\n2. b\n3|. c", false).as_deref(), Some("1. a\n2. b\n   1.| c"));
        assert_eq!(run("1. a\n|2. b\n3. c|", false).as_deref(), Some("1. a\n   |1. b\n   2. c|"));
        // Two items that move together count on from each other.
        assert_eq!(run("1. a\n   1. |x\n   2. y|\n   3. z\n2. b", true).as_deref(), Some("1. a\n2. |x\n3. y|\n   1. z\n4. b"));
    }

    #[test]
    fn other_lines_keep_tab() {
        for text in ["text|", "+ a|", "* a|", "-a|", "```\n- a|\n```", "- a\ntext|", "- |a\ntext|", "- ```|"] {
            assert_eq!(run(text, false), None, "{text}");
            assert_eq!(run(text, true), None, "{text}");
        }
    }
}
