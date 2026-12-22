//! Personal patch: where a session's tool calls named a file. A reply often names a file it made
//! by its name alone; when the session's folder holds no such file, the calls that read, wrote
//! or made it say where it lies.

use opencode_kit::model::{Message, Part};
use serde_json::Value;

use crate::App;

/// The newest calls read, the start of each one's output, and the paths gathered at most.
const CALLS: usize = 400;
const OUTPUT: usize = 16 * 1024;
const FOUND: usize = 32;

/// The absolute paths session `sid`'s tool calls named, in what they were given or what they
/// returned, that end with one of the relative paths `codes` name. `home` stands for a leading `~`.
pub(crate) fn named(app: &App, sid: &str, codes: &[String], home: &str) -> Vec<String> {
    let _paused = rune::tracked::Paused::new();
    let tails: Vec<String> = codes.iter().filter_map(|code| tail(code)).collect();
    let mut out = Vec::new();
    if tails.is_empty() {
        return out;
    }
    let Some(transcript) = rune::Tracked::untracked(&app.transcripts).get(sid) else { return out };
    let mut calls = 0;
    for message in transcript.messages.iter().rev() {
        let Message::Assistant(reply) = message else { continue };
        for part in reply.parts.iter() {
            let Part::Tool(tool) = part else { continue };
            calls += 1;
            let mut read = |text: &str| {
                for tail in &tails {
                    gather(text, tail, home, &mut out);
                }
            };
            strings(&tool.payload.input(), &mut read);
            if let Some(output) = tool.payload.output_prefix(&tool.status, OUTPUT) {
                read(output.as_ref());
            }
        }
        if calls >= CALLS || out.len() >= FOUND {
            break;
        }
    }
    out.truncate(FOUND);
    out
}

/// `/` and the relative path `code` names, without its line and a leading `./` or `../`; none for
/// a path that says where it lies.
fn tail(code: &str) -> Option<String> {
    let path = crate::files::code_paths::path_line_suffix(code.trim()).0.replace('\\', "/");
    let mut rest = path.as_str();
    while let Some(next) = rest.strip_prefix("./").or_else(|| rest.strip_prefix("../")) {
        rest = next;
    }
    (!rest.is_empty() && !rest.starts_with(['/', '~']) && !rest.contains(':')).then(|| format!("/{rest}"))
}

fn strings(value: &Value, read: &mut dyn FnMut(&str)) {
    match value {
        Value::String(text) => read(text),
        Value::Array(items) => items.iter().for_each(|item| strings(item, read)),
        Value::Object(fields) => fields.values().for_each(|field| strings(field, read)),
        _ => {}
    }
}

/// The paths in `text` that end with `tail`: the word around each place it stands, and, for a
/// path with spaces, what stands between the quotes or on the line around it.
fn gather(text: &str, tail: &str, home: &str, out: &mut Vec<String>) {
    for (at, _) in text.match_indices(tail) {
        let end = at + tail.len();
        // A longer name goes on here: `clip.mp4.part`, `clip.mp4-old`.
        let mut after = text[end..].chars();
        let goes_on = match after.next() {
            Some('.') => after.next().is_some_and(char::is_alphanumeric),
            Some(c) => c.is_alphanumeric() || matches!(c, '_' | '-' | '/'),
            None => false,
        };
        if goes_on {
            continue;
        }
        let quote = |c: char| matches!(c, '"' | '\'' | '`' | '\n' | '\r');
        let word = |c: char| quote(c) || c.is_whitespace() || matches!(c, '=' | '(' | '[' | '<' | '>' | ',' | ';' | '|');
        for start in [after_last(&text[..at], &word), after_last(&text[..at], &quote)] {
            let found = text[start..end].trim_start();
            let path = match found.strip_prefix("~/") {
                Some(rest) if !home.is_empty() => format!("{}/{rest}", home.trim_end_matches('/')),
                _ if found.starts_with('/') => found.to_owned(),
                _ => continue,
            };
            if !path.contains("/../") && !path.starts_with("//") && !out.contains(&path) {
                out.push(path);
            }
        }
    }
}

/// Where `text` goes on after the last character `ends` holds for.
fn after_last(text: &str, ends: &dyn Fn(char) -> bool) -> usize {
    text.char_indices().rev().find(|&(_, c)| ends(c)).map_or(0, |(i, c)| i + c.len_utf8())
}
