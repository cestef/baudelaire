//! Shared harness for the integration tests.
// A feature-gated suite is the only user of some of these.
#![allow(dead_code)]

use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use baudelaire::BaudelaireErrorKind;
use baudelaire::config::Config;
use baudelaire::engine::{Engine, Mode, Stats};
use baudelaire::ui::{Level, Ui};
use baudelaire::world::Project;

/// The minimal config nearly every test starts from: content in, `public` out,
/// clean URLs on.
pub const CONFIG: &str = "site \"T\"\npaths {\n  content \"content\"\n  dist \"public\"\n}\n";

/// A throwaway site rooted in a tempdir, removed on drop.
pub struct Site {
    _tmp: tempfile::TempDir,
    pub root: PathBuf,
}

impl Site {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        Self { _tmp: tmp, root }
    }

    /// `new` plus a `config.kdl`, the first thing nearly every test writes.
    pub fn with(config: &str) -> Self {
        let site = Self::new();
        site.write("config.kdl", config);
        site
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.path(rel).exists()
    }

    pub fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path(rel)).unwrap()
    }

    pub fn write(&self, rel: &str, contents: &str) {
        self.write_bytes(rel, contents.as_bytes());
    }

    pub fn write_bytes(&self, rel: &str, contents: &[u8]) {
        let path = self.path(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// Names of the immediate files in `rel`.
    pub fn files(&self, rel: &str) -> Vec<String> {
        fs::read_dir(self.path(rel))
            .map(|rd| {
                rd.filter_map(std::result::Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Parsed `config.kdl` with its paths rebased into the tempdir, so library
    /// calls resolve against this site instead of the test runner's cwd.
    pub fn config(&self) -> Config {
        self.try_config().expect("config")
    }

    /// [`Site::config`] as a `Result`, for callers that must report a malformed
    /// config rather than panic on it.
    pub fn try_config(&self) -> baudelaire::Result<Config> {
        let mut cfg = Config::load(&self.read("config.kdl"), &self.root, None)?;
        cfg.root.clone_from(&self.root);
        cfg.paths.content = self.root.join(&cfg.paths.content);
        cfg.paths.dist = self.root.join(&cfg.paths.dist);
        cfg.paths.assets = self.root.join(&cfg.paths.assets);
        cfg.paths.templates = self.root.join(&cfg.paths.templates);
        cfg.paths.r#static = self.root.join(&cfg.paths.r#static);
        cfg.cache.dir = self.root.join(&cfg.cache.dir);
        Ok(cfg)
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_baudelaire"));
        cmd.args(args).current_dir(&self.root);
        cmd
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).output().expect("run binary")
    }

    /// [`Site::run`] with extra environment, for behaviour the environment
    /// shapes rather than the config.
    pub fn run_with<V: AsRef<std::ffi::OsStr>>(&self, args: &[&str], env: &[(&str, V)]) -> Output {
        let mut cmd = self.cmd(args);
        for (key, value) in env {
            cmd.env(key, value);
        }
        cmd.output().expect("run binary")
    }

    /// Spawn a long-running command (e.g. `serve`), reaped on drop.
    pub fn spawn(&self, args: &[&str]) -> Child {
        Child(self.cmd(args).spawn().expect("spawn binary"))
    }

    /// Verbose build through the real binary, which must succeed; its logs come
    /// back for tests that assert on the CLI's own output.
    ///
    /// Not interchangeable with [`Site::stats`] within one test: the two
    /// resolve paths differently, and `Config::hash` covers those fields, so
    /// they never share a cache.
    pub fn build(&self) -> String {
        let out = self.run(&["build", "-v"]);
        assert!(
            out.status.success(),
            "build failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    /// Build in-process and return the engine's own [`Stats`].
    pub fn stats(&self) -> Stats {
        self.stats_with(|_| {})
    }

    /// [`Site::stats`] with the config adjusted first, standing in for the CLI
    /// overrides a subprocess run would pass (`--drafts`, `--base-url`).
    pub fn stats_with(&self, tweak: impl FnOnce(&mut Config)) -> Stats {
        self.try_stats(tweak).expect("build")
    }

    /// The in-process build's own `Result`, for tests asserting on a failure:
    /// the typed diagnostic and its code, not the words the CLI printed.
    pub fn build_error(&self) -> BaudelaireErrorKind {
        match self.try_stats(|_| {}) {
            Err(err) => err,
            Ok(stats) => panic!("build should have failed, but produced {stats:?}"),
        }
    }

    /// The plain in-process build as a `Result`, assuming neither success nor
    /// failure.
    pub fn try_build(&self) -> baudelaire::Result<Stats> {
        self.try_stats(|_| {})
    }

    fn try_stats(&self, tweak: impl FnOnce(&mut Config)) -> baudelaire::Result<Stats> {
        let mut config = self.try_config()?;
        tweak(&mut config);
        Run::of(config, Mode::Build).result
    }

    /// Run `check` in-process and return its own `Result`, for tests asserting
    /// on the validation passes rather than on output files.
    pub fn try_check(&self, tweak: impl FnOnce(&mut Config)) -> baudelaire::Result<Stats> {
        let mut config = self.config();
        tweak(&mut config);
        Run::of(config, Mode::Check).result
    }

    /// A built page under the default `public` dist.
    pub fn output(&self, rel: &str) -> String {
        self.read(&format!("public/{rel}"))
    }

    /// Run a git command in the site root, failing loudly.
    ///
    /// Identity comes from the environment rather than the machine's git
    /// config, so a commit made here says the same thing on every machine and
    /// on a runner with no identity configured at all.
    pub fn git(&self, args: &[&str]) {
        self.git_as("t", "t@example.com", args);
    }

    /// The same, committing as somebody in particular.
    pub fn git_as(&self, name: &str, email: &str, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .env("GIT_AUTHOR_NAME", name)
            .env("GIT_AUTHOR_EMAIL", email)
            .env("GIT_COMMITTER_NAME", name)
            .env("GIT_COMMITTER_EMAIL", email)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

pub fn silent() -> Ui {
    Ui::new(Level::Silent)
}

/// One in-process engine run: what it produced, and everything it reported.
pub struct Run {
    pub result: baudelaire::Result<Stats>,
    pub report: baudelaire::ui::Report,
}

impl Run {
    /// Drive one engine mode against an already-resolved config.
    pub fn of(config: Config, mode: Mode) -> Self {
        let ui = Ui::new(Level::Silent);
        let result = Engine::new(config, mode).and_then(|engine| match mode {
            Mode::Check => engine.check(&ui),
            _ => engine.build(&ui),
        });
        let report = ui.summary(result.is_ok());
        Self { result, report }
    }

    /// The codes of every diagnostic this run reported at warning severity.
    /// Advice is excluded; it is claimed separately, with [`Run::advice`].
    pub fn warnings(&self) -> Vec<&str> {
        self.codes("warning")
    }

    /// The codes of every diagnostic this run reported as advice.
    pub fn advice(&self) -> Vec<&str> {
        self.codes("advice")
    }

    fn codes(&self, severity: &str) -> Vec<&str> {
        self.report
            .diagnostics
            .iter()
            .filter(|d| d.severity == severity)
            .filter_map(|d| d.code.as_deref())
            .collect()
    }
}

/// A [`Project`] for a test config, theme included.
pub fn project(cfg: &Config) -> Project {
    let theme = baudelaire::theme::Theme::of(cfg).expect("theme");
    Project::new(cfg, baudelaire::world::Mode::Build, theme.as_ref()).expect("project")
}

/// Load one page the way discovery does, against a cold cache.
pub fn load_page(
    collection: &str,
    path: &std::path::Path,
    cfg: &Config,
) -> baudelaire::error::Result<baudelaire::content::Page> {
    use baudelaire::content::{DiscoveryCache, Page};
    let project = project(cfg);
    let tracked = project.tracked();
    let cache = DiscoveryCache::load(cfg, &project, &tracked)?;
    Page::load(collection, path, cfg, &project, &cache)
}

/// A spawned child process, killed and reaped on drop.
pub struct Child(std::process::Child);

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Poll until `port` accepts a connection, up to `timeout_ms`.
pub fn wait_for_port(port: u16, timeout_ms: u64) -> bool {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while Instant::now() < deadline {
        if TcpStream::connect(format!("127.0.0.1:{port}")).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// A `serve` process on its own free port, reachable before `start` returns
/// and killed on drop.
pub struct Serve {
    _child: Child,
    pub port: u16,
}

impl Serve {
    pub fn start(site: &Site, args: &[&str]) -> Self {
        let port = free_port();
        let arg = port.to_string();
        let mut full = vec!["serve"];
        full.extend_from_slice(args);
        // `serve.open` defaults to on, so an unforced run launches a real
        // browser on the runner.
        full.extend_from_slice(&["--port", &arg, "--no-open"]);
        let child = site.spawn(&full);
        assert!(
            wait_for_port(port, 5000),
            "server did not start within 5000ms"
        );
        Self {
            _child: child,
            port,
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn get(&self, path: &str) -> (u16, String) {
        self.request(path, false, false)
    }

    /// Wait for `/` to serve a body containing `want`, re-issuing `edit`
    /// between attempts.
    ///
    /// An edit landing before the watcher is registered is seen by nobody and
    /// no later event makes up for it, so re-issuing it is what closes that
    /// window; the retry interval must stay longer than the watcher's 500ms
    /// debounce, which a repeat inside would keep resetting.
    pub fn awaiting(&self, want: &str, edit: impl Fn()) -> bool {
        (0..10).any(|round| {
            if round > 0 {
                edit();
            }
            (0..20).any(|_| {
                std::thread::sleep(Duration::from_millis(100));
                self.get("/").1.contains(want)
            })
        })
    }

    /// Like [`Serve::get`], but sends the path verbatim (`curl --path-as-is`)
    /// so `..` segments reach the server instead of being collapsed by the
    /// client: the only way to exercise path-traversal defenses.
    pub fn get_raw(&self, path: &str) -> (u16, String) {
        self.request(path, true, false)
    }

    /// A request as the served page's own script makes it, carrying the
    /// `Sec-Fetch-Site` a browser computes: what the editor endpoint requires,
    /// since anything else is not a page.
    pub fn get_from_page(&self, path: &str) -> (u16, String) {
        self.request(path, false, true)
    }

    /// [`Serve::get_from_page`] with the path sent verbatim, as
    /// [`Serve::get_raw`] does.
    pub fn get_raw_from_page(&self, path: &str) -> (u16, String) {
        self.request(path, true, true)
    }

    /// A request carrying a `Host` the server was not bound under, as a page
    /// that rebound its own name to loopback sends.
    pub fn get_as_host(&self, path: &str, host: &str) -> (u16, String) {
        let url = format!("http://127.0.0.1:{}{path}", self.port);
        let resp = Command::new("curl")
            .args(["-s", "-o", "-", "-w", "\n%{http_code}"])
            .args(["-H", &format!("Host: {host}")])
            .arg(&url)
            .output()
            .expect("curl");
        let out = String::from_utf8_lossy(&resp.stdout);
        let (body, status) = out.rsplit_once('\n').unwrap_or_else(|| ("", out.as_ref()));
        (status.trim().parse().unwrap_or(0), body.to_owned())
    }

    fn request(&self, path: &str, raw: bool, from_page: bool) -> (u16, String) {
        let url = format!("http://127.0.0.1:{}{path}", self.port);
        let mut cmd = Command::new("curl");
        cmd.args(["-s", "-o", "-", "-w", "\n%{http_code}"]);
        if raw {
            cmd.arg("--path-as-is");
        }
        if from_page {
            cmd.args(["-H", "Sec-Fetch-Site: same-origin"]);
        }
        let resp = cmd.arg(&url).output().expect("curl");
        let out = String::from_utf8_lossy(&resp.stdout);
        let (body, status) = out.rsplit_once('\n').unwrap_or_else(|| ("", out.as_ref()));
        (status.trim().parse().unwrap_or(0), body.to_owned())
    }
}

/// Whether `name`'s extension is `ext`, spelled without the dot.
pub fn has_ext(name: &str, ext: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .is_some_and(|found| found == ext)
}

/// The fixture site both deploy e2e suites reconcile against: three files under
/// `public/`, one of them nested so a run exercises directory creation.
pub fn dist(site: &Site) {
    site.write("public/index.html", "<h1>home</h1>");
    site.write("public/posts/a.html", "post a");
    site.write("public/style.css", "body{}");
}
