//! Personal patch: keep pasted screenshots linked to their mentions across draft reloads
//! and plain-text clipboard round trips.

use opencode_kit::{model::Attachment, prompt::inline_attachment_key};
use rune::{Mark, MarkRange, TextEdit};

use super::AttachQueue;

fn screenshot(file: &Attachment) -> bool {
    file.mime.starts_with("image/")
        && file.name.strip_prefix("pasted-image-").and_then(|s| s.split_once('.'))
            .is_some_and(|(n, ext)| n.parse::<u32>().is_ok() && !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn copies(queue: &AttachQueue, name: &str) -> usize {
    queue.files.iter().filter(|f| f.name == name).count()
        + queue.paths.iter().filter(|p| p.name == name).count()
}

/// A reloaded blob has a new allocation. Only repair an orphaned byte key whose label and
/// byte count match. The caller passes the queue before insertion or after removal.
pub(crate) fn reconnect(edit: &mut TextEdit, file: &Attachment, queue: &AttachQueue) {
    if file.media.is_some() || !screenshot(file) || copies(queue, &file.name) != 0 {
        return;
    }
    let target = format!("attachment:{}", inline_attachment_key(file));
    let mut marks = edit.marks().to_vec();
    let mut changed = false;
    for mark in &mut marks {
        let Mark::Pill(id) = &mut mark.mark else { continue };
        let Some(key) = id.strip_prefix("attachment:") else { continue };
        if *id != target && key.starts_with("bytes:")
            && edit.text.get(mark.start..mark.end).and_then(|s| s.strip_prefix('@')) == Some(file.name.as_str())
            && key.rsplit(':').next().and_then(|n| n.parse::<usize>().ok()) == Some(file.bytes.len())
            && !queue.files.iter().any(|f| inline_attachment_key(f) == key)
        {
            id.clone_from(&target);
            changed = true;
        }
    }
    if changed {
        edit.set_marks(marks);
    }
}

/// Only inspect the pasted range. Never scan ordinary typed text for filenames to delete.
pub(crate) fn pasted_text(edit: &mut TextEdit, queue: &AttachQueue) {
    let Some(change) = edit.last_edit() else { return };
    let start = change.at as usize;
    let Some(text) = edit.text.get(start..start.saturating_add(change.inserted as usize)) else { return };
    if !text.contains("@pasted-image-") {
        return;
    }
    let mut marks = None;
    for file in queue.files.iter().filter(|f| screenshot(f) && copies(queue, &f.name) == 1) {
        let label = format!("@{}", file.name);
        for (offset, _) in text.match_indices(&label) {
            let a = start + offset;
            let b = a + label.len();
            if edit.text[..a].chars().next_back().is_some_and(|c| !c.is_whitespace())
                || edit.text[b..].chars().next().is_some_and(|c| !c.is_whitespace())
                || edit.pills().any(|(r, _)| r.start < b && a < r.end)
            {
                continue;
            }
            let id = format!("attachment:{}", inline_attachment_key(file));
            marks.get_or_insert_with(|| edit.marks().to_vec()).push(MarkRange::new(a..b, Mark::Pill(id)));
        }
    }
    if let Some(marks) = marks {
        edit.set_marks(marks);
    }
}
