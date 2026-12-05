//! Component tests for the filesystem abstraction layer.
// Panicking immediately on fixture failure identifies the specific test case; unwrap/expect are allowed here.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

use super::mem::MemFs;
use super::real::RealFs;
use super::{DeviceId, EntryKind, FsBackend};

#[test]
fn mem_fs_stat_root_returns_device() {
    let fs = MemFs::builder().dir("/w").build();
    assert_eq!(
        fs.stat_root(Path::new("/w")).expect("root exists"),
        DeviceId(1)
    );
}

#[test]
fn mem_fs_stat_root_fails_for_missing_dir() {
    let fs = MemFs::builder().dir("/w").build();
    assert!(fs.stat_root(Path::new("/missing")).is_err());
}

#[test]
fn mem_fs_read_dir_lists_direct_children_only() {
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .file("/w/a/f.txt", 100)
        .file("/w/top.txt", 20)
        .build();
    let entries: Vec<String> = fs
        .read_dir(Path::new("/w"))
        .expect("readable")
        .map(|entry| entry.expect("entry").name)
        .collect();
    assert_eq!(entries, vec!["a", "top.txt"]);
}

#[test]
fn mem_fs_denied_dir_returns_permission_error() {
    let fs = MemFs::builder().dir("/w").denied("/w/secret").build();
    let error = match fs.read_dir(Path::new("/w/secret")) {
        Ok(_) => panic!("expected permission error"),
        Err(error) => error,
    };
    assert_eq!(error.kind, crate::domain::EntryErrorKind::PermissionDenied);
}

#[test]
fn mem_fs_fail_after_injects_failure() {
    let fs = MemFs::builder().dir("/w").fail_after(1).build();
    assert!(fs.read_dir(Path::new("/w")).is_err());
}

#[test]
fn mem_fs_same_device_compares_ids() {
    let fs = MemFs::builder().build();
    assert!(fs.same_device(DeviceId(1), DeviceId(1)));
    assert!(!fs.same_device(DeviceId(1), DeviceId(2)));
}

#[test]
fn real_fs_walk_reads_temp_dir() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("a.txt"), b"hello").expect("write");
    std::fs::create_dir(dir.path().join("sub")).expect("mkdir");

    let fs = RealFs;
    assert!(fs.stat_root(dir.path()).is_ok());
    let entries: Vec<String> = fs
        .read_dir(dir.path())
        .expect("readable")
        .map(|entry| entry.expect("stat").name)
        .collect();
    assert!(entries.contains(&"a.txt".to_owned()));
    assert!(entries.contains(&"sub".to_owned()));
}

#[test]
fn real_fs_symlinks_are_not_followed() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("target.txt"), b"x").expect("write");
    std::fs::create_dir(dir.path().join("sub")).expect("mkdir");
    std::os::unix::fs::symlink("target.txt", dir.path().join("link_file")).expect("symlink");
    std::os::unix::fs::symlink("sub", dir.path().join("link_dir")).expect("symlink");

    let fs = RealFs;
    let entries: Vec<_> = fs
        .read_dir(dir.path())
        .expect("readable")
        .map(|entry| entry.expect("stat"))
        .collect();
    for name in ["link_file", "link_dir"] {
        let stat = entries
            .iter()
            .find(|entry| entry.name == name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(stat.kind, EntryKind::Symlink);
    }
}

#[test]
fn debug_mount_children() {
    let fs = MemFs::builder()
        .dir("/w")
        .mount("/w/mnt", DeviceId(2))
        .file("/w/mnt/f", 1000)
        .build();
    let children: Vec<String> = fs
        .read_dir(Path::new("/w/mnt"))
        .expect("readable")
        .map(|e| e.expect("e").name)
        .collect();
    assert_eq!(children, vec!["f".to_owned()]);
}

#[test]
fn real_fs_permission_skips_when_root() {
    // Permission bits do not apply when running as root; skip and print the reason.
    if running_as_root() {
        eprintln!("skip real_fs_permission: running as root");
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    let secret = dir.path().join("secret");
    std::fs::create_dir(&secret).expect("mkdir");
    std::fs::write(secret.join("f"), b"x").expect("write");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).expect("chmod");

    let fs = RealFs;
    let result = fs.read_dir(&secret);
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o755)).expect("restore");
    assert!(result.is_err(), "permission denied should be reported");
}

fn running_as_root() -> bool {
    // Test helper only: use /usr/bin/id -u to decide, avoiding a libc dependency.
    std::process::Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|s| s.trim().parse::<u32>().ok())
        == Some(0)
}

#[test]
fn real_fs_hardlink_shares_inode() {
    let dir = tempfile::tempdir().expect("temp dir");
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::write(&a, b"hello").expect("write");
    std::fs::hard_link(&a, &b).expect("hard link");
    let fs = RealFs;
    let stats: Vec<_> = fs
        .read_dir(dir.path())
        .expect("readable")
        .map(|e| e.expect("stat"))
        .collect();
    assert_eq!(stats.len(), 2);
    assert_eq!(stats[0].inode, stats[1].inode);
    assert!(stats.iter().all(|s| s.nlink == Some(2)));
}

#[test]
fn real_fs_sparse_reports_smaller_blocks() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("sparse");
    let file = std::fs::File::create(&path).expect("create");
    file.set_len(1 << 20).expect("set len");
    let fs = RealFs;
    let stat = fs
        .read_dir(dir.path())
        .expect("readable")
        .map(|e| e.expect("stat"))
        .next()
        .expect("one entry");
    assert_eq!(stat.size, 1 << 20);
    let blocks = stat.blocks.expect("blocks available");
    assert!(blocks * 512 < stat.size, "sparse file uses fewer blocks");
}

#[test]
fn real_fs_non_utf8_name_is_lossy() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().expect("temp dir");
    // Some filesystems (for example, APFS) reject certain invalid UTF-8 byte sequences; try each and record the result.
    let mut created = false;
    for byte in [0xff, 0xfe, 0x80, 0xc0] {
        let bytes = [b'f', byte, b'x'];
        let name = std::ffi::OsStr::from_bytes(&bytes);
        let path = dir.path().join(name);
        if std::fs::write(&path, b"x").is_ok() {
            created = true;
            break;
        }
    }
    if !created {
        eprintln!("skip real_fs_non_utf8_name_is_lossy: filesystem rejects invalid UTF-8 names");
        return;
    }
    let fs = RealFs;
    let names: Vec<String> = fs
        .read_dir(dir.path())
        .expect("readable")
        .map(|entry| entry.expect("stat").name)
        .collect();
    assert!(
        names.iter().any(|name| name.contains('\u{fffd}')),
        "lossy conversion: {names:?}"
    );
}
