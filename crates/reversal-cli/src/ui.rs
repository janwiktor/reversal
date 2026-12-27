// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Local web UI: one page and a JSON API, served by a small HTTP server on 127.0.0.1, or by
//! an [`Engine`] that an app holds in its own process and passes its web view's requests to.
//! Requests from other sites are refused, see [`request_allowed`], and the page runs under a
//! content security policy that allows only its own files, see [`CONTENT_SECURITY_POLICY`].
//!
//! GET  /, /app.js, /style.css             the page
//! GET  /api/version                        version and the commit it was built from
//! GET  /api/license                        the license text
//! GET  /api/notices                        names of the notices an app carries for what's
//!                                          built into it, where it has them to show
//! GET  /api/notice?name=NAME               one of them, as text
//! GET  /api/files                          raw files, unfinished saves and any migration
//!                                          required before editing or saving
//! GET  /api/thumb?file=NAME                a small JPEG of the frame: its positive where one
//!                                          is at hand (the frame is open, or has a DNG),
//!                                          otherwise the preview its camera embedded, which
//!                                          shows the negative. 503 while a save is decoding
//! GET  /api/load?file=NAME                 decode (cached), auto and saved settings, warning,
//!                                          and the film type the frame reads as
//! POST /api/estimate {file, hints, straighten, film}   re-run the analysis with manual choices,
//!                                          converting as `film` unless the hints choose
//! POST /api/holder   {file, base_rgb, straighten}   where the analysis ignores the film holder
//! POST /api/preview  {file, settings, full, negative}   JPEG of the positive, or of the
//!                                          negative itself; `full` ignores the crop.
//!                                          Header X-Clipped: share of pixels the DNG can't hold
//! POST /api/detail   {file, settings, full, negative, part, pixels}   JPEG of a part of the
//!                                          frame from its full scan, `pixels` across its long
//!                                          side, for zooming in
//! POST /api/settings {file, settings, adjust_only, writer, sequence, measure_as}
//!                                          remember a frame's settings (its sidecar)
//! POST /api/adjust/copy {adjust, color, files}  give those frames the tone of `adjust`, and
//!                                          its color too if `color`; their crop, straightening
//!                                          and turns stay, and no scan is decoded
//! POST /api/export   {files}               save DNGs in the background, each with its own settings
//! GET  /api/export/status                  progress, including how many frames are still queued
//! POST /api/positives {files}              where the DNGs of those frames are, for the ones
//!                                          that have one
//! POST /api/export/cancel {later, id}      frames not started yet don't start; with `later`
//!                                          they stay listed, to be offered again. With an
//!                                          `id`, only if that's the work underway. If it never
//!                                          started, it won't
//! POST /api/export/forget                  stop offering the frames a save was cut short before
//! POST /api/roll     {files, id}           read each frame's film base, changing nothing; runs
//!                                          like an export, with the same progress. An `id`
//!                                          starts at most once, here and below. Set `migrating`
//!                                          on read, apply and reset during a roll update
//! GET  /api/roll/readings?id=              what that read
//! POST /api/roll/vote {readings, voters}   each frame's share of the roll's base, from the
//!                                          readings that vote, and which readings stray from it
//! POST /api/roll/apply {readings, voters, id}  give each reading's frame its share; nothing is
//!                                          written unless all of them can be read
//! POST /api/roll/reset {id}                restore local readings throughout the open roll

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use reversal_core::decode::{self, NoPreview};
use reversal_core::dng;
use reversal_core::image::{NRect, Rgb32, Scan16};
use reversal_core::invert::{self, Adjust, Hints, Settings};
use reversal_core::render;
use serde::Deserialize;
use serde_json::json;
use tiny_http::{Header, Server};

use crate::batch::{lock, Batch, Done};
use crate::folder::migration::{MatchSettings, Migration};
use crate::folder::{listing_error, saved_settings, Folder, SettingsWarning};
use crate::folder::{BaseSource, RollReading};

const INDEX_HTML: &str = include_str!("../ui/index.html");
const APP_JS: &str = include_str!("../ui/app.js");
const STYLE_CSS: &str = include_str!("../ui/style.css");
const LICENSE_TEXT: &str = include_str!("../../../LICENSE");

/// What the page may load and connect to: its own script and stylesheet, previews as blobs,
/// icons as data URLs, and the API. Nothing inline, so a file name or message that reached the
/// page as markup couldn't run as code, and no site may put the page in a frame.
const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
    img-src 'self' blob: data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; \
    form-action 'none'";

/// The page's origin when an app serves it to its own web view, without a server. The app
/// registers this scheme there and passes each request to [`Engine::respond`].
pub const APP_ORIGIN: &str = "reversal://app";

/// Bodies are settings and lists of file names. Anything larger isn't from the page.
const MAX_BODY_BYTES: usize = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Other,
}

/// A request from the page, whether it came over HTTP or from an app's own web view.
pub struct Request {
    pub method: Method,
    /// The path and query.
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    fn new(content_type: &str, body: Vec<u8>) -> Self {
        Response {
            status: 200,
            headers: vec![("Content-Type", content_type.to_string())],
            body,
        }
    }

    fn with_header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.to_string()));
        self
    }
}

type Handled = Result<Response, (u16, String)>;

/// How the page is served, which decides where its requests have to come from.
#[derive(Clone, Copy)]
enum Served {
    Http {
        port: u16,
    },
    /// By an app, to its own web view, as [`APP_ORIGIN`].
    App,
}

struct Loaded {
    /// Downsampled scan: used for previews and (re-)estimation.
    small: Rgb32,
    auto: Settings,
}

impl Loaded {
    fn bytes(&self) -> usize {
        std::mem::size_of_val(self.small.data.as_slice())
    }
}

/// What the frames kept ready to show may take together. A 61-megapixel frame keeps 46 MB.
fn cache_budget() -> usize {
    if cfg!(target_os = "ios") {
        128 << 20
    } else {
        512 << 20
    }
}

/// One engine serves one open folder. Refreshing its frame list must never
/// lock an editor that has already opened, even if a match is halfway through writing.
enum Opening {
    Unchecked,
    Pending(Migration),
    Ready,
}

impl Opening {
    fn pending(&self) -> Option<&Migration> {
        match self {
            Self::Pending(step) => Some(step),
            _ => None,
        }
    }
}

struct State {
    served: Served,
    /// A folder of license and copyright notices for what an app has built in, to show in About.
    notices: Option<PathBuf>,
    folder: Arc<Folder>,
    /// Last successful write from each recent page, including its final keepalive request.
    writes: Vec<([u32; 2], u64)>,
    cache: HashMap<String, Loaded>,
    /// The full scan of the frame on screen, for looking at it closely. A frame keeps it from
    /// being opened, and one that was kept ready to show decodes it again when it's first asked
    /// for. One at a time: a 24-megapixel scan takes 144 MB.
    detail: Option<(String, Scan16)>,
    /// When the system was last short of memory. A full scan isn't decoded again right after.
    trimmed: Option<Instant>,
    /// The frame last asked for: the one on screen.
    shown: Option<String>,
    /// Thumbnails made of open frames, kept when the frames themselves are let go: a JPEG
    /// and the [`fingerprint`] of the settings it shows. About 10 KB a frame.
    thumbs: HashMap<String, (u64, Vec<u8>)>,
    /// Thumbnails made of the previews that cameras embedded in their scans, for frames that
    /// have nothing else to show, each with the [`stamp`] of the scan it was read from: a
    /// scan replaced under its name gets its own.
    embedded: HashMap<String, (Stamp, Vec<u8>)>,
    batch: Batch,
    opening: Opening,
    roll_readings: Arc<Mutex<Vec<RollReading>>>,
    /// Work on a roll that has started, or that the page has given up on: see [`State::once`].
    spent_ids: HashSet<String>,
}

#[derive(Deserialize)]
struct Job {
    file: String,
    settings: Settings,
    #[serde(default)]
    full: bool,
    /// Show the negative itself, not its positive.
    #[serde(default)]
    negative: bool,
}

#[derive(Deserialize)]
struct DetailJob {
    file: String,
    settings: Settings,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    negative: bool,
    /// The part to show, on the picture as the preview shows it.
    part: NRect,
    /// The pixels its long side is shown across.
    pixels: usize,
}

/// The longest side of a frame's thumbnail in the frame list.
const THUMB_LONG_SIDE: usize = 256;
/// How many thumbnails of open frames are kept: more than a folder of scans usually holds.
const THUMBS_KEPT: usize = 2000;

/// A file's size and when it was last written: enough to tell that a scan was replaced.
type Stamp = Option<(u64, std::time::SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    let stored = std::fs::metadata(path).ok()?;
    Some((stored.len(), stored.modified().ok()?))
}

/// Tells one version of a frame's saved settings from another, or from none.
fn fingerprint(sidecar: Option<&[u8]>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    sidecar.hash(&mut hasher);
    hasher.finish()
}

/// The longest side of a part of a scan rendered for looking at closely.
const DETAIL_MAX_SIDE: usize = 4096;
/// How long after the system was short of memory no full scan is decoded for looking closely.
const DETAIL_REST: std::time::Duration = std::time::Duration::from_secs(30);

/// Whether a frame keeps its full scan from being opened, so its first zoom is sharp at once.
/// Where memory is tight, only a scan of up to about 26 megapixels does: a larger one is decoded
/// again if it's zoomed.
fn keeps_detail_at_open(scan: &Rgb32) -> bool {
    !cfg!(target_os = "ios") || scan.width * scan.height * 6 <= 160 << 20
}

#[derive(Deserialize)]
struct SaveSettings {
    file: String,
    settings: Settings,
    /// Only the adjustments count: a roll is rewriting the measurements.
    #[serde(default)]
    adjust_only: bool,
    writer: Option<[u32; 2]>,
    #[serde(default)]
    sequence: u64,
    /// The page is closing before its new setup has been measured.
    measure_as: Option<invert::Film>,
}

#[derive(Deserialize)]
struct CopyJob {
    /// The adjustments of the frame they're copied from.
    adjust: Adjust,
    /// Whether that frame's color goes with its tone: not from black and white film.
    color: bool,
    files: Vec<String>,
}

#[derive(Deserialize)]
struct ExportJob {
    files: Vec<String>,
}

#[derive(Deserialize)]
struct CancelJob {
    /// The device needs a rest, or the app is leaving: keep the frames to offer them again.
    #[serde(default)]
    later: bool,
    id: Option<String>,
}

#[derive(Deserialize)]
struct RollJob {
    files: Vec<String>,
    #[serde(flatten)]
    request: RollRequest,
}

#[derive(Clone, Default, Deserialize)]
struct RollRequest {
    #[serde(default)]
    migrating: bool,
    #[serde(default)]
    id: String,
}

/// A roll's readings, and which of them count.
#[derive(Deserialize)]
struct RollVote {
    readings: Vec<RollReading>,
    voters: Vec<bool>,
    #[serde(flatten)]
    request: RollRequest,
}

impl RollVote {
    /// Each frame's film base from the roll.
    fn bases(&self) -> Result<Vec<[f32; 3]>, (u16, String)> {
        if self.voters.len() != self.readings.len() {
            return Err((400, "a vote for each reading".to_string()));
        }
        let frames: Vec<_> = self.readings.iter().map(RollReading::frame_base).collect();
        invert::roll_bases(&frames, &self.voters)
            .ok_or_else(|| (400, "select at least one frame".to_string()))
    }
}

#[derive(Deserialize)]
struct HolderJob {
    file: String,
    base_rgb: [f32; 3],
    #[serde(default)]
    straighten: f32,
}

#[derive(Deserialize)]
struct EstimateJob {
    file: String,
    hints: Hints,
    #[serde(default)]
    straighten: f32,
    /// The film type the frame converts as now, which measuring again keeps unless the hints
    /// choose one. Without it, the detected type.
    #[serde(default)]
    film: Option<invert::Film>,
}

/// Serve `dir` on `port`, or on a free port if it's 0. With `exit_with_stdin` the process ends
/// when stdin closes, so it can't outlive the app that started it.
pub fn serve(
    dir: PathBuf,
    port: u16,
    exit_with_stdin: bool,
    notices: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (server, mut state, port) = bind(dir, port)?;
    state.notices = notices;
    if exit_with_stdin {
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            std::process::exit(0);
        });
    }
    println!(
        "Reversal UI: http://127.0.0.1:{port}  (folder: {})",
        state.folder.dir.display()
    );
    state.run(&server);
    Ok(())
}

/// The engine for an app that holds it in its own process and passes it the requests of its web
/// view, where an app can't start another process and has no reason to open a port. The page is
/// the one the server serves, at [`APP_ORIGIN`].
pub struct Engine {
    state: State,
}

impl Engine {
    /// `notices` is a folder of license and copyright notices for what the app has built in.
    pub fn open(dir: PathBuf, notices: Option<PathBuf>) -> std::io::Result<Self> {
        let dir = dir.canonicalize()?;
        // Reject a file before opening the page so the picker can ask again.
        if !dir.is_dir() {
            return Err(std::io::Error::other("not a folder"));
        }
        let mut state = State::new(dir, Served::App);
        state.notices = notices;
        Ok(Engine { state })
    }

    /// Answers one request. A save it started runs in the background.
    pub fn respond(&mut self, request: &Request) -> Response {
        self.state.respond(request)
    }

    /// Lets go of the frames kept ready to show, when the system is short of memory. They are
    /// decoded again when opened. The frame on screen stays: decoding it again at the next
    /// slider move would take the most memory at the worst time.
    pub fn trim(&mut self) {
        let state = &mut self.state;
        let shown = state
            .shown
            .as_ref()
            .and_then(|file| state.cache.remove_entry(file));
        state.cache = shown.into_iter().collect();
        state.detail = None;
        // Read again in milliseconds when the list next asks. The thumbnails of frames that
        // were open stay: making those again would take a decode each.
        state.embedded.clear();
        state.trimmed = Some(Instant::now());
    }
}

/// Closing a folder stops its background work: the frames in progress finish, and the rest
/// don't start. Nobody would see them, and the next folder's work would run beside them.
impl Drop for Engine {
    fn drop(&mut self) {
        self.state.batch.cancel();
    }
}

fn bind(dir: PathBuf, port: u16) -> Result<(Server, State, u16), Box<dyn std::error::Error>> {
    let dir = dir.canonicalize()?;
    let server = Server::http(("127.0.0.1", port))
        .map_err(|e| format!("could not use port {port}: {e}. Choose another with --port."))?;
    let port = server
        .server_addr()
        .to_ip()
        .map_or(port, |address| address.port());
    Ok((server, State::new(dir, Served::Http { port }), port))
}

/// The request as the engine takes it, or the answer if it can't be read.
fn read_http(req: &mut tiny_http::Request) -> Result<Request, Response> {
    let method = match req.method() {
        tiny_http::Method::Get => Method::Get,
        tiny_http::Method::Post => Method::Post,
        _ => Method::Other,
    };
    let headers = req
        .headers()
        .iter()
        .map(|h| (h.field.as_str().to_string(), h.value.to_string()))
        .collect();
    let mut body = Vec::new();
    if method == Method::Post {
        let limit = MAX_BODY_BYTES as u64 + 1;
        let read = req.as_reader().take(limit).read_to_end(&mut body);
        if read.is_err() || body.len() > MAX_BODY_BYTES {
            return Err(json_resp(413, &json!({ "error": "request too large" })));
        }
    }
    Ok(Request {
        method,
        url: req.url().to_string(),
        headers,
        body,
    })
}

fn to_http(response: Response) -> tiny_http::Response<Cursor<Vec<u8>>> {
    let mut http = tiny_http::Response::from_data(response.body).with_status_code(response.status);
    for (name, value) in response.headers {
        if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            http = http.with_header(header);
        }
    }
    http
}

/// Browsers must take each response for what it says it is.
fn finish(response: Response) -> Response {
    response.with_header("X-Content-Type-Options", "nosniff")
}

fn version_info() -> serde_json::Value {
    serde_json::json!({ "version": env!("CARGO_PKG_VERSION"), "commit": env!("REVERSAL_COMMIT") })
}

fn json_resp(code: u16, v: &serde_json::Value) -> Response {
    Response {
        status: code,
        ..Response::new("application/json", v.to_string().into_bytes())
    }
}

// Give the page a short reason only when the OS identifies it. Keep the
// original diagnostic for Details, including the platform-specific error code.
fn file_error(error: std::io::Error) -> Response {
    use std::io::ErrorKind;
    let reason = match error.kind() {
        ErrorKind::StorageFull => Some("Storage full"),
        ErrorKind::QuotaExceeded => Some("Storage quota exceeded"),
        ErrorKind::PermissionDenied => Some("Permission denied"),
        ErrorKind::ReadOnlyFilesystem => Some("Read-only file system"),
        ErrorKind::NotFound => Some("File or folder unavailable"),
        _ => None,
    };
    json_resp(
        500,
        &json!({ "error": error.to_string(), "reason": reason }),
    )
}

fn query_param(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| percent_decode(v))
    })
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Binding to loopback doesn't stop a web page in the user's browser from reaching this
/// server. The Host check defeats DNS rebinding, the Origin check other sites, and
/// requiring JSON forces a CORS preflight, which this server never grants. The Sec-Fetch
/// headers, where a browser sends them, also refuse what another site loads without a
/// preflight, such as an image; a link from another site may still open the page itself.
///
/// An app's web view reaches the engine without a network, so there is no host to check. The
/// origin still has to be the page's, should that view ever show anything else.
fn request_allowed(
    served: Served,
    is_post: bool,
    is_page: bool,
    header: impl Fn(&str) -> Option<String>,
) -> bool {
    let from_page = match served {
        Served::Http { port } => {
            let local = |authority: &str| {
                authority == format!("127.0.0.1:{port}") || authority == format!("localhost:{port}")
            };
            header("Host").is_some_and(|h| local(&h))
                && header("Origin").is_none_or(|o| o.strip_prefix("http://").is_some_and(local))
        }
        Served::App => header("Origin").is_none_or(|o| o == APP_ORIGIN),
    };
    let is_json = |c: &str| {
        let media_type = c.split(';').next().unwrap_or("").trim();
        media_type.eq_ignore_ascii_case("application/json")
    };
    let own_fetch = header("Sec-Fetch-Site").is_none_or(|s| s == "same-origin" || s == "none");
    let navigation = is_page
        && header("Sec-Fetch-Mode").as_deref() == Some("navigate")
        && header("Sec-Fetch-Dest").as_deref() == Some("document");
    from_page
        && (!is_post || header("Content-Type").is_some_and(|c| is_json(&c)))
        && (own_fetch || navigation)
}

fn page(body: &str, content_type: &str) -> Response {
    Response::new(content_type, body.as_bytes().to_vec())
        .with_header("Content-Security-Policy", CONTENT_SECURITY_POLICY)
        .with_header("Referrer-Policy", "no-referrer")
        // The files change with the binary, not with time, so never keep an old one.
        .with_header("Cache-Control", "no-store")
}

fn read_body<T: for<'de> Deserialize<'de>>(req: &Request) -> Result<T, (u16, String)> {
    serde_json::from_slice(&req.body).map_err(|e| (400, format!("bad request body: {e}")))
}

impl State {
    /// `dir` as `canonicalize` gives it.
    fn new(dir: PathBuf, served: Served) -> Self {
        State {
            served,
            notices: None,
            shown: None,
            folder: Arc::new(Folder::new(dir)),
            writes: Vec::new(),
            cache: HashMap::new(),
            thumbs: HashMap::new(),
            embedded: HashMap::new(),
            detail: None,
            trimmed: None,
            batch: Batch::default(),
            opening: Opening::Unchecked,
            roll_readings: Arc::default(),
            spent_ids: HashSet::new(),
        }
    }

    fn run(&mut self, server: &Server) {
        for mut req in server.incoming_requests() {
            let response = match read_http(&mut req) {
                Ok(request) => self.respond(&request),
                Err(refused) => finish(refused),
            };
            let _ = req.respond(to_http(response));
        }
    }

    fn respond(&mut self, req: &Request) -> Response {
        // A failing request mustn't take the engine down: the app would close with it.
        let handled = catch_unwind(AssertUnwindSafe(|| self.handle(req)));
        finish(match handled {
            Ok(Ok(response)) => response,
            Ok(Err((code, msg))) => json_resp(code, &json!({ "error": msg })),
            Err(_) => {
                eprintln!("{:?} {} failed unexpectedly", req.method, req.url);
                json_resp(500, &json!({ "error": "the request failed unexpectedly" }))
            }
        })
    }

    fn handle(&mut self, req: &Request) -> Handled {
        let url = req.url.as_str();
        let path = url.split('?').next().unwrap_or("");
        let is_page = matches!(path, "/" | "/app.js" | "/style.css");
        let is_post = req.method == Method::Post;
        if !request_allowed(self.served, is_post, is_page, |name| req.header(name)) {
            return Err((403, "request refused".to_string()));
        }
        // An API client can skip the initial listing. Keep the same gate for a direct
        // load, edit or batch save, including Resume after an interrupted export.
        let editing = matches!(
            path,
            "/api/load"
                | "/api/export"
                | "/api/adjust/copy"
                | "/api/settings"
                | "/api/preview"
                | "/api/detail"
                | "/api/holder"
                | "/api/estimate"
        );
        if matches!(self.opening, Opening::Unchecked) && (editing || path.starts_with("/api/roll"))
        {
            let listing = self.files()?;
            if listing.status != 200 {
                return Ok(listing);
            }
        }
        if editing && self.opening.pending().is_some() {
            return Err((409, "Finish updating the roll first".into()));
        }
        match (req.method, path) {
            (Method::Get, "/") => Ok(page(INDEX_HTML, "text/html; charset=utf-8")),
            (Method::Get, "/app.js") => Ok(page(APP_JS, "text/javascript; charset=utf-8")),
            (Method::Get, "/style.css") => Ok(page(STYLE_CSS, "text/css; charset=utf-8")),
            (Method::Get, "/api/version") => Ok(json_resp(200, &version_info())),
            (Method::Get, "/api/license") => Ok(Response::new(
                "text/plain; charset=utf-8",
                LICENSE_TEXT.as_bytes().to_vec(),
            )),
            (Method::Get, "/api/notices") => {
                Ok(json_resp(200, &json!({ "notices": self.notice_names() })))
            }
            (Method::Get, "/api/notice") => {
                let name = query_param(url, "name").ok_or((400, "missing name".to_string()))?;
                // Only what the list names, so a name can't lead out of the folder.
                let dir = self
                    .notices
                    .as_ref()
                    .filter(|_| self.notice_names().contains(&name));
                let text = dir.and_then(|dir| std::fs::read(dir.join(&name)).ok());
                let text = text.ok_or((404, format!("no such notice: {name}")))?;
                Ok(Response::new("text/plain; charset=utf-8", text))
            }
            (Method::Get, "/api/files") => self.files(),
            (Method::Get, "/api/thumb") => {
                let file = query_param(url, "file").ok_or((400, "missing file".to_string()))?;
                self.thumb(&file)
            }
            (Method::Get, "/api/load") => {
                let file = query_param(url, "file").ok_or((400, "missing file".to_string()))?;
                self.load(&file)
            }
            (Method::Post, "/api/estimate") => {
                let job: EstimateJob = read_body(req)?;
                let loaded = self.ensure_loaded(&job.file)?;
                // Areas are on the straightened scan, so that's what gets measured.
                let small = loaded.small.straighten(job.straighten);
                let (estimate, reading) = invert::measure_frame(&small, &job.hints, job.film);
                Ok(json_resp(
                    200,
                    &json!({
                        "estimate": estimate,
                        "filmDetected": reading.film,
                        "baseFound": reading.base_found,
                    }),
                ))
            }
            (Method::Post, "/api/holder") => {
                let job: HolderJob = read_body(req)?;
                let loaded = self.ensure_loaded(&job.file)?;
                let small = loaded.small.straighten(job.straighten);
                let areas = invert::holder_areas(&small, job.base_rgb);
                Ok(json_resp(200, &json!({ "areas": areas })))
            }
            (Method::Post, "/api/preview") => {
                let job: Job = read_body(req)?;
                self.preview(&job)
            }
            (Method::Post, "/api/detail") => {
                let job: DetailJob = read_body(req)?;
                self.detail(&job)
            }
            (Method::Post, "/api/settings") => {
                let job: SaveSettings = read_body(req)?;
                self.save_settings(job)
            }
            (Method::Post, "/api/adjust/copy") => {
                let job: CopyJob = read_body(req)?;
                self.copy_adjustments(&job)
            }
            (Method::Post, "/api/export") => {
                let job: ExportJob = read_body(req)?;
                self.export(job.files)
            }
            (Method::Post, "/api/roll") => {
                let job: RollJob = read_body(req)?;
                self.once(job.request, |state| state.read_roll(job.files))
            }
            (Method::Get, "/api/roll/readings") => {
                // Another page can have measured other frames since.
                if self.outdated(query_param(url, "id").as_deref()) {
                    return Err((409, "another task has started since".to_string()));
                }
                let readings = lock(&self.roll_readings);
                Ok(json_resp(200, &json!(*readings)))
            }
            (Method::Post, "/api/roll/vote") => {
                let vote: RollVote = read_body(req)?;
                let bases = vote.bases()?;
                // When no frame that counts shows clear film, every frame's own base is a guess,
                // and the roll's is no darker than its thinnest film: none is flagged.
                let clear_film = (vote.readings.iter().zip(&vote.voters))
                    .any(|(reading, &counts)| counts && reading.source != BaseSource::Unsure);
                let differences: Vec<_> = vote
                    .readings
                    .iter()
                    .zip(&bases)
                    .map(|(reading, &base)| {
                        if !clear_film {
                            return None;
                        }
                        invert::roll_difference(reading.base_rgb, base)
                    })
                    .collect();
                Ok(json_resp(
                    200,
                    &json!({ "bases": bases, "differences": differences }),
                ))
            }
            (Method::Post, "/api/roll/apply") => {
                let vote: RollVote = read_body(req)?;
                self.once(vote.request.clone(), |state| state.change_roll(Some(vote)))
            }
            (Method::Post, "/api/roll/reset") => {
                let job: RollRequest = read_body(req)?;
                self.once(job, |state| state.change_roll(None))
            }
            (Method::Get, "/api/export/status") => Ok(json_resp(200, &self.batch.status())),
            (Method::Post, "/api/positives") => {
                let job: ExportJob = read_body(req)?;
                let mut paths = Vec::new();
                let listing = self.folder.listing().map_err(listing_error)?;
                for file in &job.files {
                    // A frame that left the folder since the page listed it has no DNG to
                    // offer, and mustn't keep the others from being found.
                    if listing.resolve(file).is_err() {
                        continue;
                    }
                    let dng = listing.output_path(file);
                    if dng.is_file() {
                        paths.push(dng.display().to_string());
                    }
                }
                Ok(json_resp(200, &json!({ "paths": paths })))
            }
            (Method::Post, "/api/export/cancel") => {
                let job: CancelJob = read_body(req)?;
                if self.outdated(job.id.as_deref()) {
                    self.spent_ids.extend(job.id);
                    return Ok(json_resp(200, &self.batch.status()));
                }
                self.batch.cancel();
                if !job.later {
                    if let Err(error) = self.folder.saving_forgotten() {
                        self.batch.report_stop_error(error);
                    }
                }
                Ok(json_resp(200, &self.batch.status()))
            }
            (Method::Post, "/api/export/forget") => {
                // A late Cancel must never remove a new save's recovery list.
                if self.batch.is_running() {
                    return Err((409, "another task is still running".to_string()));
                }
                self.folder
                    .saving_forgotten()
                    .map_err(|e| (500, e.to_string()))?;
                Ok(json_resp(200, &json!({})))
            }
            _ => Err((404, format!("not found: {path}"))),
        }
    }

    /// The files in the notices folder, by name.
    fn notice_names(&self) -> Vec<String> {
        let entries = self
            .notices
            .as_ref()
            .and_then(|dir| std::fs::read_dir(dir).ok());
        let mut names: Vec<String> = entries
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort();
        names
    }

    fn files(&mut self) -> Handled {
        // The folder is read once for the whole list, however many frames it has.
        let listing = match self.folder.listing() {
            Ok(listing) => listing,
            Err(error) => return Ok(file_error(error)),
        };
        // Decide before reading any sidecars. A job that finishes during this listing
        // may have replaced some of them while we were reading the others.
        let checking = !matches!(self.opening, Opening::Ready) && !self.batch.is_running();
        let mut matched = Vec::new();
        let mut unchecked = HashSet::new();
        let files: Vec<_> = listing
            .files()
            .iter()
            .map(|name| {
                let state = listing.frame_state(name);
                let has_match = state.matched.is_some();
                if checking {
                    if let Some(base) = state.matched {
                        matched.push((name.clone(), base));
                    } else if state.inaccessible {
                        unchecked.insert(name.clone());
                    }
                }
                json!({
                    "name": name,
                    "saved": state.saved,
                    "edited": state.edited,
                    "manualSetup": state.manual_setup,
                    "matched": has_match,
                })
            })
            .collect();
        if checking {
            self.opening = match self.folder.migration(matched) {
                Some(step) => Opening::Pending(step),
                None => {
                    self.folder.finish_opening(unchecked);
                    Opening::Ready
                }
            };
        }
        let folder = self.folder.dir.display().to_string();
        // While a save runs, its frames aren't left over: they're its progress.
        let unfinished = if self.batch.is_running() {
            Vec::new()
        } else {
            listing.unfinished_save()
        };
        Ok(json_resp(
            200,
            &json!({ "folder": folder, "files": files, "unfinished": unfinished, "migration": self.opening.pending() }),
        ))
    }

    /// A frame's thumbnail for the frame list, from what's at hand, never by decoding its scan:
    /// a list asks for every frame at once. A frame that was never opened or saved has no
    /// positive to show, so it shows the preview its camera embedded: the negative.
    fn thumb(&mut self, file: &str) -> Handled {
        let listing = self.folder.listing().map_err(listing_error)?;
        let scan = listing.resolve(file)?;
        let jpeg = |bytes: Vec<u8>| {
            Ok(Response::new("image/jpeg", bytes).with_header("Cache-Control", "no-store"))
        };
        // Its settings as they stand: an edit, or a roll's base, changes how it looks.
        let sidecar = self
            .folder
            .read_sidecar(file)
            .map_err(|e| (500, e.to_string()))?;
        let shows = fingerprint(sidecar.as_deref());
        // A frame that is or was open, drawn with these settings before: the list asks for its
        // picture again after every save, and drawing an open frame again takes a moment.
        if let Some((_, bytes)) = self.thumbs.get(file).filter(|(shown, _)| *shown == shows) {
            return jpeg(bytes.clone());
        }
        // An open frame, as its settings show it now.
        if let Some(loaded) = self.cache.get(file) {
            let settings = match &sidecar {
                Some(bytes) => saved_settings(bytes, &loaded.auto, &loaded.small).0,
                None => loaded.auto.clone(),
            };
            let positive = invert::convert_with(&loaded.small, &settings, None);
            let (profile, _) = reversal_core::profiles(&settings);
            let bytes = render::preview_jpeg(&positive.fit(THUMB_LONG_SIDE), &profile, 80);
            if self.thumbs.len() >= THUMBS_KEPT {
                self.thumbs.clear();
            }
            self.thumbs.insert(file.to_string(), (shows, bytes.clone()));
            return jpeg(bytes);
        }
        // A saved frame, as its DNG shows it.
        if let Some((width, height, pixels)) = dng::read_thumbnail(&listing.output_path(file)) {
            return jpeg(render::jpeg(&pixels, width, height, 80));
        }
        // A frame with nothing of its own yet, as its camera showed the scan.
        let as_stored = stamp(&scan);
        if let Some((_, bytes)) = self.embedded.get(file).filter(|(of, _)| *of == as_stored) {
            return jpeg(bytes.clone());
        }
        match decode::embedded_preview(&scan, THUMB_LONG_SIDE) {
            Ok((width, height, pixels)) => {
                let bytes = render::jpeg(&pixels, width, height, 80);
                if self.embedded.len() >= THUMBS_KEPT {
                    self.embedded.clear();
                }
                self.embedded
                    .insert(file.to_string(), (as_stored, bytes.clone()));
                jpeg(bytes)
            }
            // A save is decoding a scan. It's worth asking again once that's done.
            Err(NoPreview::Busy) => Err((503, format!("busy decoding, ask again: {file}"))),
            Err(NoPreview::Missing) => Err((404, format!("no thumbnail yet: {file}"))),
        }
    }

    fn ensure_loaded(&mut self, file: &str) -> Result<&Loaded, (u16, String)> {
        self.shown = Some(file.to_string());
        if self.detail.as_ref().is_some_and(|(name, _)| name != file) {
            self.detail = None;
        }
        if !self.cache.contains_key(file) {
            let path = self.folder.resolve(file)?;
            let t = Instant::now();
            let scan = reversal_core::decode::decode(&path).map_err(|e| (500, e.to_string()))?;
            // While a save runs, memory goes to the frames it converts.
            if !self.batch.is_running() && keeps_detail_at_open(&scan) {
                self.detail = Some((file.to_string(), Scan16::new(&scan)));
            }
            let small = invert::analysis_image(&scan);
            let auto = Settings::new(
                invert::estimate_on(&small, &Hints::default()),
                Adjust::default(),
            );
            println!("loaded {file} in {:.1} s", t.elapsed().as_secs_f64());
            let held: usize = self.cache.values().map(Loaded::bytes).sum();
            if self.cache.len() > 16 || held > cache_budget() {
                self.cache.clear();
            }
            self.cache.insert(file.to_string(), Loaded { small, auto });
        }
        Ok(&self.cache[file])
    }

    fn load(&mut self, file: &str) -> Handled {
        self.ensure_loaded(file)?;
        let sidecar = match self.folder.read_sidecar(file) {
            Ok(sidecar) => sidecar,
            Err(e) => {
                return Ok(json_resp(
                    500,
                    &json!({ "reason": "Could not access saved settings", "error": e.to_string() }),
                ));
            }
        };
        let loaded = &self.cache[file];
        let auto = loaded.auto.clone();
        let (current, warning) = match sidecar {
            Some(bytes) => saved_settings(&bytes, &auto, &loaded.small),
            None => (auto.clone(), None),
        };
        let straight = loaded.small.straighten(current.adjust.straighten);
        let reading = invert::read_frame(&straight, &current.hints);
        Ok(json_resp(
            200,
            &json!({
                "filmDetected": reading.film,
                "auto": auto,
                "settings": current,
                "warning": warning.map(SettingsWarning::message),
                "invalidSettings": warning == Some(SettingsWarning::Invalid),
                "defaultAreaPercent": invert::DEFAULT_AREA_PERCENT,
                "baseFound": reading.base_found,
            }),
        ))
    }

    fn preview(&mut self, job: &Job) -> Handled {
        let loaded = self.ensure_loaded(&job.file)?;
        let full = job.full.then_some(NRect::FULL);
        // How many of the scan's pixels one of the preview's stands for, each way.
        let scale = invert::ANALYSIS_FACTOR.to_string();
        if job.negative {
            let img = invert::negative_with(&loaded.small, &job.settings, full);
            return Ok(Response::new("image/jpeg", render::display_jpeg(&img, 88))
                .with_header("Cache-Control", "no-store")
                .with_header("X-Scale", &scale));
        }
        let img = invert::convert_with(&loaded.small, &job.settings, full);
        let clipped =
            dng::clipped_share(&invert::picture_for_clipping(&loaded.small, &job.settings));
        let (profile, _) = reversal_core::profiles(&job.settings);
        let jpeg = render::preview_jpeg(&img, &profile, 88);
        Ok(Response::new("image/jpeg", jpeg)
            .with_header("Cache-Control", "no-store")
            .with_header("X-Scale", &scale)
            .with_header("X-Clipped", &format!("{clipped:.6}")))
    }

    /// A part of the frame on screen from its full scan, as the preview would show it there.
    fn detail(&mut self, job: &DetailJob) -> Handled {
        if self.batch.is_running() {
            return Err((409, "busy saving".to_string()));
        }
        self.ensure_loaded(&job.file)?;
        if self.detail.is_none() {
            if let Some(wait) = self
                .trimmed
                .and_then(|at| DETAIL_REST.checked_sub(at.elapsed()))
            {
                let seconds = wait.as_secs_f64().ceil().to_string();
                return Ok(json_resp(
                    503,
                    &json!({"error": "Full-resolution detail temporarily unavailable"}),
                )
                .with_header("Retry-After", &seconds));
            }
            let path = self.folder.resolve(&job.file)?;
            let scan = reversal_core::decode::decode(&path).map_err(|e| (500, e.to_string()))?;
            self.detail = Some((job.file.clone(), Scan16::new(&scan)));
        }
        let Some((_, scan)) = &self.detail else {
            unreachable!("the scan was just kept");
        };
        let full = job.full.then_some(NRect::FULL);
        let side = job.pixels.clamp(1, DETAIL_MAX_SIDE);
        let img = invert::part_with(scan, &job.settings, full, job.part, side, job.negative);
        let jpeg = if job.negative {
            render::display_jpeg(&img, 88)
        } else {
            let (profile, _) = reversal_core::profiles(&job.settings);
            render::preview_jpeg(&img, &profile, 88)
        };
        Ok(Response::new("image/jpeg", jpeg).with_header("Cache-Control", "no-store"))
    }

    /// Every one of `files` is a frame of the folder, and no save or roll is at work, so a
    /// task about them can start.
    fn free_for(&self, files: &[String]) -> Result<(), Response> {
        let listing = self.folder.listing().map_err(file_error)?;
        for file in files {
            if let Err((code, message)) = listing.resolve(file) {
                return Err(json_resp(code, &json!({ "error": message, "file": file })));
            }
        }
        if self.batch.is_running() {
            return Err(json_resp(
                409,
                &json!({ "error": "another task is still running" }),
            ));
        }
        Ok(())
    }

    fn save_settings(&mut self, mut job: SaveSettings) -> Handled {
        let folder = Arc::clone(&self.folder);
        let listing = match folder.listing() {
            Ok(listing) => listing,
            Err(error) => return Ok(file_error(error)),
        };
        listing.resolve(&job.file)?;
        // A page leaving with an autosave in flight sends its last edit immediately.
        // The two requests may reach the engine in either order.
        if let Some(writer) = job.writer {
            if self
                .writes
                .iter()
                .any(|&(id, n)| id == writer && n >= job.sequence)
            {
                return Err((409, "a newer edit has already been saved".to_string()));
            }
        }
        let saved = if job.adjust_only {
            self.folder.save_adjustments(&job.file, &job.settings)
        } else {
            if let Some(film) = job.measure_as {
                let settings = &mut job.settings;
                let loaded = self.ensure_loaded(&job.file)?;
                let small = loaded.small.straighten(settings.adjust.straighten);
                let (estimate, _) = invert::measure_frame(&small, &settings.hints, Some(film));
                if settings.adjust.crop == Some(settings.estimate.area) {
                    settings.adjust.crop = Some(estimate.area);
                }
                settings.estimate = estimate;
            }
            self.folder.save_settings(&job.file, &job.settings)
        };
        if let Err(error) = saved {
            return Ok(file_error(error));
        }
        if let Some(writer) = job.writer {
            self.writes.retain(|&(id, _)| id != writer);
            self.writes.insert(0, (writer, job.sequence));
            self.writes.truncate(64);
        }
        let state = listing.frame_state(&job.file);
        Ok(json_resp(
            200,
            &json!({ "saved": state.saved, "edited": state.edited, "manualSetup": state.manual_setup }),
        ))
    }

    /// Give frames the tone and color of another, see [`Folder::copy_develop`]. Not while a
    /// save or a roll is at work: they read and write the same sidecars, frame by frame.
    fn copy_adjustments(&self, job: &CopyJob) -> Handled {
        if let Err(response) = self.free_for(&job.files) {
            return Ok(response);
        }
        let result = self.folder.copy_develop(&job.adjust, job.color, &job.files);
        Ok(match result {
            Ok(copied) => json_resp(200, &json!({ "copied": copied })),
            Err(e) => json_resp(
                500,
                &json!({ "error": e.message, "file": e.file, "copied": e.copied }),
            ),
        })
    }

    fn export(&mut self, files: Vec<String>) -> Handled {
        if let Err(response) = self.free_for(&files) {
            return Ok(response);
        }
        // The save decodes its own scans, and needs the memory.
        self.detail = None;
        self.folder.saving_starts(&files);
        let folder = self.folder.clone();
        self.batch
            .start(files, export_workers(), move |file| {
                let t = Instant::now();
                // Also when the conversion panics: the save was through with the frame, and it
                // mustn't be offered as one the save never reached.
                let _reached = Reached(&folder, file);
                let (out, bytes, warning) = folder.export_frame(file)?;
                println!(
                    "exported {} ({:.1} MB, {:.1} s)",
                    out.display(),
                    bytes as f64 / 1e6,
                    t.elapsed().as_secs_f64()
                );
                let path = out.display().to_string();
                Ok(Done { path, warning })
            })
            .map_err(|e| (409, e))?;
        Ok(json_resp(200, &self.batch.status()))
    }
}

impl State {
    /// Start a roll's work, unless it has started before or the page has given up on it: a
    /// request can arrive late, and mustn't undo what the user did since. No id always starts.
    fn once(&mut self, request: RollRequest, start: impl FnOnce(&mut Self) -> Handled) -> Handled {
        let RollRequest { id, migrating } = request;
        if !self.batch.is(&id) {
            // A second page can finish the update while this one is still reviewing it.
            if migrating != self.opening.pending().is_some() {
                return Err((409, "The film base match changed. Reopen the roll.".into()));
            }
            if self.spent_ids.contains(&id) {
                return Err((409, "this request arrived too late".to_string()));
            }
            let started = start(self)?;
            if started.status != 200 {
                return Ok(started);
            }
            if !id.is_empty() {
                self.spent_ids.insert(id.clone());
            }
            self.batch.set_id(id);
        }
        Ok(json_resp(200, &self.batch.status()))
    }

    /// Whether a request is about a roll's work other than the latest.
    fn outdated(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| !id.is_empty() && !self.batch.is(id))
    }

    fn read_roll(&mut self, files: Vec<String>) -> Handled {
        // Like a save, a roll decodes its own scans.
        self.detail = None;
        if files.len() < 2 {
            return Err((400, "a roll needs at least two frames".to_string()));
        }
        if let Err(response) = self.free_for(&files) {
            return Ok(response);
        }
        let samples = match self.opening.pending() {
            Some(Migration::FilmBase(step)) if step.files == files => step.samples(),
            Some(_) => return Err((409, "The matched frames changed. Reopen the roll.".into())),
            None => Default::default(),
        };
        lock(&self.roll_readings).clear();
        let (folder, readings) = (self.folder.clone(), self.roll_readings.clone());
        let started = self.batch.start_then(
            "roll-read",
            files,
            export_workers(),
            move |file| {
                let reading = folder.read_roll_base(file, samples.get(file).copied())?;
                lock(&readings).push(reading);
                Ok(Done::default())
            },
            || None,
        );
        started.map_err(|e| (409, e))?;
        Ok(json_resp(200, &self.batch.status()))
    }

    /// One match per folder. A new match also retires the previous one on
    /// frames outside the selection. Reset is the same operation with no new bases.
    fn change_roll(&mut self, vote: Option<RollVote>) -> Handled {
        let listing = self.folder.listing().map_err(listing_error)?;
        let before = self
            .folder
            .match_record()
            .map_err(|e| (500, format!("Could not read roll settings: {e}")))?;
        let migrating = self.opening.pending().is_some();
        let mut settings = None;
        let mut base_of = HashMap::new();
        if let Some(vote) = vote {
            let bases = vote.bases()?;
            let record = MatchSettings::new(&vote.readings, &vote.voters, &bases);
            if let Some(Migration::FilmBase(step)) = self.opening.pending() {
                if !step.accepts(&record) {
                    return Err((409, "The film base match changed. Reopen the roll.".into()));
                }
            }
            settings = Some(record);
            for (reading, base) in vote.readings.into_iter().zip(bases) {
                listing.resolve(&reading.file)?;
                if base_of.insert(reading.file, base).is_some() {
                    return Err((400, "A frame was included twice".into()));
                }
            }
            if base_of.len() < 2 {
                return Err((400, "select at least two frames".to_string()));
            }
        }
        let task = if base_of.is_empty() {
            "roll-reset"
        } else {
            "roll"
        };
        // An ordinary match replaces the whole roll's previous match, so an
        // unreadable sidecar must stop it. An opening update covers only the
        // matched frames in the prompt. Recheck that exact set before writing.
        let mut files = Vec::new();
        let mut matched = Vec::new();
        for file in listing.files() {
            let state = listing.frame_state(file);
            if let Some(base) = state.matched {
                matched.push((file.clone(), base));
            } else if !base_of.contains_key(file) && (migrating || !state.inaccessible) {
                continue;
            }
            files.push(file.clone());
        }
        if migrating && self.folder.migration(matched).as_ref() != self.opening.pending() {
            return Err((409, "The film base match changed. Reopen the roll.".into()));
        }
        if files.is_empty() {
            return Err((400, "no matched film base".to_string()));
        }
        self.detail = None;
        let prepared = Arc::new(Mutex::new(Vec::with_capacity(files.len())));
        let total = files.len();
        let (folder, collected) = (self.folder.clone(), prepared.clone());
        let apply_folder = self.folder.clone();
        self.batch
            .start_then(
                task,
                files,
                1,
                move |file| {
                    let base = base_of.get(file).copied();
                    let (frame, warning) = folder.prepare_roll_frame(file, base, migrating)?;
                    lock(&collected).push(frame);
                    Ok(Done {
                        warning: warning.map(|w| w.message().to_string()),
                        ..Done::default()
                    })
                },
                move || {
                    let frames = std::mem::take(&mut *lock(&prepared));
                    if frames.len() < total {
                        return None; // The failed frames already carry their reasons.
                    }
                    apply_folder
                        .apply_roll_base(&frames, before.as_deref(), settings.as_ref())
                        .err()
                },
            )
            .map_err(|e| (409, e))?;
        Ok(json_resp(200, &self.batch.status()))
    }
}

/// Takes a frame off the list of those a save hasn't reached, when the save lets go of it.
struct Reached<'a>(&'a Folder, &'a str);

impl Drop for Reached<'_> {
    fn drop(&mut self) {
        self.0.saving_reached(self.1);
    }
}

/// Frames saved at once. Each also uses all cores while converting, and holds a few hundred MB,
/// which on iOS would get the app killed sooner than it would save time.
fn export_workers() -> usize {
    if cfg!(target_os = "ios") {
        return 1;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    (cores / 3).clamp(1, 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_errors_keep_the_diagnostic_and_only_label_known_causes() {
        use std::io::ErrorKind;
        for (kind, reason) in [
            (ErrorKind::StorageFull, Some("Storage full")),
            (ErrorKind::PermissionDenied, Some("Permission denied")),
            (ErrorKind::Other, None),
        ] {
            let response = file_error(std::io::Error::new(kind, "system detail"));
            assert_eq!(response.status, 500);
            let body: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
            assert_eq!(body["error"], "system detail");
            assert_eq!(body["reason"], json!(reason));
        }
    }

    /// A roll vote on frames that all read the same base, each shot at a shutter time, with
    /// where its base came from, the thinnest film it measured, and whether it counts.
    fn roll_vote(frames: &[(f32, &str, Option<[f32; 3]>, bool)]) -> String {
        let readings: Vec<_> = frames
            .iter()
            .enumerate()
            .map(|(i, &(shutter_s, source, picture, _))| {
                json!({
                    "file": format!("{i}.NEF"), "base_rgb": [0.5, 0.375, 0.25], "source": source,
                    "picture": picture, "capture": { "shutter_s": shutter_s, "iso": 100.0, "f_number": 8.0 },
                })
            })
            .collect();
        let voters: Vec<_> = frames.iter().map(|f| f.3).collect();
        json!({ "readings": readings, "voters": voters }).to_string()
    }

    /// Asserts a vote's bases are these, within float rounding.
    fn assert_bases(voted: &serde_json::Value, expected: &[[f64; 3]]) {
        let bases: Vec<[f64; 3]> = serde_json::from_value(voted["bases"].clone()).unwrap();
        assert_eq!(bases.len(), expected.len());
        for (got, want) in bases.iter().zip(expected) {
            for (g, w) in got.iter().zip(want) {
                assert!((g - w).abs() < 1e-6, "{bases:?} against {expected:?}");
            }
        }
    }

    /// A request for an API path with these headers.
    fn with_headers(is_post: bool, headers: &[(&str, &str)]) -> bool {
        request_allowed(Served::Http { port: 8787 }, is_post, false, |name| {
            headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.to_string())
        })
    }

    fn allowed(host: &str, origin: Option<&str>, content_type: Option<&str>) -> bool {
        let mut headers = vec![("Host", host)];
        headers.extend(origin.map(|o| ("Origin", o)));
        headers.extend(content_type.map(|c| ("Content-Type", c)));
        with_headers(true, &headers)
    }

    #[test]
    fn only_this_page_may_call_the_server() {
        let json = Some("application/json");
        assert!(allowed("127.0.0.1:8787", None, json));
        assert!(allowed(
            "localhost:8787",
            Some("http://localhost:8787"),
            json
        ));
        assert!(allowed(
            "127.0.0.1:8787",
            None,
            Some("application/json; charset=utf-8")
        ));
        // DNS rebinding, another site, a form-style POST that skips the preflight.
        assert!(!allowed("evil.example:8787", None, json));
        assert!(!allowed(
            "127.0.0.1:8787",
            Some("http://evil.example"),
            json
        ));
        assert!(!allowed("127.0.0.1:8787", Some("null"), json));
        assert!(!allowed("127.0.0.1:8787", None, Some("text/plain")));
        assert!(!allowed("127.0.0.1:8787", None, None));
        assert!(!allowed("127.0.0.1:9999", None, json));
        // GET needs no content type, but still the right host.
        assert!(with_headers(false, &[("Host", "localhost:8787")]));
        assert!(!with_headers(false, &[]));
    }

    #[test]
    fn another_site_cant_load_the_api_but_the_user_can_still_go_to_a_page() {
        let host = ("Host", "127.0.0.1:8787");
        // The page's own calls, and the user typing the address or using a bookmark.
        assert!(with_headers(
            false,
            &[host, ("Sec-Fetch-Site", "same-origin")]
        ));
        assert!(with_headers(false, &[host, ("Sec-Fetch-Site", "none")]));
        // An image or script tag on another site, which needs no preflight.
        let image = [
            host,
            ("Sec-Fetch-Site", "cross-site"),
            ("Sec-Fetch-Mode", "no-cors"),
            ("Sec-Fetch-Dest", "image"),
        ];
        assert!(!with_headers(false, &image));
        // Another local server, say on another port.
        assert!(!with_headers(
            false,
            &[host, ("Sec-Fetch-Site", "same-site")]
        ));
        // A frame on another site: refused here and by the policy on the page.
        let frame = [
            host,
            ("Sec-Fetch-Site", "cross-site"),
            ("Sec-Fetch-Mode", "navigate"),
            ("Sec-Fetch-Dest", "iframe"),
        ];
        assert!(!with_headers(false, &frame));
        // A link from another site opens the page: the user sees it, not that site. A link to
        // an API path doesn't, so no site can make the server decode a file.
        let link = [
            host,
            ("Sec-Fetch-Site", "cross-site"),
            ("Sec-Fetch-Mode", "navigate"),
            ("Sec-Fetch-Dest", "document"),
        ];
        assert!(!with_headers(false, &link));
        let find = |name: &str| {
            link.iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.to_string())
        };
        assert!(request_allowed(
            Served::Http { port: 8787 },
            false,
            true,
            find
        ));
    }

    fn request(method: Method, url: &str, headers: &[(&str, &str)], body: &str) -> Request {
        Request {
            method,
            url: url.to_string(),
            headers: headers
                .iter()
                .map(|(n, v)| (n.to_string(), v.to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
        }
    }

    fn header_of<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
        let found = response.headers.iter().find(|(n, _)| *n == name);
        found.map(|(_, value)| value.as_str())
    }

    #[test]
    fn an_app_gets_the_page_and_the_api_without_a_server() {
        let dir = std::env::temp_dir().join(format!("reversal-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let notices = dir.join("notices");
        std::fs::create_dir_all(notices.join("inner")).unwrap();
        std::fs::write(notices.join("Rust crates.txt"), "serde, MIT").unwrap();
        std::fs::write(dir.join("secret.txt"), "not a notice").unwrap();
        let mut engine = Engine::open(dir.clone(), Some(notices)).unwrap();

        // An app's notices are listed and read by name, and nothing else is.
        let listed = engine.respond(&request(Method::Get, "/api/notices", &[], ""));
        let listed: serde_json::Value = serde_json::from_slice(&listed.body).unwrap();
        assert_eq!(listed["notices"], json!(["Rust crates.txt"]));
        let get = |engine: &mut Engine, name: &str| {
            engine.respond(&request(
                Method::Get,
                &format!("/api/notice?name={name}"),
                &[],
                "",
            ))
        };
        assert_eq!(get(&mut engine, "Rust%20crates.txt").body, b"serde, MIT");
        assert_eq!(get(&mut engine, "..%2Fsecret.txt").status, 404);
        assert_eq!(get(&mut engine, "inner").status, 404);

        let page = engine.respond(&request(Method::Get, "/", &[], ""));
        assert_eq!(page.status, 200);
        assert_eq!(page.body, INDEX_HTML.as_bytes());
        assert_eq!(
            header_of(&page, "Content-Security-Policy"),
            Some(CONTENT_SECURITY_POLICY)
        );
        assert_eq!(header_of(&page, "X-Content-Type-Options"), Some("nosniff"));

        let files = engine.respond(&request(Method::Get, "/api/files", &[], ""));
        let listed: serde_json::Value = serde_json::from_slice(&files.body).unwrap();
        assert_eq!(listed["files"], json!([]));

        // The page's own calls carry its origin, and a POST is JSON.
        let json = ("Content-Type", "application/json");
        let vote = &roll_vote(&[
            (0.125, "detected", None, true),
            (0.25, "detected", None, false),
        ]);
        let own = [json, ("Origin", APP_ORIGIN)];
        let ask_vote = |engine: &mut Engine, body: &str| {
            let voted = engine.respond(&request(Method::Post, "/api/roll/vote", &own, body));
            assert_eq!(voted.status, 200);
            serde_json::from_slice::<serde_json::Value>(&voted.body).unwrap()
        };
        // Each frame gets the roll's base at its own exposure, and is compared with that.
        let voted = ask_vote(&mut engine, vote);
        assert_bases(&voted, &[[0.5, 0.375, 0.25], [1.0, 0.75, 0.5]]);
        assert_eq!(voted["differences"][0], json!(null));
        assert_eq!(voted["differences"][1][1], json!(-0.5));
        // With no clear film among the frames that count, the base is no darker than their
        // thinnest film, and no frame is flagged: each one's own base is a guess.
        let thin = Some([0.75, 0.5, 0.5]);
        let floor = roll_vote(&[
            (0.125, "unsure", thin, true),
            (0.25, "detected", None, false),
        ]);
        let voted = ask_vote(&mut engine, &floor);
        assert_bases(&voted, &[[0.75, 0.5, 0.5], [1.5, 1.0, 1.0]]);
        assert_eq!(voted["differences"], json!([null, null]));
        // A frame that doesn't count sets no floor.
        let left_out = roll_vote(&[(0.125, "unsure", None, true), (0.25, "unsure", thin, false)]);
        let voted = ask_vote(&mut engine, &left_out);
        assert_bases(&voted, &[[0.5, 0.375, 0.25], [1.0, 0.75, 0.5]]);
        // A vote for each reading.
        let short = vote.replace("[true,false]", "[true]");
        assert_ne!(&short, vote);
        let refused = engine.respond(&request(Method::Post, "/api/roll/vote", &own, &short));
        assert_eq!(refused.status, 400);
        let other = [json, ("Origin", "https://evil.example")];
        let refused = engine.respond(&request(Method::Post, "/api/roll/vote", &other, vote));
        assert_eq!(refused.status, 403);
        let form = engine.respond(&request(Method::Post, "/api/roll/vote", &[], vote));
        assert_eq!(form.status, 403);

        // A frame's DNG is found once it's there, and a frame without one is left out.
        std::fs::write(dir.join("a.NEF"), b"raw").unwrap();
        std::fs::write(dir.join("b.NEF"), b"raw").unwrap();
        std::fs::create_dir_all(dir.join("positives")).unwrap();
        std::fs::write(dir.join("positives/a-positive.dng"), b"dng").unwrap();
        let both = r#"{"files":["a.NEF","b.NEF"]}"#;
        let found = engine.respond(&request(Method::Post, "/api/positives", &own, both));
        let found: serde_json::Value = serde_json::from_slice(&found.body).unwrap();
        let paths = found["paths"].as_array().unwrap();
        assert_eq!(paths.len(), 1);
        assert!(paths[0]
            .as_str()
            .unwrap()
            .ends_with("positives/a-positive.dng"));
        // A name that isn't a frame of the folder, or leads out of it, finds nothing.
        let other = r#"{"files":["../a.NEF","gone.NEF","a.NEF"]}"#;
        let found = engine.respond(&request(Method::Post, "/api/positives", &own, other));
        let found: serde_json::Value = serde_json::from_slice(&found.body).unwrap();
        assert_eq!(found["paths"].as_array().unwrap().len(), 1);

        // Frames a save was cut short before are listed until they're let go: by a Stop, or
        // by the page when its offer is turned down. Stopping for later keeps them.
        let left = ["a.NEF".to_string(), "b.NEF".to_string()];
        let unfinished = |engine: &mut Engine| {
            let files = engine.respond(&request(Method::Get, "/api/files", &[], ""));
            let files: serde_json::Value = serde_json::from_slice(&files.body).unwrap();
            files["unfinished"].clone()
        };
        let post = |engine: &mut Engine, url: &str, body: &str| {
            engine
                .respond(&request(Method::Post, url, &own, body))
                .status
        };
        engine.state.folder.saving_starts(&left);
        assert_eq!(unfinished(&mut engine), json!(["a.NEF", "b.NEF"]));
        assert_eq!(
            post(&mut engine, "/api/export/cancel", r#"{"later":true}"#),
            200
        );
        assert_eq!(unfinished(&mut engine), json!(["a.NEF", "b.NEF"]));
        assert_eq!(post(&mut engine, "/api/export/cancel", "{}"), 200);
        assert_eq!(unfinished(&mut engine), json!([]));
        engine.state.folder.saving_starts(&left);
        assert_eq!(post(&mut engine, "/api/export/forget", "{}"), 200);
        assert_eq!(unfinished(&mut engine), json!([]));
        // A Stop still stops work when its recovery list can't be cleared.
        let blocked = dir.join("positives/.reversal-saving.json");
        std::fs::create_dir(&blocked).unwrap();
        assert_eq!(post(&mut engine, "/api/export/cancel", "{}"), 200);
        assert!(engine.state.batch.status()["issues"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Could not clear"));
        assert_eq!(post(&mut engine, "/api/export/forget", "{}"), 500);
        std::fs::remove_dir(blocked).unwrap();
        // A save that gets through its frames leaves no list, also when every frame fails:
        // these aren't raw files.
        assert_eq!(post(&mut engine, "/api/export", both), 200);
        for _ in 0..500 {
            if !engine.state.batch.is_running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!engine.state.batch.is_running());
        assert_eq!(unfinished(&mut engine), json!([]));
        assert!(!dir.join("positives/.reversal-saving.json").exists());

        // Mistakes come back as JSON, not as a panic: a bad body, a path or a method unknown.
        let bad = engine.respond(&request(Method::Post, "/api/roll/vote", &own, "{"));
        assert_eq!(bad.status, 400);
        let missing = engine.respond(&request(Method::Get, "/api/nothing", &[], ""));
        assert_eq!(missing.status, 404);
        assert_eq!(
            header_of(&missing, "Content-Type"),
            Some("application/json")
        );
        let put = engine.respond(&request(Method::Other, "/api/files", &[], ""));
        assert_eq!(put.status, 404);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_frames_thumbnail_comes_from_what_is_at_hand() {
        let dir = std::env::temp_dir().join(format!("reversal-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("positives")).unwrap();
        for name in ["a.NEF", "b.NEF"] {
            std::fs::write(dir.join(name), b"raw").unwrap();
        }
        let mut engine = Engine::open(dir.clone(), None).unwrap();
        // Asked again while another test decodes, as a page would: a frame with nothing of
        // its own gets its scan's embedded preview, which doesn't wait for a decode to end.
        let thumb = |engine: &mut Engine, file: &str| loop {
            let url = format!("/api/thumb?file={file}");
            let response = engine.respond(&request(Method::Get, &url, &[], ""));
            if response.status != 503 {
                break response;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let is_jpeg = |response: &Response| {
            response.status == 200
                && header_of(response, "Content-Type") == Some("image/jpeg")
                && header_of(response, "Cache-Control") == Some("no-store")
                && response.body.starts_with(&[0xff, 0xd8])
        };

        // A frame that was never opened or saved, whose scan embeds no preview, has none, and
        // its scan isn't decoded for one: these scans couldn't be.
        assert_eq!(thumb(&mut engine, "a.NEF").status, 404);
        // Only the folder's frames are looked at.
        assert_eq!(thumb(&mut engine, "../a.NEF").status, 404);
        assert_eq!(thumb(&mut engine, "positives/a-positive.dng").status, 404);
        let unnamed = engine.respond(&request(Method::Get, "/api/thumb", &[], ""));
        assert_eq!(unnamed.status, 400);

        // A saved frame shows its DNG's own thumbnail.
        let mut picture = Rgb32::new(320, 200);
        for (i, v) in picture.data.iter_mut().enumerate() {
            *v = 0.05 + (i % 89) as f32 / 100.0;
        }
        let auto = Settings::new(
            invert::estimate_on(&picture, &Hints::default()),
            Adjust::default(),
        );
        let (profile, extra_profiles) = reversal_core::profiles(&auto);
        let opts = dng::DngOptions {
            compression: dng::Compression::None,
            profile,
            extra_profiles,
            xmp: None,
            software: "test",
        };
        dng::write(&dir.join("positives/a-positive.dng"), &picture, &opts).unwrap();
        assert!(is_jpeg(&thumb(&mut engine, "a.NEF")));

        // An open frame is shown as its settings stand.
        let open = |engine: &mut Engine| {
            let (small, auto) = (picture.clone(), auto.clone());
            let loaded = Loaded { small, auto };
            engine.state.cache.insert("b.NEF".to_string(), loaded);
        };
        open(&mut engine);
        let first = thumb(&mut engine, "b.NEF");
        assert!(is_jpeg(&first));
        // Let go of, it keeps the thumbnail it had.
        engine.trim();
        assert!(engine.state.cache.is_empty());
        assert_eq!(thumb(&mut engine, "b.NEF").body, first.body);
        // Until its settings change: the old picture would no longer be true.
        let mut darker = auto.clone();
        darker.adjust.exposure = -2.0;
        engine.state.folder.save_settings("b.NEF", &darker).unwrap();
        assert_eq!(thumb(&mut engine, "b.NEF").status, 404);
        // Open again, it shows them.
        open(&mut engine);
        let second = thumb(&mut engine, "b.NEF");
        assert!(is_jpeg(&second) && second.body != first.body);

        // A cached scan must not open with defaults while its folder is offline.
        let away = dir.with_extension("offline");
        std::fs::rename(&dir, &away).unwrap();
        let load = request(Method::Get, "/api/load?file=b.NEF", &[], "");
        let offline = engine.respond(&load);
        std::fs::rename(&away, &dir).unwrap();
        assert_eq!(offline.status, 500);
        let back: serde_json::Value = serde_json::from_slice(&engine.respond(&load).body).unwrap();
        assert_eq!(back["settings"]["adjust"]["exposure"], -2.0);

        // A frame with nothing of its own shows the preview its scan embeds: here a DNG that
        // carries a small picture.
        dng::write(&dir.join("c.dng"), &picture, &opts).unwrap();
        let embedded = thumb(&mut engine, "c.dng");
        assert!(is_jpeg(&embedded));
        // It's kept, and given up on a memory warning, to be read again.
        assert!(engine.state.embedded.contains_key("c.dng"));
        assert_eq!(thumb(&mut engine, "c.dng").body, embedded.body);
        engine.trim();
        assert!(engine.state.embedded.is_empty());
        assert_eq!(thumb(&mut engine, "c.dng").body, embedded.body);
        // A scan replaced under its name doesn't keep the old one's picture.
        std::fs::write(dir.join("c.dng"), b"raw").unwrap();
        assert_eq!(thumb(&mut engine, "c.dng").status, 404);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn adjustments_are_copied_to_the_frames_named() {
        let dir = std::env::temp_dir().join(format!("reversal-copy-route-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.NEF", "b.NEF"] {
            std::fs::write(dir.join(name), b"raw").unwrap();
        }
        let mut engine = Engine::open(dir.clone(), None).unwrap();
        let own = [("Content-Type", "application/json")];
        let mut copy = |files: serde_json::Value| {
            let body = json!({ "adjust": { "exposure": 25.0, "tint": -10.0 }, "color": true, "files": files });
            engine.respond(&request(
                Method::Post,
                "/api/adjust/copy",
                &own,
                &body.to_string(),
            ))
        };
        // Only the folder's frames, and all of them or none.
        let missing = copy(json!(["b.NEF", "c.NEF"]));
        assert_eq!(missing.status, 404);
        let answer: serde_json::Value = serde_json::from_slice(&missing.body).unwrap();
        assert_eq!(answer["file"], "c.NEF");
        assert!(!dir.join("positives/b.NEF.reversal.json").exists());
        // No frames is nothing to do, and no folder is made for it.
        let none = copy(json!([]));
        let answer: serde_json::Value = serde_json::from_slice(&none.body).unwrap();
        assert_eq!((none.status, answer), (200, json!({ "copied": 0 })));
        assert!(!dir.join("positives").exists());

        let copied = copy(json!(["b.NEF"]));
        assert_eq!(copied.status, 200);
        let answer: serde_json::Value = serde_json::from_slice(&copied.body).unwrap();
        assert_eq!(answer, json!({ "copied": 1 }));
        let sidecar = std::fs::read(dir.join("positives/b.NEF.reversal.json")).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&sidecar).unwrap();
        assert_eq!(saved["adjust"]["exposure"], json!(25.0));
        assert_eq!(saved["adjust"]["tint"], json!(-10.0));
        let blocked = dir.join("positives/a.NEF.reversal.json");
        std::fs::create_dir(&blocked).unwrap();
        let failed = copy(json!(["a.NEF", "b.NEF"]));
        assert_eq!(failed.status, 500);
        let answer: serde_json::Value = serde_json::from_slice(&failed.body).unwrap();
        assert_eq!(answer["file"], "a.NEF");
        assert_eq!(answer["copied"], 0);
        assert!(answer["error"].is_string());
        std::fs::remove_dir(blocked).unwrap();
        // The frame it came from isn't touched, and the list shows the other as edited.
        assert!(!dir.join("positives/a.NEF.reversal.json").exists());
        let listed = engine.respond(&request(Method::Get, "/api/files", &[], ""));
        let listed: serde_json::Value = serde_json::from_slice(&listed.body).unwrap();
        assert_eq!(listed["files"][0]["edited"], json!(false));
        assert_eq!(listed["files"][1]["edited"], json!(true));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// One exchange with the server over a socket: (status line, headers and body).
    fn exchange(port: u16, request: &[u8]) -> String {
        use std::io::Write;
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        // The server may answer and close before it has read all of a body that's too large.
        let _ = stream.write_all(request);
        let mut reply = Vec::new();
        let _ = stream.read_to_end(&mut reply);
        String::from_utf8_lossy(&reply).into_owned()
    }

    #[test]
    fn the_server_carries_requests_and_answers_across_http() {
        let dir = std::env::temp_dir().join(format!("reversal-http-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (server, mut state, port) = bind(dir.clone(), 0).unwrap();
        let server = Arc::new(server);
        let serving = server.clone();
        let thread = std::thread::spawn(move || state.run(&serving));
        let host = format!("Host: 127.0.0.1:{port}\r\nConnection: close\r\n");

        let version = exchange(
            port,
            format!("GET /api/version HTTP/1.1\r\n{host}\r\n").as_bytes(),
        );
        assert!(version.starts_with("HTTP/1.1 200"), "{version}");
        assert!(version.contains("Content-Type: application/json"));
        assert!(version.contains("X-Content-Type-Options: nosniff"));
        assert!(version.contains(env!("CARGO_PKG_VERSION")));

        // A POST's headers and body arrive, and an error keeps its status and JSON shape.
        let post = |body: &[u8]| {
            let head = format!(
                "POST /api/roll/vote HTTP/1.1\r\n{host}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            exchange(port, &[head.as_bytes(), body].concat())
        };
        let voted = post(roll_vote(&[(0.125, "detected", None, true)]).as_bytes());
        assert!(voted.starts_with("HTTP/1.1 200"), "{voted}");
        assert!(voted.contains("bases"));
        let empty = post(roll_vote(&[(0.125, "detected", None, false)]).as_bytes());
        assert!(empty.starts_with("HTTP/1.1 400"), "{empty}");
        assert!(empty.contains(r#"{"error":"select at least one frame"}"#));
        let large = post(&vec![b' '; MAX_BODY_BYTES + 1]);
        assert!(large.starts_with("HTTP/1.1 413"), "{large}");

        server.unblock();
        thread.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn listing_distinguishes_an_unavailable_folder_from_an_empty_one() {
        let dir = std::env::temp_dir().join(format!("reversal-list-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut engine = Engine::open(dir.clone(), None).unwrap();
        let files = request(Method::Get, "/api/files", &[], "");
        std::fs::remove_dir(&dir).unwrap();
        let failed = engine.respond(&files);
        assert_eq!(failed.status, 500);
        let body: serde_json::Value = serde_json::from_slice(&failed.body).unwrap();
        assert!(body.get("files").is_none());
        assert_ne!(body["reason"], "Permission denied");

        std::fs::create_dir(&dir).unwrap();
        let empty = engine.respond(&files);
        assert_eq!(empty.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&empty.body).unwrap();
        assert_eq!(body["files"], json!([]));
        std::fs::write(dir.join("a.NEF"), b"raw").unwrap();
        let listed = engine.respond(&files);
        let body: serde_json::Value = serde_json::from_slice(&listed.body).unwrap();
        assert_eq!(body["files"][0]["name"], "a.NEF");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_stays_available_while_detail_waits_after_a_memory_warning() {
        use crate::pipeline::tests::{a_shot, scan_recording};

        let dir = std::env::temp_dir().join(format!("reversal-trim-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        scan_recording(&dir.join("a.dng"), a_shot());
        let mut engine = Engine::open(dir.clone(), None).unwrap();
        let settings = engine.state.ensure_loaded("a.dng").unwrap().auto.clone();
        let job = DetailJob {
            file: "a.dng".into(),
            settings,
            full: false,
            negative: false,
            part: NRect::FULL,
            pixels: 64,
        };
        engine.trim();
        let state = &mut engine.state;
        let paused = state.detail(&job).unwrap();
        assert_eq!(paused.status, 503);
        let seconds: u64 = header_of(&paused, "Retry-After").unwrap().parse().unwrap();
        assert!((1..=DETAIL_REST.as_secs()).contains(&seconds));
        let preview = state
            .preview(&Job {
                file: job.file.clone(),
                settings: job.settings.clone(),
                full: false,
                negative: false,
            })
            .unwrap();
        assert_eq!(preview.status, 200);
        assert!(state.detail.is_none());
        state.trimmed = Some(Instant::now() - DETAIL_REST);
        assert_eq!(state.detail(&job).unwrap().status, 200);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Two matched frames, one still using Roll and one switched back to Detect.
    /// The sample stored under Roll belongs to the first frame.
    fn older_match(state: &mut State) {
        for file in ["a.dng", "b.dng"] {
            let mut frame = state.ensure_loaded(file).unwrap().auto.clone();
            frame.adjust.exposure = 17.0;
            frame.adjust.crop = Some(NRect::centered(0.7));
            frame.model = invert::MODEL_VERSION - 1;
            let rgb = [0.7, 0.6, 0.5];
            let custom = (file == "a.dng").then(|| NRect::centered(0.3));
            frame.roll = Some(invert::RollMatch { rgb, custom });
            if file == "a.dng" {
                frame.hints.base_rgb = Some(rgb);
            }
            state.folder.save_settings(file, &frame).unwrap();
        }
    }

    #[test]
    fn refresh_cannot_lock_an_editor_and_reopening_checks_the_remaining_values() {
        use crate::pipeline::tests::{a_shot, scan_recording};
        let dir = std::env::temp_dir().join(format!("reversal-refresh-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let files = ["a.dng", "b.dng"];
        for file in files {
            scan_recording(&dir.join(file), a_shot());
        }
        let mut engine = Engine::open(dir.clone(), None).unwrap();
        let folder = engine.state.folder.clone();
        let list = request(Method::Get, "/api/files", &[], "");
        let load = request(Method::Get, "/api/load?file=a.dng", &[], "");
        let listed = |engine: &mut Engine| {
            let response = engine.respond(&list);
            assert_eq!(response.status, 200);
            serde_json::from_slice::<serde_json::Value>(&response.body).unwrap()
        };
        assert!(listed(&mut engine)["migration"].is_null());

        // A second page lists the folder between the frame writes and the roll record.
        older_match(&mut engine.state);
        let batch = engine.state.batch.clone();
        let (finish, wait) = std::sync::mpsc::channel();
        batch
            .start_then(
                "roll",
                vec!["a.dng".into()],
                1,
                |_| Ok(Done::default()),
                move || {
                    wait.recv().unwrap();
                    None
                },
            )
            .unwrap();
        assert!(listed(&mut engine)["migration"].is_null());
        let readings = files.map(|file| folder.read_roll_base(file, None).unwrap());
        let record = MatchSettings::new(&readings, &[false, true], &[[0.7, 0.6, 0.5]; 2]);
        std::fs::write(
            dir.join("positives/roll.reversal.json"),
            serde_json::to_vec(&record).unwrap(),
        )
        .unwrap();
        finish.send(()).unwrap();
        while batch.is_running() {
            std::thread::yield_now();
        }
        assert_eq!(engine.respond(&load).status, 200);

        // A save refreshes the list after the reference scan has been moved away.
        std::fs::remove_file(dir.join("b.dng")).unwrap();
        assert!(listed(&mut engine)["migration"].is_null());
        let mut frame: serde_json::Value =
            serde_json::from_slice(&engine.respond(&load).body).unwrap();
        frame["settings"]["adjust"]["exposure"] = json!(33);
        let edit = json!({"file":"a.dng","settings":frame["settings"]});
        let headers = [("Content-Type", "application/json")];
        assert_eq!(
            engine
                .respond(&request(
                    Method::Post,
                    "/api/settings",
                    &headers,
                    &edit.to_string()
                ))
                .status,
            200
        );
        let mut reopened = Engine::open(dir.clone(), None).unwrap();
        assert!(listed(&mut reopened)["migration"].is_null());
        let mut saved: Settings =
            serde_json::from_slice(&folder.read_sidecar("a.dng").unwrap().unwrap()).unwrap();
        assert_eq!(saved.adjust.exposure, 33.0);

        // An older build rematches the same name without replacing the roll record.
        saved.model = invert::MODEL_VERSION - 1;
        saved.roll.as_mut().unwrap().rgb = [0.2; 3];
        saved.hints.base_rgb = Some([0.2; 3]);
        folder.save_settings("a.dng", &saved).unwrap();
        assert!(listed(&mut reopened)["migration"].is_null());
        let mut next = Engine::open(dir.clone(), None).unwrap();
        assert_eq!(listed(&mut next)["migration"]["reason"], "incomplete");
        assert_eq!(next.respond(&load).status, 409);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migration_precedes_loading_editing_and_resuming_a_save() {
        use crate::pipeline::tests::{a_shot, scan_recording};
        let dir = std::env::temp_dir().join(format!("reversal-migration-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        for file in ["a.dng", "b.dng"] {
            scan_recording(&dir.join(file), a_shot());
        }
        let mut engine = Engine::open(dir.clone(), None).unwrap();
        older_match(&mut engine.state);
        let folder = engine.state.folder.clone();
        let before = folder.read_sidecar("a.dng").unwrap();
        folder.saving_starts(&["b.dng".into()]);
        let headers = [("Content-Type", "application/json")];
        for (method, path) in [
            (Method::Get, "/api/load?file=a.dng"),
            (Method::Post, "/api/export"),
            (Method::Post, "/api/settings"),
            (Method::Post, "/api/adjust/copy"),
            (Method::Post, "/api/roll/reset"),
        ] {
            let res = engine.respond(&request(method, path, &headers, r#"{"files":["a.dng"]}"#));
            assert_eq!(res.status, 409, "{path}");
        }
        assert_eq!(folder.read_sidecar("a.dng").unwrap(), before);
        assert!(folder.match_record().unwrap().is_none());
        assert_eq!(folder.listing().unwrap().unfinished_save(), ["b.dng"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    fn run_page_test(script: &str) -> PathBuf {
        use crate::pipeline::tests::{a_shot, scan_recording};

        let dir =
            std::env::temp_dir().join(format!("reversal-page-{script}-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        for file in ["a.dng", "b.dng"] {
            scan_recording(&dir.join(file), a_shot());
        }
        if script.starts_with("roll") {
            scan_recording(&dir.join("c.dng"), a_shot());
        }
        let (server, mut state, port) = bind(dir.clone(), 0).unwrap();
        if script.starts_with("roll-update") {
            older_match(&mut state);
            if script == "roll-update-reset" {
                std::fs::remove_file(state.folder.sidecar("b.dng")).unwrap();
                std::fs::create_dir(state.folder.sidecar("c.dng")).unwrap();
            } else if script == "roll-update-damaged" {
                std::fs::write(dir.join("b.dng"), b"broken scan").unwrap();
            } else if script == "roll-update-repeat" {
                let mut readings =
                    ["a.dng", "b.dng"].map(|file| state.folder.read_roll_base(file, None).unwrap());
                // The original reference used a different sample and angle.
                readings[1].sample.custom = Some(NRect::centered(0.5));
                readings[1].sample.straighten = 2.0;
                let mut record = json!(MatchSettings::new(
                    &readings,
                    &[false, true],
                    &[[0.7, 0.6, 0.5]; 2]
                ));
                record["version"] = json!(0);
                std::fs::write(dir.join("positives/roll.reversal.json"), record.to_string())
                    .unwrap();
            } else {
                state.folder.saving_starts(&["b.dng".into()]);
            }
        } else if script == "roll-refused" {
            std::fs::create_dir_all(state.folder.sidecar("b.dng")).unwrap();
        } else if script == "copy" {
            scan_recording(&dir.join("c.dng"), a_shot());
        } else if script == "interrupted" {
            state.folder.saving_starts(&["b.dng".to_string()]);
        } else if script == "settings" {
            std::fs::create_dir_all(state.folder.sidecar("b.dng")).unwrap();
            std::fs::write(state.folder.sidecar("a.dng"), b"broken settings").unwrap();
        } else if script == "older" {
            for file in ["a.dng", "b.dng"] {
                let mut old = state.ensure_loaded(file).unwrap().auto.clone();
                old.model = invert::MODEL_VERSION - 1;
                old.adjust.exposure = 10.0;
                state.folder.save_settings(file, &old).unwrap();
            }
        }
        let server = Arc::new(server);
        let serving = server.clone();
        let thread = std::thread::spawn(move || state.run(&serving));
        let result = std::process::Command::new("swift")
            .arg("tests/PageTest.swift")
            .arg(format!("tests/{script}.js"))
            .arg(format!("http://127.0.0.1:{port}/"))
            .arg(if script == "phone" || script.starts_with("roll-update") {
                "393"
            } else {
                "1280"
            }) // the page's width
            .status();
        server.unblock();
        thread.join().unwrap();
        assert!(result.unwrap().success());
        dir
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn copying_develop_settings_confirms_scope_and_leaves_undo_on_the_source() {
        let dir = run_page_test("copy");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn listing_retries_in_place_and_preserves_the_open_frame_on_refresh() {
        let dir = run_page_test("listing");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn preview_failures_retry_with_the_current_edits_and_detail_recovers_silently() {
        let dir = run_page_test("preview");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn comparing_the_scan_and_the_undeveloped_positive_keeps_the_edits() {
        let dir = run_page_test("comparison");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn drawing_and_adjusting_a_sample_waits_for_confirmation() {
        let dir = run_page_test("areas");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn show_areas_from_a_message_goes_on_to_setup_on_a_phone() {
        let dir = run_page_test("phone");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn older_develop_settings_warn_once_per_frame_until_edited() {
        let dir = run_page_test("older");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn invalid_settings_allow_edits_but_inaccessible_settings_require_retry() {
        let dir = run_page_test("settings");
        let folder = Folder::new(dir.clone());
        let path = folder.sidecar("a.dng");
        assert_eq!(
            std::fs::read(path.with_extension("json.bak")).unwrap(),
            b"broken settings"
        );
        let saved: Settings = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(saved.adjust.exposure, 25.0);
        assert!(folder.sidecar("b.dng").is_dir());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn retry_saves_the_latest_settings_before_switching_frames() {
        let dir = run_page_test("retry");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn save_offers_stop_only_while_frames_are_queued() {
        let dir = run_page_test("progress");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_interrupted_save_can_be_hidden_resumed_or_canceled() {
        let dir = run_page_test("interrupted");
        let folder = Folder::new(dir.clone());
        assert!(!folder.output_path("a.dng").exists());
        assert!(folder.output_path("b.dng").exists());
        assert!(folder.listing().unwrap().unfinished_save().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_roll_request_starts_work_once_and_a_late_stop_leaves_other_work_alone() {
        use crate::pipeline::tests::{a_shot, scan_recording};

        let dir = std::env::temp_dir().join(format!("reversal-roll-id-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        for file in ["a.dng", "b.dng"] {
            scan_recording(&dir.join(file), a_shot());
        }
        let mut engine = Engine::open(dir.clone(), None).unwrap();
        let own = [("Content-Type", "application/json")];
        let mut ask = |method, url, body: &str| {
            let response = engine.respond(&request(method, url, &own, body));
            let status = serde_json::from_slice::<serde_json::Value>(&response.body).unwrap();
            (response.status, status, engine.state.batch.clone())
        };
        let read = r#"{"files":["a.dng","b.dng"],"id":"first"}"#;
        let (_, started, batch) = ask(Method::Post, "/api/roll", read);
        assert_eq!(started["id"], "first");
        while batch.is_running() {
            std::thread::yield_now();
        }
        let (_, again, _) = ask(Method::Post, "/api/roll", read);
        assert!(again["done"] == 2 && again["running"] == false);
        assert_eq!(ask(Method::Get, "/api/roll/readings?id=first", "").0, 200);

        let (release, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let work = move |_: &str| {
            let _ = lock(&gate).recv();
            Ok(Done::default())
        };
        let files = vec!["a.dng".to_string(), "b.dng".to_string()];
        batch.start_then("roll", files, 1, work, || None).unwrap();
        batch.set_id("second".to_string());
        let stop = |id| format!(r#"{{"later":true,"id":"{id}"}}"#);
        let (_, late, _) = ask(Method::Post, "/api/export/cancel", &stop("first"));
        assert_eq!(late["canceled"], false);
        assert_eq!(ask(Method::Get, "/api/roll/readings?id=first", "").0, 409);
        let (_, stopped, _) = ask(Method::Post, "/api/export/cancel", &stop("second"));
        assert_eq!(stopped["canceled"], true);
        drop(release);
        while batch.is_running() {
            std::thread::yield_now();
        }

        // Neither work given up on nor work that ended before the latest starts any more.
        ask(Method::Post, "/api/export/cancel", &stop("third"));
        for (id, answer) in [
            ("third", 409),
            ("fourth", 200),
            ("fifth", 200),
            ("fourth", 409),
        ] {
            let body = read.replace("first", id);
            assert_eq!(ask(Method::Post, "/api/roll", &body).0, answer, "{id}");
            while batch.is_running() {
                std::thread::yield_now();
            }
        }
        assert_eq!(batch.status()["id"], "fifth");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migrating_skips_inaccessible_settings_and_checks_them_if_access_returns() {
        use crate::pipeline::tests::{a_shot, scan_recording};

        let dir = std::env::temp_dir().join(format!("reversal-roll-access-{}", std::process::id()));
        for reset in [true, false] {
            std::fs::create_dir(&dir).unwrap();
            for file in ["a.dng", "b.dng", "c.dng"] {
                scan_recording(&dir.join(file), a_shot());
            }
            let mut engine = Engine::open(dir.clone(), None).unwrap();
            let state = &mut engine.state;
            older_match(state);
            let folder = state.folder.clone();
            let blocked = folder.sidecar("c.dng");
            std::fs::create_dir(&blocked).unwrap();
            let stale = folder.read_sidecar("a.dng").unwrap().unwrap();
            state.files().unwrap();
            let Some(Migration::FilmBase(step)) = state.opening.pending() else {
                panic!("missing update");
            };
            assert_eq!(step.files, ["a.dng", "b.dng"]);
            let vote = (!reset).then(|| RollVote {
                readings: step
                    .files
                    .iter()
                    .map(|name| folder.read_roll_base(name, None).unwrap())
                    .collect(),
                voters: vec![true, false],
                request: RollRequest {
                    migrating: true,
                    ..Default::default()
                },
            });
            state.change_roll(vote).unwrap();
            while state.batch.is_running() {
                std::thread::yield_now();
            }
            assert_eq!(state.batch.status()["failed"], 0);
            assert_eq!(state.batch.status()["total"], 2);
            assert!(blocked.is_dir());
            state.files().unwrap();
            assert!(matches!(state.opening, Opening::Ready));
            assert_eq!(folder.match_record().unwrap().is_none(), reset);
            assert_eq!(state.load("a.dng").unwrap().status, 200);
            assert!(folder.export_frame("b.dng").is_ok());
            assert!(folder.export_frame("c.dng").is_err());

            // Restored settings with an unchecked match cannot silently enter a conversion.
            std::fs::remove_dir(&blocked).unwrap();
            std::fs::write(&blocked, &stale).unwrap();
            assert_eq!(state.load("c.dng").unwrap().status, 500);
            assert!(folder.export_frame("c.dng").unwrap_err().contains("Reopen"));
            assert_eq!(std::fs::read(&blocked).unwrap(), stale);
            assert_eq!(state.load("a.dng").unwrap().status, 200);
            let mut reopened = Engine::open(dir.clone(), None).unwrap();
            reopened.state.files().unwrap();
            assert!(reopened.state.opening.pending().is_some());

            // Ordinary settings can be retried immediately, without reopening the roll.
            std::fs::write(&blocked, br#"{"adjust":{"exposure":22}}"#).unwrap();
            let response = state.load("c.dng").unwrap();
            assert_eq!(response.status, 200);
            let frame: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
            assert_eq!(frame["settings"]["adjust"]["exposure"], 22.0);
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn a_roll_change_fails_on_unreadable_settings_instead_of_skipping_the_frame() {
        use crate::pipeline::tests::{a_shot, scan_recording};

        let dir = std::env::temp_dir().join(format!("reversal-roll-skip-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let files = ["a.dng", "b.dng", "c.dng"];
        for file in files {
            scan_recording(&dir.join(file), a_shot());
        }
        let mut engine = Engine::open(dir.clone(), None).unwrap();
        let state = &mut engine.state;
        let vote = |state: &State, files: &[&str]| {
            let read = |file: &&str| state.folder.read_roll_base(file, None).unwrap();
            Some(RollVote {
                readings: files.iter().map(read).collect(),
                voters: vec![true; files.len()],
                request: RollRequest::default(),
            })
        };
        let finished = |state: &mut State, vote| {
            state.change_roll(vote).unwrap();
            while state.batch.is_running() {
                std::thread::yield_now();
            }
            state.batch.status()
        };
        let all = vote(state, &files);
        assert_eq!(finished(state, all)["issues"], json!([]));
        let record = state.folder.match_record().unwrap().unwrap();
        state.files().unwrap();
        assert!(matches!(state.opening, Opening::Ready));
        let sidecar = state.folder.sidecar("b.dng");
        let matched = std::fs::read(&sidecar).unwrap();
        std::fs::remove_file(&sidecar).unwrap();
        std::fs::create_dir(&sidecar).unwrap();
        let others = vote(state, &["a.dng", "c.dng"]);
        for change in [others, None] {
            let before = std::fs::read(state.folder.sidecar("a.dng")).unwrap();
            let status = finished(state, change);
            assert_eq!(status["failed"], 1);
            assert_eq!(status["issues"][0]["file"], "b.dng");
            let after = std::fs::read(state.folder.sidecar("a.dng")).unwrap();
            assert_eq!(before, after);
            assert_eq!(state.folder.match_record().unwrap().unwrap(), record);
        }
        std::fs::remove_dir(&sidecar).unwrap();
        std::fs::write(&sidecar, matched).unwrap();
        assert_eq!(finished(state, None)["issues"], json!([]));
        let listing = state.folder.listing().unwrap();
        assert!(files
            .iter()
            .all(|file| listing.frame_state(file).matched.is_none()));
        assert!(state.folder.match_record().unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn legacy_match_reviews_only_its_original_frames() {
        let dir = run_page_test("roll-update");
        let folder = Folder::new(dir.clone());
        let record: serde_json::Value =
            serde_json::from_slice(&folder.match_record().unwrap().unwrap()).unwrap();
        assert_eq!(record["frames"]["a.dng"]["reference"], true);
        assert_eq!(record["frames"]["b.dng"]["reference"], false);
        assert!(folder.read_sidecar("c.dng").unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_unreadable_scan_does_not_prevent_resetting_a_legacy_roll() {
        let dir = run_page_test("roll-update-damaged");
        let folder = Folder::new(dir.clone());
        let bytes = folder.read_sidecar("b.dng").unwrap().unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(saved["roll"].is_null() && saved["estimate"].is_null());
        assert_eq!(saved["adjust"]["exposure"], 17.0);
        assert!(saved["adjust"]["crop"].is_object());
        assert_eq!(std::fs::read(dir.join("b.dng")).unwrap(), b"broken scan");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn one_remaining_match_can_be_reset_on_open() {
        let dir = run_page_test("roll-update-reset");
        let folder = Folder::new(dir.clone());
        assert!(folder.match_record().unwrap().is_none());
        assert!(folder
            .listing()
            .unwrap()
            .frame_state("a.dng")
            .matched
            .is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn repeat_uses_saved_references_and_keeps_later_choices() {
        let dir = run_page_test("roll-update-repeat");
        let folder = Folder::new(dir.clone());
        let record: serde_json::Value =
            serde_json::from_slice(&folder.match_record().unwrap().unwrap()).unwrap();
        assert_eq!(record["frames"]["b.dng"]["sample"]["straighten"], 2.0);
        assert_eq!(record["frames"]["b.dng"]["reference"], true);
        assert_eq!(record["frames"]["a.dng"]["reference"], false);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_refused_match_leaves_the_settings_on_disk() {
        let dir = run_page_test("roll-refused");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_matched_frame_can_switch_between_its_own_film_base_and_the_rolls() {
        let dir = run_page_test("roll");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn matching_again_or_resetting_a_roll_preserves_local_choices() {
        let dir = run_page_test("roll-reset");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn matching_a_roll_recovers_from_lost_requests() {
        let dir = run_page_test("roll-recovery");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_save_about_to_start_keeps_a_match_waiting() {
        let dir = run_page_test("roll-save");
        assert!(Folder::new(dir.clone()).output_path("a.dng").is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_page_reloaded_during_a_match_keeps_the_frame_locked() {
        let dir = run_page_test("roll-reload");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn undo_during_autosave_reaches_the_sidecar_and_export() {
        let dir = run_page_test("history");
        let folder = Folder::new(dir.clone());
        let sidecar = folder.sidecar("a.dng");
        for path in [sidecar.clone(), sidecar.with_extension("in-dng.json")] {
            let bytes = std::fs::read(path).unwrap();
            let settings: Settings = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(settings.adjust.exposure, 0.0);
        }
        let dng = std::fs::read(folder.output_path("a.dng")).unwrap();
        assert!(String::from_utf8_lossy(&dng).contains("&quot;exposure&quot;:0.0,"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_page_keeps_its_code_in_files_so_the_policy_holds() {
        // No inline script or style: the policy would block it, silently in a user's browser.
        assert_eq!(INDEX_HTML.matches("<script").count(), 1);
        assert!(INDEX_HTML.contains(r#"<script src="/app.js"></script>"#));
        assert!(INDEX_HTML.contains(r#"<link rel="stylesheet" href="/style.css">"#));
        assert!(!INDEX_HTML.contains("<style"));
        for text in [INDEX_HTML, APP_JS] {
            assert!(!text.contains("style=\""), "inline style attribute");
            // Event handler attributes, such as onclick="...".
            let handler = text.split(" on").skip(1).any(|rest| {
                let name: String = rest.chars().take_while(char::is_ascii_lowercase).collect();
                !name.is_empty() && rest[name.len()..].starts_with("=\"")
            });
            assert!(!handler, "inline event handler");
        }
        for part in CONTENT_SECURITY_POLICY.split(';') {
            assert!(!part.contains("unsafe"), "{part}");
        }
    }

    #[test]
    fn version_comes_from_the_workspace_and_the_license_is_embedded() {
        let info = version_info();
        assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(info["version"].as_str().unwrap().split('.').count(), 3);
        assert!(LICENSE_TEXT.contains("Mozilla Public License Version 2.0"));
    }

    #[test]
    fn the_mac_app_takes_its_version_from_the_build() {
        let plist = include_str!("../../../packaging/macos/Info.plist");
        assert!(plist.contains("<key>CFBundleShortVersionString</key><string>@VERSION@</string>"));
        assert!(plist.contains("<key>CFBundleVersion</key><string>@BUILD@</string>"));
    }

    #[test]
    fn notices_name_the_licenses_wherever_a_copyright_shows() {
        let plist = include_str!("../../../packaging/macos/Info.plist");
        let read_me = include_str!("../../../packaging/macos/Read me first.txt");
        let ios_plist = include_str!("../../../packaging/ios/Info.plist");
        for text in [INDEX_HTML, plist, read_me, ios_plist] {
            assert!(text.contains("Mozilla Public License 2.0"));
            assert!(text.contains("CDDL 1.0"));
            assert!(text.contains("2008-2025 LibRaw LLC"));
            assert!(text.contains("under license by Adobe"));
        }
    }

    #[test]
    fn decodes_query_values() {
        assert_eq!(
            query_param("/api/load?file=_DSC5384.NEF", "file").as_deref(),
            Some("_DSC5384.NEF")
        );
        assert_eq!(percent_decode("a%20b+c%2"), "a b c%2");
    }
}
