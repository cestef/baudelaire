//! Answering a request: which file a URL names, and refusing the ones outside.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use tiny_http::{Header, Request, Response, Server};

use super::live::Live;
use super::open::{Open, Unopenable};
use crate::config::{Config, Percent};
use crate::error::Result;
use crate::fs::Root;
use crate::mime::Mime;
use crate::ui::{Level, Ui};

/// Serves files from `dist`, optionally injecting live reload. Moved into the
/// request-handling thread, so it is `Send` and self-contained.
pub(super) struct Handler {
    /// Shared with the rebuild loop, so a `config.kdl` reload that moves `dist`
    /// or changes `url` reaches the request thread.
    route: Arc<Mutex<Route>>,
    live: Option<Live>,
    /// The handler's own [`Ui`] at the session's verbosity, so per-request
    /// logging honors `--quiet` without sharing the rebuild loop's writer.
    ui: Ui,
    /// Editors started and not yet seen to exit, reaped on each open request
    /// so none is left a zombie; held here because a reload replaces [`Route`].
    editors: Mutex<Vec<std::process::Child>>,
}

/// What the server reads from, what URL prefix it strips, and how it opens a
/// source file: the config-derived values a reload can move out from under a
/// running handler.
#[derive(Clone)]
pub(super) struct Route {
    /// The served directory, opened as a [`Root`] for each request: `dist` may
    /// not exist yet, or be rebuilt between two requests, and a request must
    /// never reach outside whichever tree stands there.
    dist: PathBuf,
    /// The path the site is served under, stripped from each request so a
    /// subdirectory-hosted site (`url "https://host/docs"`) previews locally.
    base: String,
    /// The editor a source-mapped preview hands a location to, absent until
    /// `serve { editor .. }` names one.
    open: Option<Open>,
    /// The declared language codes, so an unmatched URL under `/fr/` is answered
    /// with the French not-found page. Empty on a single-language site.
    langs: Vec<String>,
    /// The authorities this server answers to, lowercased. A request naming any
    /// other host resolved this one by a name the author did not bind, which is
    /// how a page on the public web reaches a loopback server.
    hosts: Vec<String>,
}

/// What a URL names under `dist`.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    /// A file, as a path relative to `dist` with its symlinks resolved.
    File(PathBuf),
    /// A directory index asked for without its trailing slash, answered with a
    /// redirect to this URL, as a static host does, so a relative link on the
    /// page resolves against the page's own folder.
    Slash(String),
}

impl Route {
    /// Resolve a URL path to a file under [`dist`](Route::dist), honoring clean
    /// URLs. Every candidate is looked up through the [`Root`], so a
    /// `..`-laden or symlinked request can never escape the served directory.
    fn resolve(&self, url: &str) -> Result<Option<Found>> {
        let (path, query) = url
            .split_once('?')
            .map_or((url, None), |(p, q)| (p, Some(q)));
        let rel = Self::below(&self.base, path).trim_start_matches('/');
        let rel = Percent::decode(rel);
        let Some(root) = crate::fs::present(Root::open(&self.dist))? else {
            return Ok(None);
        };
        let base = Path::new(&rel);
        if let Some(file) = Self::within(&root, base)? {
            return Ok(Some(Found::File(file)));
        }
        if let Some(index) = Self::within(&root, &base.join(Config::INDEX))? {
            return Ok(Some(if path.ends_with('/') {
                Found::File(index)
            } else {
                Found::Slash(query.map_or_else(|| format!("{path}/"), |q| format!("{path}/?{q}")))
            }));
        }
        Ok(Self::within(&root, Path::new(&format!("{rel}.html")))?.map(Found::File))
    }

    /// `url` with the site's base path removed, which only happens where the
    /// base is a whole path segment: under a base of `/docs`, `/docsomething/`
    /// is a different URL and not `/omething/`.
    fn below<'a>(base: &str, url: &'a str) -> &'a str {
        if base.is_empty() {
            return url;
        }
        url.strip_prefix(base)
            .filter(|rest| rest.is_empty() || rest.starts_with('/'))
            .unwrap_or(url)
    }

    /// The resolved path of `candidate` when it is an existing file in `root`,
    /// else `None`: a `..` or a symlink that would leave the tree resolves to
    /// nothing.
    fn within(root: &Root, candidate: &Path) -> Result<Option<PathBuf>> {
        let resolved = match root.canonicalize(candidate) {
            Ok(resolved) => resolved,
            Err(error) if error.escaped() || error.absent() => {
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        };
        Ok(root.is_file(&resolved)?.then_some(resolved))
    }

    /// The site's own not-found page for `url`, when it emits one.
    fn missing(&self, url: &str) -> Result<Option<PathBuf>> {
        let Some(root) = crate::fs::present(Root::open(&self.dist))? else {
            return Ok(None);
        };
        let scoped = self
            .scope(url)
            .map(|code| Path::new(code).join(Config::NOT_FOUND));
        for candidate in scoped.into_iter().chain([PathBuf::from(Config::NOT_FOUND)]) {
            if let Some(page) = Self::within(&root, &candidate)? {
                return Ok(Some(page));
            }
        }
        Ok(None)
    }

    /// The bytes of `rel`, a path [`resolve`](Route::resolve) found.
    fn read(&self, rel: &Path) -> std::result::Result<Vec<u8>, crate::error::FsError> {
        Root::open(&self.dist)?.read(rel)
    }

    pub(super) fn new(config: &Config, addr: Option<SocketAddr>) -> Result<Self> {
        let dist = config.paths.dist.clone();
        Ok(Self {
            dist,
            base: config.base_path().to_owned(),
            open: Open::new(config)?,
            langs: if config.multilingual() {
                config.langs().iter().map(|c| (*c).to_owned()).collect()
            } else {
                Vec::new()
            },
            hosts: addr.map(Self::hosts).unwrap_or_default(),
        })
    }

    /// The `Host` values a request may carry: the bound address as written, and
    /// the loopback names that resolve to it when it is one.
    fn hosts(addr: SocketAddr) -> Vec<String> {
        let port = addr.port();
        let mut hosts = vec![addr.to_string(), format!("{}", addr.ip())];
        if addr.ip().is_loopback() || addr.ip().is_unspecified() {
            hosts.extend([
                format!("localhost:{port}"),
                "localhost".to_owned(),
                format!("127.0.0.1:{port}"),
                "127.0.0.1".to_owned(),
                format!("[::1]:{port}"),
                "[::1]".to_owned(),
            ]);
        }
        hosts.iter().map(|h| h.to_lowercase()).collect()
    }

    /// Whether a request's `Host` names this server. A request carrying none is
    /// allowed: HTTP/1.0 and every command-line client omit it.
    fn addressed_here(&self, req: &Request) -> bool {
        if self.hosts.is_empty() {
            return true;
        }
        req.headers()
            .iter()
            .find(|header| header.field.equiv("Host"))
            .is_none_or(|header| self.hosts.contains(&header.value.as_str().to_lowercase()))
    }
}

impl Route {
    /// The declared language a request URL sits under, if any: the first path
    /// segment, when it names one.
    fn scope(&self, url: &str) -> Option<&str> {
        let path = Self::below(&self.base, url);
        let head = path.trim_start_matches('/').split('/').next()?;
        self.langs
            .iter()
            .find(|code| *code == head)
            .map(String::as_str)
    }
}

impl Handler {
    pub(super) fn new(route: Arc<Mutex<Route>>, live: Option<Live>, level: Level) -> Self {
        Self {
            route,
            live,
            ui: Ui::new(level),
            editors: Mutex::default(),
        }
    }

    /// Forget the editors that have exited, warning for one that cannot be
    /// asked; that one is dropped too, as asking again would fail the same way.
    fn reap(&self) {
        self.editors
            .lock()
            .retain_mut(|child| match child.try_wait() {
                Ok(Some(_)) => false,
                Ok(None) => true,
                Err(source) => {
                    self.ui
                        .warn(crate::error::warning::EditorUnreaped { source });
                    false
                }
            });
    }

    /// Run the request loop on its own thread (used while watching, so the main
    /// thread is free for the rebuild loop).
    pub(super) fn spawn(self, server: Server) {
        std::thread::spawn(move || self.serve(&server));
    }

    /// Blocking request loop.
    pub(super) fn serve(&self, server: &Server) {
        while let Ok(req) = server.recv() {
            self.handle(req);
        }
    }

    /// Serve the live-reload stream, open a source location, or map the URL to
    /// a file under `dist`. The resolved file is bound before the match, since
    /// a guard held into an arm would deadlock against `respond_404`.
    fn handle(&self, req: Request) {
        let url = req.url().to_owned();
        if !self.route.lock().addressed_here(&req) {
            self.ui.request(421, &url);
            self.send(req, &url, Response::empty(421));
            return;
        }
        if let Some(live) = &self.live
            && url.starts_with(Live::ENDPOINT)
        {
            live.serve(req);
            return;
        }
        if self.live.is_some() && url.starts_with(Open::ENDPOINT) {
            self.open(req, &url);
            return;
        }
        let found = self.route.lock().resolve(&url);
        match found {
            Ok(Some(Found::File(file))) => self.serve_file(req, &url, &file, 200),
            Ok(Some(Found::Slash(location))) => self.redirect(req, &url, &location),
            Ok(None) => self.respond_404(req, &url),
            Err(error) => self.failed(req, &url, &error),
        }
    }

    fn redirect(&self, req: Request, url: &str, location: &str) {
        self.ui.request(301, url);
        let mut response = Response::empty(301);
        if let Ok(header) = Header::from_bytes(b"Location", location.as_bytes()) {
            response = response.with_header(header);
        }
        self.send(req, url, response);
    }

    /// Write `response`; a browser that hung up first is expected, anything
    /// else is warned about.
    fn send<R: std::io::Read>(&self, req: Request, url: &str, response: Response<R>) {
        if let Err(source) = req.respond(response)
            && !matches!(
                source.kind(),
                std::io::ErrorKind::BrokenPipe
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
            )
        {
            self.ui.warn(crate::error::warning::ResponseUnsent {
                url: url.to_owned(),
                source,
            });
        }
    }

    /// Serve a file under `status` with content-type guessing, injecting the
    /// live-reload client into HTML when live reload is enabled. A file a
    /// rebuild removed since it was found answers 404, as it would a moment later.
    fn serve_file(&self, req: Request, url: &str, path: &Path, status: u16) {
        let mime = Mime::of(path);
        let read = self.route.lock().read(path);
        let mut body = match read {
            Ok(body) => body,
            Err(error) if error.absent() => {
                if status != 404 {
                    self.ui.request(404, url);
                }
                self.send(req, url, Response::empty(404));
                return;
            }
            Err(error) => {
                self.failed(req, url, &error.into());
                return;
            }
        };
        if self.live.is_some() && mime.html() {
            body.extend_from_slice(Live::SCRIPT.as_bytes());
        }
        let mut response = Response::from_data(body).with_status_code(status);
        if let Ok(header) = Header::from_bytes(b"Content-Type", mime.header().as_bytes()) {
            response = response.with_header(header);
        }
        self.send(req, url, response);
    }

    /// Answer 500 and say why on the terminal, where the author is looking.
    fn failed(&self, req: Request, url: &str, error: &crate::error::BaudelaireErrorKind) {
        self.ui.request(500, url);
        self.ui.fail(error);
        self.send(req, url, Response::empty(500));
    }

    /// Respond with the site's own not-found page when it emits one (the same
    /// file a static host serves for unmatched URLs), else an empty 404.
    fn respond_404(&self, req: Request, url: &str) {
        let found = self.route.lock().missing(url);
        match found {
            Err(error) => self.failed(req, url, &error),
            Ok(Some(page)) => {
                self.ui.request(404, url);
                self.serve_file(req, url, &page, 404);
            }
            Ok(None) => {
                self.ui.request(404, url);
                self.send(req, url, Response::empty(404));
            }
        }
    }

    /// Hand a stamped source location to the configured editor, checked as any
    /// request is: same-origin, parseable, and naming one of the project's own
    /// files.
    fn open(&self, req: Request, url: &str) {
        self.reap();
        let outcome = self
            .launch(&req, url)
            .map(|child| self.editors.lock().push(child));
        let status = outcome.as_ref().err().map_or(200, Unopenable::status);
        self.ui.request(status, url);
        let body = outcome.err().map(|why| why.body()).unwrap_or_default();
        self.send(
            req,
            url,
            Response::from_string(body).with_status_code(status),
        );
    }

    fn launch(&self, req: &Request, url: &str) -> Result<std::process::Child, Unopenable> {
        if !Self::same_origin(req) {
            return Err(Unopenable::Foreign);
        }
        let raw = Self::addressed(url).ok_or(Unopenable::Unaddressed)?;
        let decoded = Percent::decode(raw);
        let at = At::parse(&decoded).ok_or_else(|| Unopenable::Malformed(decoded.clone()))?;
        let open = self.route.lock().open.clone();
        open.ok_or(Unopenable::Unconfigured)?.at(&at)
    }

    /// Whether the request came from the page this server served.
    ///
    /// The header has to be there: every browser that can reach this endpoint
    /// sends one, so its absence is a client that is not a page, and admitting
    /// those hands any local process the configured editor and a
    /// file-exists oracle over the project.
    fn same_origin(req: &Request) -> bool {
        req.headers()
            .iter()
            .find(|header| header.field.equiv("Sec-Fetch-Site"))
            .is_some_and(|header| header.value.as_str() == "same-origin")
    }

    /// The source location a request names, still encoded. An absent `at` and an
    /// empty one both answer `None`, becoming [`Unopenable::Unaddressed`].
    fn addressed(url: &str) -> Option<&str> {
        Self::query(url, "at").filter(|raw| !raw.is_empty())
    }

    /// The value of `key` in a URL's query string, undecoded.
    fn query<'a>(url: &'a str, key: &str) -> Option<&'a str> {
        url.split_once('?')?
            .1
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find_map(|(k, value)| (k == key).then_some(value))
    }
}

/// A source location as a stamped element spells it: `file:line:column`, the
/// value [`crate::render`] writes into `data-typst`.
pub(super) struct At<'a> {
    /// Project-relative, as the compiler named the file.
    pub(super) file: &'a str,
    pub(super) line: u32,
    pub(super) column: u32,
}
impl<'a> At<'a> {
    /// Parse `file:line:column`. Split from the right, because a path may
    /// itself contain a colon and the two numbers may not.
    fn parse(raw: &'a str) -> Option<Self> {
        let (head, column) = raw.rsplit_once(':')?;
        let (file, line) = head.rsplit_once(':')?;
        (!file.is_empty()).then_some(Self {
            file,
            line: line.parse().ok()?,
            column: column.parse().ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A served tree with a page, a clean-URL directory, a flat `.html`, and a
    /// secret sitting *outside* it.
    fn served() -> (tempfile::TempDir, Route) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dist = tmp.path().join("public");
        crate::fs::create_dir_all(dist.join("posts/a")).expect("mkdir");
        crate::fs::write(dist.join("index.html"), "home").expect("write");
        crate::fs::write(dist.join("posts/a/index.html"), "a").expect("write");
        crate::fs::write(dist.join("posts/flat.html"), "flat").expect("write");
        crate::fs::write(tmp.path().join("secret.txt"), "not yours").expect("write");
        let route = Route {
            dist: crate::fs::canonicalize(&dist).expect("canonical"),
            base: String::new(),
            open: None,
            langs: Vec::new(),
            hosts: Vec::new(),
        };
        (tmp, route)
    }

    #[test]
    fn a_url_resolves_to_the_file_under_dist() {
        let (_tmp, route) = served();
        for (url, expected) in [
            ("/", "index.html"),
            ("/index.html", "index.html"),
            ("/posts/a/", "posts/a/index.html"),
            ("/posts/flat", "posts/flat.html"),
            ("/posts/a/?x=1", "posts/a/index.html"),
        ] {
            assert_eq!(
                route.resolve(url).unwrap(),
                Some(Found::File(expected.into())),
                "{url}"
            );
        }
        assert_eq!(route.resolve("/nowhere/").unwrap(), None);
    }

    /// Served at `/posts/a`, the page's `./clip.mp4` would resolve against
    /// `/posts/`, so the server sends the browser to `/posts/a/` first.
    #[test]
    fn a_folder_without_its_slash_is_redirected_to_it() {
        let (_tmp, mut route) = served();
        for (url, location) in [("/posts/a", "/posts/a/"), ("/posts/a?x=1", "/posts/a/?x=1")] {
            assert_eq!(
                route.resolve(url).unwrap(),
                Some(Found::Slash(location.to_owned())),
                "{url}"
            );
        }
        route.base = "/docs".to_owned();
        assert_eq!(
            route.resolve("/docs").unwrap(),
            Some(Found::Slash("/docs/".to_owned()))
        );
    }

    /// `Sec-Fetch-Site` is computed by the browser from the *origin*, so a page
    /// on the public web that rebinds its name to 127.0.0.1 still calls itself
    /// same-origin: the `Host` it sends is what gives it away.
    #[test]
    fn only_the_bound_authority_is_answered() {
        let bound: SocketAddr = "127.0.0.1:1313".parse().expect("addr");
        let hosts = Route::hosts(bound);
        for named in [
            "127.0.0.1:1313",
            "localhost:1313",
            "LocalHost:1313",
            "localhost",
        ] {
            assert!(hosts.contains(&named.to_lowercase()), "{named}");
        }
        for foreign in ["attacker.example", "attacker.example:1313", "site.test"] {
            assert!(!hosts.contains(&foreign.to_owned()), "{foreign}");
        }

        let public: SocketAddr = "203.0.113.7:80".parse().expect("addr");
        assert!(!Route::hosts(public).contains(&"localhost".to_owned()));
    }

    /// A base path is a whole segment, so a URL that merely starts with its
    /// characters is a different URL: `/docsomething/` under a base of `/docs`
    /// resolved to `dist/omething/`.
    #[test]
    fn a_base_path_is_stripped_by_segment() {
        let (_tmp, mut route) = served();
        route.base = "/docs".to_owned();
        assert_eq!(
            route.resolve("/docs/posts/a/").unwrap(),
            Some(Found::File("posts/a/index.html".into()))
        );
        assert_eq!(
            route.resolve("/docs/").unwrap(),
            Some(Found::File("index.html".into()))
        );
        assert_eq!(route.resolve("/docsposts/a/").unwrap(), None);
        route.langs = vec!["fr".to_owned()];
        assert_eq!(route.scope("/docs/fr/x/"), Some("fr"));
        assert_eq!(route.scope("/docsfr/x/"), None);
    }

    /// A percent-encoded `..` is refused after decoding, which is the case
    /// decoding could have opened.
    #[test]
    fn a_request_cannot_escape_the_served_root() {
        let (tmp, route) = served();
        crate::fs::write(tmp.path().join("secret.txt"), "not yours").expect("write");
        for url in [
            "/../secret.txt",
            "/posts/../../secret.txt",
            "/%2e%2e/secret.txt",
            "/%2E%2E%2Fsecret.txt",
            "/....//secret.txt",
            "/posts/a/../../../secret.txt",
        ] {
            assert_eq!(
                route.resolve(url).unwrap(),
                None,
                "{url} escaped the served root"
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_symlink_out_of_the_served_root_is_refused() {
        let (tmp, route) = served();
        crate::fs::symlink(tmp.path().join("secret.txt"), route.dist.join("leak.txt"))
            .expect("symlink");
        assert_eq!(route.resolve("/leak.txt").unwrap(), None);

        crate::fs::symlink("index.html", route.dist.join("alias.html")).expect("symlink");
        assert_eq!(
            route.resolve("/alias.html").unwrap(),
            Some(Found::File("index.html".into()))
        );
    }

    #[test]
    fn a_directory_is_not_served_as_a_file() {
        let (_tmp, route) = served();
        assert_eq!(route.resolve("/posts").unwrap(), None);
    }

    #[test]
    fn a_base_path_is_stripped_before_the_lookup() {
        let (_tmp, mut route) = served();
        route.base = "/docs".to_owned();
        assert_eq!(
            route.resolve("/docs/posts/a/").unwrap(),
            Some(Found::File("posts/a/index.html".into()))
        );
    }

    #[test]
    fn an_empty_at_names_no_location_rather_than_a_bad_one() {
        assert_eq!(Handler::addressed("/__baudelaire/open"), None);
        assert_eq!(Handler::addressed("/__baudelaire/open?at="), None);
        assert_eq!(Handler::addressed("/__baudelaire/open?other=1"), None);
        assert_eq!(
            Handler::addressed("/__baudelaire/open?at=a.typ:1:2"),
            Some("a.typ:1:2")
        );
    }
}
