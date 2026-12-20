use std::path::{Path, PathBuf};

use crate::fs::Root;

fn root(tmp: &tempfile::TempDir) -> Root {
    std::fs::create_dir_all(tmp.path().join("root")).unwrap();
    Root::open(tmp.path().join("root")).unwrap()
}

#[test]
fn files_come_back_relative_and_sorted() {
    let tmp = tempfile::tempdir().unwrap();
    let root = root(&tmp);
    for name in ["b.html", "a/z.html", "a/y.html"] {
        root.write_all(name, "").unwrap();
    }

    let files = root.beneath().files().unwrap();

    let expected: Vec<PathBuf> = ["a/y.html", "a/z.html", "b.html"].map(Into::into).into();
    assert_eq!(files, expected);
}

#[test]
fn skipped_subtrees_are_absent() {
    let tmp = tempfile::tempdir().unwrap();
    let root = root(&tmp);
    root.write_all("keep/a.html", "").unwrap();
    root.write_all("skip/nested/b.html", "").unwrap();

    let tree = root
        .beneath()
        .skipping(|dir: &Path| Ok(dir.ends_with("skip")))
        .tree()
        .unwrap();

    assert_eq!(tree.files, [PathBuf::from("keep/a.html")]);
    assert_eq!(tree.dirs, [PathBuf::from("keep")]);
}

#[test]
fn directories_come_children_first() {
    let tmp = tempfile::tempdir().unwrap();
    let root = root(&tmp);
    root.create_dir_all("a/b/c").unwrap();

    let tree = root.beneath().tree().unwrap();

    let expected: Vec<PathBuf> = ["a/b/c", "a/b", "a"].map(Into::into).into();
    assert_eq!(tree.dirs, expected);
}

#[test]
#[cfg(unix)]
fn a_link_out_of_the_root_is_omitted() {
    let tmp = tempfile::tempdir().unwrap();
    let root = root(&tmp);
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret"), "").unwrap();
    root.write("a.html", "").unwrap();
    std::os::unix::fs::symlink(&outside, tmp.path().join("root/dir")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret"), tmp.path().join("root/file")).unwrap();

    let files = root.beneath().files().unwrap();

    assert_eq!(files, [PathBuf::from("a.html")]);
}

#[test]
#[cfg(unix)]
fn a_link_that_stays_inside_is_followed_and_hides_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = root(&tmp);
    root.write_all("real/a.html", "").unwrap();
    std::os::unix::fs::symlink("real", tmp.path().join("root/alias")).unwrap();

    let files = root.beneath().files().unwrap();

    assert_eq!(
        files,
        [PathBuf::from("alias/a.html"), PathBuf::from("real/a.html")]
    );
    assert!(files.iter().all(|file| root.is_file(file)));
}

#[test]
#[cfg(unix)]
fn a_cycle_ends_the_branch() {
    let tmp = tempfile::tempdir().unwrap();
    let root = root(&tmp);
    root.write_all("posts/a.typ", "").unwrap();
    std::os::unix::fs::symlink("..", tmp.path().join("root/posts/loop")).unwrap();

    let files = root.beneath().files().unwrap();

    assert_eq!(files, [PathBuf::from("posts/a.typ")]);
}
