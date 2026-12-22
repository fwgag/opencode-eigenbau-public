//! Personal patch: the first picture of a movie a reply names, for the tile it shows before its
//! Play is pressed.
//!
//! Upstream hands no such movie to this process's decoders before a press, and that holds here
//! too. The picture is taken where a web page's movie is decoded: in the browser engine's
//! sandboxed processes. A private tab nobody sees loads one fixed page from [`server`], which
//! serves it that one file under a random token; the page hands back a small JPEG with the
//! movie's size and length, and the tab closes. This process decodes only that JPEG, as it does
//! any picture a reply names.
//!
//! - A movie is asked for when its tile is drawn, and checked as a press on its Play checks it.
//! - At most [`MAX_TABS`] tabs are open for this at once; the rest wait their turn.
//! - A tab that takes longer than [`TIME_LIMIT`] is closed, and its tile stays dark.
//! - What a file gave is kept by its path, size and change time, so drawing a tile again asks
//!   for nothing.

mod server;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use browser_pane::{ContextKind, EngineStatus};
use opencode_kernel::Slot;
use rune::Tx;
use rustc_hash::FxHashMap;
use session_view::media::Poster;

use crate::App;
use server::{PosterServer, Shot};

pub(crate) static POSTERS: Slot<Posters> = Slot::new();

const MAX_TABS: usize = 2;
const TIME_LIMIT: Duration = Duration::from_secs(20);
/// How many files' pictures are kept.
const MAX_KEPT: usize = 64;
/// How many answers are remembered before the settled ones are dropped and asked again.
const MAX_KNOWN: usize = 1024;

/// A tile's question: the session, the path as the reply names it, the folder its gallery hints
/// at, and whether the gallery looks the name up in the project (`None` for a link).
type Ask = (String, String, Option<String>, Option<bool>);

#[derive(Clone, PartialEq)]
struct FileId {
    path: String,
    size: u64,
    modified: Option<SystemTime>,
}

enum Known {
    Waiting,
    Ready(Poster),
    Missing,
}

struct Job {
    file: FileId,
    asks: Vec<Ask>,
}

struct Running {
    id: u64,
    token: String,
    tab: u64,
    job: Job,
    since: Instant,
}

#[derive(Default)]
pub struct Posters {
    known: RefCell<FxHashMap<Ask, Known>>,
    kept: VecDeque<(FileId, Poster)>,
    queue: VecDeque<Job>,
    running: Vec<Running>,
    next: u64,
    rev: u64,
}

/// The first picture of the movie a tile shows, once there is one. Asks for it otherwise; the
/// view itself touches neither disk nor network.
pub(crate) fn poster(app: &App, session: &str, path: &str, folder: Option<&str>, lookup: Option<bool>) -> Option<Poster> {
    let posters = app.kernel.slots.untracked(&POSTERS);
    let ask: Ask = (session.to_owned(), path.to_owned(), folder.map(str::to_owned), lookup);
    match posters.known.borrow().get(&ask) {
        Some(Known::Ready(poster)) => return Some(poster.clone()),
        Some(Known::Waiting | Known::Missing) => return None,
        None => {}
    }
    posters.known.borrow_mut().insert(ask.clone(), Known::Waiting);
    app.later(Box::new(move |s: &mut App, tx: &mut Tx| begin(s, ask, tx)));
    None
}

/// Moves when a tile's picture arrives.
pub(crate) fn version(app: &App) -> u64 {
    app.kernel.slots.untracked(&POSTERS).rev
}

/// Whether `tab_id` is a tab a first picture is taken in, which no list of tabs shows.
pub fn is_poster_tab(app: &App, tab_id: u64) -> bool {
    app.kernel.slots.try_untracked(&POSTERS).is_some_and(|p| p.running.iter().any(|r| r.tab == tab_id))
}

/// The tabs at work. Nobody sees them, but the engine loads a page only for a tab it is told is shown.
pub fn active_tab_ids(app: &App) -> Vec<u64> {
    app.kernel.slots.try_untracked(&POSTERS).map_or_else(Vec::new, |p| p.running.iter().map(|r| r.tab).collect())
}

/// The engine closed a tab on its own: its movie gets no picture.
pub fn on_engine_tab_closed(app: &mut App, tab_id: u64) -> bool {
    if !is_poster_tab(app, tab_id) {
        return false;
    }
    let posters = app.kernel.slots.get_mut(&POSTERS);
    let Some(at) = posters.running.iter().position(|r| r.tab == tab_id) else { return false };
    let run = posters.running.swap_remove(at);
    revoke(&run.token);
    let mut known = posters.known.borrow_mut();
    for ask in run.job.asks {
        known.insert(ask, Known::Missing);
    }
    drop(known);
    app.later(Box::new(start));
    true
}

/// Closes every tab and revokes every token (the window closes).
pub fn close_all(app: &mut App) {
    let Some(posters) = app.kernel.slots.try_untracked(&POSTERS) else { return };
    if posters.running.is_empty() && posters.queue.is_empty() {
        return;
    }
    let posters = app.kernel.slots.get_mut(&POSTERS);
    posters.queue.clear();
    let running = std::mem::take(&mut posters.running);
    posters.known.borrow_mut().retain(|_, known| !matches!(known, Known::Waiting));
    for run in running {
        revoke(&run.token);
        close_tab(app, run.tab);
    }
}

fn revoke(token: &str) {
    if let Ok(server) = PosterServer::global() {
        server.revoke(token);
    }
}

/// Whether a picture can be taken at all: on the systems a reply's movie plays on, with a real
/// engine that runs or can start.
fn usable(app: &App) -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
        && !app.use_mock_browser()
        && !matches!(
            rune::Tracked::untracked(&app.workspace_panes.browser).host.status(),
            EngineStatus::Unsupported | EngineStatus::Failed(_)
        )
}

fn begin(app: &mut App, ask: Ask, tx: &mut Tx) {
    let source = if usable(app) { super::reply::poster_source(app, &ask.0, &ask.1, ask.2.as_deref(), ask.3) } else { None };
    let file = source.and_then(|path| {
        let meta = std::fs::metadata(&path).ok().filter(std::fs::Metadata::is_file)?;
        Some(FileId { path, size: meta.len(), modified: meta.modified().ok() })
    });
    let Some(file) = file else { return settle(app, vec![ask], None, tx) };
    let kept = {
        let posters = app.kernel.slots.get_mut(&POSTERS);
        posters.kept.iter().find(|(id, _)| *id == file).map(|(_, poster)| poster.clone())
    };
    if kept.is_some() {
        return settle(app, vec![ask], kept, tx);
    }
    let posters = app.kernel.slots.get_mut(&POSTERS);
    if let Some(job) = posters.queue.iter_mut().find(|job| job.file == file) {
        job.asks.push(ask);
        return;
    }
    if let Some(run) = posters.running.iter_mut().find(|run| run.job.file == file) {
        run.job.asks.push(ask);
        return;
    }
    posters.queue.push_back(Job { file, asks: vec![ask] });
    start(app, tx);
}

/// Opens tabs for the movies that wait, while there is room.
fn start(app: &mut App, tx: &mut Tx) {
    loop {
        let (job, id) = {
            let posters = app.kernel.slots.get_mut(&POSTERS);
            if posters.running.len() >= MAX_TABS {
                return;
            }
            let Some(job) = posters.queue.pop_front() else { return };
            posters.next += 1;
            (job, posters.next)
        };
        let deliver = app.deliverer();
        let done = Box::new(move |shot: Option<Shot>| {
            deliver(Box::new(move |s: &mut App, tx: &mut Tx| land(s, id, shot, tx)));
        });
        // The file as it was checked: the same size, and still a file.
        let registered = std::fs::File::open(&job.file.path)
            .map_err(|e| e.to_string())
            .and_then(|file| match file.metadata() {
                Ok(meta) if meta.is_file() && meta.len() == job.file.size => Ok(file),
                _ => Err("changed".to_owned()),
            })
            .and_then(|file| PosterServer::global()?.register(file, job.file.size, &job.file.path, done));
        let Ok((token, url)) = registered else {
            settle(app, job.asks, None, tx);
            continue;
        };
        let tab = open_tab(app, &url);
        let late = app.deliverer();
        drop(std::thread::Builder::new().name("reply-poster-limit".into()).spawn(move || {
            std::thread::sleep(TIME_LIMIT);
            late(Box::new(move |s: &mut App, tx: &mut Tx| land(s, id, None, tx)));
        }));
        app.kernel.slots.get_mut(&POSTERS).running.push(Running { id, token, tab, job, since: Instant::now() });
        app.sync_visible_browser_tabs();
    }
}

/// The page handed back `shot`, or ran out of time with `None`.
fn land(app: &mut App, id: u64, shot: Option<Shot>, tx: &mut Tx) {
    let run = {
        let posters = app.kernel.slots.get_mut(&POSTERS);
        let Some(at) = posters.running.iter().position(|run| run.id == id) else { return };
        posters.running.swap_remove(at)
    };
    revoke(&run.token);
    close_tab(app, run.tab);
    app.sync_visible_browser_tabs();
    let took = run.since.elapsed().as_millis();
    let poster = shot.and_then(|shot| {
        let (size, length, weight) = ((shot.width, shot.height), shot.length, shot.jpeg.len());
        let image = app.composer_ext.attach.store.image_cache().load(Arc::<[u8]>::from(shot.jpeg));
        image.wait().ok();
        let good = image.is_ready() && image.error().is_none();
        if good {
            eprintln!("poster: {}x{}, {length:.2} s, {} KB, {took} ms", size.0, size.1, weight / 1024);
        }
        good.then_some(Poster { image, size, length })
    });
    if poster.is_none() {
        eprintln!("poster: none after {took} ms");
        // An engine that was still starting gets another try when the tile is drawn again.
        let ready = matches!(rune::Tracked::untracked(&app.workspace_panes.browser).host.status(), EngineStatus::Ready);
        if !ready {
            let posters = app.kernel.slots.get_mut(&POSTERS);
            let mut known = posters.known.borrow_mut();
            for ask in &run.job.asks {
                known.remove(ask);
            }
            drop(known);
            return start(app, tx);
        }
    }
    if let Some(poster) = &poster {
        let posters = app.kernel.slots.get_mut(&POSTERS);
        posters.kept.push_back((run.job.file.clone(), poster.clone()));
        while posters.kept.len() > MAX_KEPT {
            posters.kept.pop_front();
        }
    }
    settle(app, run.job.asks, poster, tx);
    start(app, tx);
}

fn settle(app: &mut App, asks: Vec<Ask>, poster: Option<Poster>, tx: &mut Tx) {
    let posters = app.kernel.slots.get_mut(&POSTERS);
    let mut known = posters.known.borrow_mut();
    if known.len() > MAX_KNOWN {
        known.retain(|_, known| matches!(known, Known::Waiting));
    }
    for ask in asks {
        known.insert(ask, poster.clone().map_or(Known::Missing, Known::Ready));
    }
    drop(known);
    if poster.is_some() {
        posters.rev = posters.rev.wrapping_add(1);
        app.composer_ext.attach.store.posters_changed();
        tx.instant();
    }
}

fn open_tab(app: &mut App, url: &str) -> u64 {
    let focused = app
        .workspace_panes
        .browser
        .host
        .focused_tab_id()
        .filter(|&id| !crate::plugin_host::native::embeds::is_embed_tab(app, id));
    let tab = app.workspace_panes.browser.host.open_tab_with_context(url, Vec::new(), ContextKind::Private, false, true);
    if let Some(focused) = focused {
        app.workspace_panes.browser.host.focus_tab(focused);
    }
    tab
}

fn close_tab(app: &mut App, tab: u64) {
    if app.workspace_panes.browser.host.tab(tab).is_some() {
        app.workspace_panes.browser.host.close_tab(tab);
    }
}
