//! Where Typst packages come from: one store behind both a page's `#import`
//! and a theme, with a mirror redirecting the `preview` namespace alone.

use std::path::PathBuf;

use typst_kit::downloader::SystemDownloader;
use typst_kit::packages::{FsPackages, SystemPackages, UniversePackages};

/// The registry the `preview` namespace is downloaded from: a mirror when the
/// site names one, the official one otherwise.
pub struct Registry<'a>(pub Option<&'a str>);

/// The directories downloaded and system-installed packages are served from.
pub struct Store {
    data: Option<FsPackages>,
    cache: Option<FsPackages>,
}

impl Store {
    /// The variables typst-cli reads, so a toolchain that prefetches packages
    /// for it (typix under Nix) serves this build too.
    const DATA: &str = "TYPST_PACKAGE_PATH";
    const CACHE: &str = "TYPST_PACKAGE_CACHE_PATH";

    /// The directories typst-cli would use: each variable when set and not
    /// empty, the platform's directory otherwise.
    pub fn system() -> Self {
        Self {
            data: Self::named(Self::DATA).or_else(FsPackages::system_data),
            cache: Self::named(Self::CACHE).or_else(FsPackages::system_cache),
        }
    }

    /// The directory `var` names, made absolute so the dependency filter in
    /// [`Self::dirs`] matches it from any working directory.
    fn named(var: &str) -> Option<FsPackages> {
        std::env::var_os(var)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .map(|path| FsPackages::new(std::path::absolute(&path).unwrap_or(path)))
    }

    /// The directories packages live in, which nothing watches and no rebuild
    /// waits on: they are machine-global and never edited in place.
    pub fn dirs(&self) -> Vec<PathBuf> {
        [&self.data, &self.cache]
            .into_iter()
            .flatten()
            .map(|dir| dir.path().to_path_buf())
            .collect()
    }
}

impl From<Registry<'_>> for SystemPackages {
    fn from(Registry(url): Registry<'_>) -> Self {
        let downloader = SystemDownloader::new(super::USER_AGENT);
        let universe = match url {
            Some(url) => UniversePackages::with_url(downloader, url),
            None => UniversePackages::new(downloader),
        };
        let Store { data, cache } = Store::system();
        Self::from_parts(data, cache, universe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mirror_replaces_the_registry_url() {
        let mirrored = SystemPackages::from(Registry(Some("https://packages.example.net")));
        assert_eq!(mirrored.universe().url(), "https://packages.example.net");

        let official = SystemPackages::from(Registry(None));
        assert_eq!(official.universe().url(), "https://packages.typst.org");
    }

    #[test]
    fn a_mirror_keeps_the_local_package_directories() {
        let mirrored = SystemPackages::from(Registry(Some("https://packages.example.net")));
        let official = SystemPackages::from(Registry(None));
        let path = |store: &SystemPackages| {
            (
                store.data().map(|d| d.path().to_path_buf()),
                store.cache().map(|c| c.path().to_path_buf()),
            )
        };
        assert_eq!(path(&mirrored), path(&official));
    }

    #[test]
    fn the_store_serves_the_directories_it_reports() {
        let served = SystemPackages::from(Registry(None));
        let reported: Vec<_> = [served.data(), served.cache()]
            .into_iter()
            .flatten()
            .map(|dir| dir.path().to_path_buf())
            .collect();
        assert_eq!(reported, Store::system().dirs());
    }
}
