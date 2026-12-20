use std::path::Path;

use super::{Confine, Place, Refused};
use crate::config::Config;

fn project(include: &[&str]) -> (tempfile::TempDir, Confine) {
    let tmp = tempfile::tempdir().expect("tempdir");
    crate::fs::create_dir_all(tmp.path().join("assets")).expect("mkdir");
    crate::fs::write(tmp.path().join("assets/a.txt"), "listed").expect("write");
    crate::fs::write(tmp.path().join("secret.txt"), "unlisted").expect("write");
    let mut config = Config {
        root: tmp.path().to_path_buf(),
        ..Config::default()
    };
    config.paths.include = include.iter().map(|glob| (*glob).to_owned()).collect();
    let confine = Confine::new(&config, None, None).expect("confine");
    (tmp, confine)
}

#[test]
fn a_read_of_a_listed_file_succeeds() {
    let (tmp, confine) = project(&[]);
    let read = confine.read(&tmp.path().join("assets/a.txt"), &Refused::default());
    assert_eq!(read.expect("read"), b"listed");
}

#[test]
fn a_read_of_an_unlisted_file_is_refused_without_a_probe_first() {
    let (tmp, confine) = project(&[]);
    let refused = Refused::default();
    let path = tmp.path().join("secret.txt");

    assert!(confine.read(&path, &refused).is_err());
    assert!(matches!(
        refused.take(),
        Some(crate::error::BaudelaireErrorKind::Asset(crate::error::AssetError::Outside { path }))
            if path == "secret.txt"
    ));
}

#[test]
fn a_listed_glob_admits_the_file() {
    let (tmp, confine) = project(&["secret.txt"]);
    let read = confine.read(&tmp.path().join("secret.txt"), &Refused::default());
    assert_eq!(read.expect("read"), b"unlisted");
}

#[test]
fn a_dotdot_cannot_climb_out_of_the_project() {
    let (tmp, confine) = project(&[]);
    let escape = tmp.path().join("assets/../../secret.txt");
    assert!(confine.read(&escape, &Refused::default()).is_err());
    assert!(matches!(
        confine.place(Path::new("/etc/hostname")),
        Ok(Place::Outside)
    ));
}

#[test]
#[cfg(all(unix, feature = "sass"))]
fn a_linked_file_is_known_by_its_target() {
    let (tmp, confine) = project(&[]);
    crate::fs::create_dir_all(tmp.path().join("assets/vendor")).expect("mkdir");
    crate::fs::write(tmp.path().join("assets/vendor/app.scss"), "").expect("write");
    crate::fs::symlink("vendor/app.scss", tmp.path().join("assets/app.scss")).expect("link");

    let real = confine
        .canonicalize(&tmp.path().join("assets/app.scss"), &Refused::default())
        .expect("canonical");

    assert_eq!(
        real,
        crate::fs::plain(crate::fs::canonical(tmp.path().join("assets/vendor/app.scss")).unwrap())
    );
}

#[test]
#[cfg(all(unix, feature = "sass"))]
fn a_link_out_of_the_project_has_no_canonical_name() {
    let (tmp, confine) = project(&[]);
    let outside = tempfile::tempdir().expect("tempdir");
    crate::fs::write(outside.path().join("x.scss"), "").expect("write");
    crate::fs::symlink(
        outside.path().join("x.scss"),
        tmp.path().join("assets/x.scss"),
    )
    .expect("link");

    assert!(
        confine
            .canonicalize(&tmp.path().join("assets/x.scss"), &Refused::default())
            .is_err()
    );
}

#[test]
#[cfg(all(unix, feature = "sass"))]
fn a_probe_that_cannot_look_answers_no_and_keeps_why() {
    let (tmp, confine) = project(&[]);
    let looped = tmp.path().join("assets/loop.scss");
    crate::fs::symlink(&looped, &looped).expect("link");
    let refused = Refused::default();

    assert!(!confine.is_file(&looped, &refused));
    assert!(matches!(
        refused.take(),
        Some(crate::error::BaudelaireErrorKind::Fs(_))
    ));
}

#[test]
fn a_failed_read_hands_the_compiler_a_stand_in_and_keeps_why() {
    let (tmp, confine) = project(&[]);
    let refused = Refused::default();

    assert!(
        confine
            .read(&tmp.path().join("assets/gone.txt"), &refused)
            .is_err()
    );
    assert!(matches!(
        refused.take(),
        Some(crate::error::BaudelaireErrorKind::Fs(_))
    ));
}
