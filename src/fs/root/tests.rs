use std::io;

use super::Root;
use crate::error::Op;
use crate::error::fs::FsError;

fn site() -> (tempfile::TempDir, Root) {
    let tmp = tempfile::tempdir().unwrap();
    crate::fs::create_dir_all(tmp.path().join("root")).unwrap();
    crate::fs::write(tmp.path().join("secret"), "s3cret").unwrap();
    let root = Root::open(tmp.path().join("root")).unwrap();
    (tmp, root)
}

#[test]
fn a_file_reads_back_through_its_root() {
    let (_tmp, root) = site();

    root.write_all("a/b/c.txt", "hi").unwrap();

    assert_eq!(root.read_to_string("a/b/c.txt").unwrap(), "hi");
    assert!(root.is_file("a/b/c.txt").unwrap());
    assert!(root.is_dir("a/b").unwrap());
}

#[test]
fn a_missing_file_is_not_an_escape() {
    let (_tmp, root) = site();

    let err = root.read("nope").unwrap_err();

    assert!(!err.escaped());
    assert_eq!(err.kind(), io::ErrorKind::NotFound);
}

#[test]
#[cfg(unix)]
fn a_symlink_out_of_the_root_is_an_escape() {
    let (tmp, root) = site();
    crate::fs::symlink(tmp.path().join("secret"), tmp.path().join("root/leak")).unwrap();
    crate::fs::symlink(tmp.path(), tmp.path().join("root/up")).unwrap();

    for rel in ["leak", "up/secret"] {
        let err = root.read(rel).unwrap_err();
        assert!(err.escaped(), "{rel}: {err}");
    }
    assert!(root.write("up/planted", "x").unwrap_err().escaped());
    assert!(!crate::fs::exists(tmp.path().join("planted")).unwrap());
}

#[test]
#[cfg(unix)]
fn a_symlink_inside_the_root_is_followed() {
    let (tmp, root) = site();
    root.write_all("real/a.txt", "a").unwrap();
    crate::fs::symlink("real", tmp.path().join("root/alias")).unwrap();

    assert_eq!(root.read_to_string("alias/a.txt").unwrap(), "a");
}

#[test]
fn a_parent_or_absolute_path_is_refused() {
    let (tmp, root) = site();
    let absolute = tmp.path().join("secret");

    assert!(root.read("../secret").unwrap_err().escaped());
    assert!(root.read(&absolute).unwrap_err().escaped());
    assert!(root.write("../planted", "x").unwrap_err().escaped());
    assert!(!crate::fs::exists(tmp.path().join("planted")).unwrap());
}

#[test]
fn a_real_permission_error_is_not_an_escape() {
    let denied = io::Error::from_raw_os_error(13);

    let err = FsError::rooted(Op::Read, "x", denied);

    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert!(!err.escaped());
}

#[test]
fn a_permission_error_without_an_errno_is_an_escape() {
    let refused = io::Error::new(io::ErrorKind::PermissionDenied, "a path led outside");

    assert!(FsError::rooted(Op::Read, "x", refused).escaped());
}

#[test]
fn the_error_names_the_path_under_the_root() {
    let (_tmp, root) = site();

    let msg = root.read("gone.txt").unwrap_err().to_string();

    assert!(msg.contains("root/gone.txt"), "{msg}");
}

#[test]
fn entries_are_sorted_and_relative_to_the_root() {
    let (_tmp, root) = site();
    for name in ["d/c", "d/a", "d/b"] {
        root.write_all(name, "").unwrap();
    }

    let names = root.entries("d").unwrap();

    assert_eq!(
        names,
        [std::path::PathBuf::from("d/a"), "d/b".into(), "d/c".into()]
    );
    assert_eq!(root.entries("").unwrap(), [std::path::PathBuf::from("d")]);
}

#[test]
fn a_rename_and_a_copy_cross_roots() {
    let (tmp, root) = site();
    let other = Root::create(tmp.path().join("other/deep")).unwrap();
    root.write("a", "1").unwrap();

    root.copy("a", &other, "b").unwrap();
    root.rename("a", &other, "c").unwrap();

    assert_eq!(other.read_to_string("b").unwrap(), "1");
    assert_eq!(other.read_to_string("c").unwrap(), "1");
    assert!(!root.exists("a").unwrap());
}

#[test]
fn a_modified_time_is_stamped_through_the_root() {
    let (_tmp, root) = site();
    root.write("a", "1").unwrap();
    let then = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);

    root.set_modified("a", then).unwrap();

    assert_eq!(
        root.metadata("a").unwrap().modified().unwrap().into_std(),
        then
    );
}

#[test]
fn removal_stays_inside_the_root() {
    let (tmp, root) = site();
    root.write_all("d/x", "").unwrap();

    root.remove_dir_all("d").unwrap();

    assert!(!root.exists("d").unwrap());
    assert!(root.remove_file("../secret").unwrap_err().escaped());
    assert!(crate::fs::exists(tmp.path().join("secret")).unwrap());
}

#[test]
fn removing_an_empty_dir_that_is_not_there_leaves_the_tree_as_asked() {
    let (tmp, root) = site();
    crate::fs::create_dir_all(tmp.path().join("root/full")).unwrap();
    crate::fs::write(tmp.path().join("root/full/file"), "").unwrap();

    root.remove_empty_dir("gone").unwrap();
    root.remove_empty_dir("full").unwrap();

    assert!(root.is_dir("full").unwrap());
}

#[test]
#[cfg(unix)]
fn a_probe_through_a_link_out_is_an_escape_not_a_no() {
    let (tmp, root) = site();
    crate::fs::symlink(tmp.path().join("secret"), tmp.path().join("root/leak")).unwrap();

    assert!(root.exists("leak").unwrap_err().escaped());
}
