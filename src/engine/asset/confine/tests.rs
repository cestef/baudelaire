use std::path::Path;

use super::{Confine, Place, Refused};
use crate::config::Config;

fn project(include: &[&str]) -> (tempfile::TempDir, Confine) {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(tmp.path().join("assets")).expect("mkdir");
    std::fs::write(tmp.path().join("assets/a.txt"), "listed").expect("write");
    std::fs::write(tmp.path().join("secret.txt"), "unlisted").expect("write");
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
    assert_eq!(refused.take().as_deref(), Some(path.as_path()));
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
        Place::Outside
    ));
}
