use fefw_data::{DataError, Sources};
use std::path::PathBuf;

fn write_ini(dir: &std::path::Path, text: &str) -> PathBuf {
    let p = dir.join("fefw.ini");
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn ini_reads_fs_section() {
    let d = tempfile::tempdir().unwrap();
    let ini = write_ini(
        d.path(),
        "[fefw]\nromfs = nope\n\n[fs]\n; comment\nromfs = C:/x/romfs\n# other\nmods = C:/x/mods\n[log]\nmods = z\n",
    );
    let s = Sources::from_ini(&ini).unwrap();
    assert_eq!(s.romfs, PathBuf::from("C:/x/romfs"));
    assert_eq!(s.mods, Some(PathBuf::from("C:/x/mods")));
}

#[test]
fn ini_relative_paths() {
    let d = tempfile::tempdir().unwrap();
    let ini = write_ini(d.path(), "[fs]\nromfs = dump/romfs\n");
    let s = Sources::from_ini(&ini).unwrap();
    assert_eq!(s.romfs, d.path().join("dump/romfs"));
    assert_eq!(s.mods, None);
}

#[test]
fn ini_without_romfs() {
    let d = tempfile::tempdir().unwrap();
    let ini = write_ini(d.path(), "[fs]\nmods = a\n");
    assert!(matches!(
        Sources::from_ini(&ini),
        Err(DataError::Missing(_))
    ));
}

#[test]
fn find_honours_env() {
    let with = tempfile::tempdir().unwrap();
    std::fs::create_dir(with.path().join("GameData")).unwrap();
    let without = tempfile::tempdir().unwrap();
    let old_ini = std::env::var_os("FEFW_INI");
    let old_romfs = std::env::var_os("FEFW_ROMFS");
    // SAFETY: this is the only test in this binary that touches the environment.
    unsafe {
        std::env::remove_var("FEFW_INI");
        std::env::set_var("FEFW_ROMFS", with.path());
    }
    let a = Sources::find(None);
    unsafe { std::env::set_var("FEFW_ROMFS", without.path()) };
    let b = Sources::find(None);
    // with neither variable set, the caller's default ini is used
    unsafe { std::env::remove_var("FEFW_ROMFS") };
    let ini = with.path().join("fefw.ini");
    std::fs::create_dir_all(with.path().join("rom/GameData")).unwrap();
    std::fs::write(&ini, "[fs]\nromfs=rom\n").unwrap();
    let c = Sources::find(Some(&ini));
    let d = Sources::find(Some(&with.path().join("none.ini")));
    unsafe {
        match old_ini {
            Some(v) => std::env::set_var("FEFW_INI", v),
            None => std::env::remove_var("FEFW_INI"),
        }
        match old_romfs {
            Some(v) => std::env::set_var("FEFW_ROMFS", v),
            None => std::env::remove_var("FEFW_ROMFS"),
        }
    }
    let a = a.unwrap();
    assert_eq!(a.romfs, with.path());
    assert_eq!(a.mods, None);
    assert!(b.is_none());
    assert_eq!(c.unwrap().romfs, with.path().join("rom"));
    assert!(d.is_none());
}
