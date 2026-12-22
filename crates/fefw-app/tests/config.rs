use fefw_app::model::config::*;
use fefw_app::model::stats::parse_per_level;
use std::fs;
use std::path::PathBuf;

fn s(v: &[&str]) -> impl Iterator<Item = String> {
    v.iter().map(|x| x.to_string()).collect::<Vec<_>>().into_iter()
}

#[test]
fn config_round_trip() {
    let d = tempfile::tempdir().unwrap();
    let c = Config {
        last_dir: Some(PathBuf::from("x")),
        theme: Theme::Light,
        accent: Some("#fff".into()),
        ini: Some("x/fefw.ini".into()),
        stat_budget: true,
        points_per_level: 12,
    };
    c.store(d.path()).unwrap();
    assert_eq!(Config::load(d.path()), c);
    fs::write(d.path().join("settings.json"), b"garbage{").unwrap();
    let g = Config::load(d.path());
    assert_eq!(g, Config::default());
    assert_eq!(g.theme, Theme::Dark);
}

#[test]
fn args_parse() {
    let a = Args::parse(s(&["--dir", "x", "--ini", "y"])).unwrap();
    assert_eq!(a.dir, Some(PathBuf::from("x")));
    assert_eq!(a.ini, Some(PathBuf::from("y")));
    assert!(Args::parse(s(&["--bogus"])).is_err());
    assert!(Args::parse(s(&["--dir"])).is_err());
    assert_eq!(Args::parse(s(&[])).unwrap(), Args::default());
}

fn recomp(root: &std::path::Path) -> PathBuf {
    let r = root.join("recomp");
    fs::create_dir_all(r.join("save/account/0123/000")).unwrap();
    fs::write(r.join("save/account/0123/000/Auto"), b"x").unwrap();
    fs::create_dir_all(r.join("save/account/9999/000")).unwrap();
    r
}

#[test]
fn save_dirs_found() {
    let t = tempfile::tempdir().unwrap();
    let r = recomp(t.path());
    assert_eq!(save_dirs_under(&r), vec![r.join("save/account/0123/000")]);
}

#[test]
fn find_order() {
    let t = tempfile::tempdir().unwrap();
    let r = recomp(t.path());
    let cand = vec![r.clone()];
    let last = t.path().join("last");
    fs::create_dir_all(&last).unwrap();
    let cfg = Config {
        last_dir: Some(last.clone()),
        ..Config::default()
    };
    let args = Args {
        dir: Some(PathBuf::from("explicit")),
        ini: None,
    };
    assert_eq!(find_save_dir(&args, &cfg, &cand), Some(PathBuf::from("explicit")));
    let none = Args::default();
    assert_eq!(find_save_dir(&none, &cfg, &cand), Some(last));
    let gone = Config {
        last_dir: Some(t.path().join("gone")),
        ..Config::default()
    };
    assert_eq!(
        find_save_dir(&none, &gone, &cand),
        Some(r.join("save/account/0123/000"))
    );
    assert_eq!(find_save_dir(&none, &Config::default(), &[]), None);
}

#[test]
fn eden_dirs_found() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("a/b/04007EF01F8AE000/0123");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("Auto"), b"x").unwrap();
    fs::create_dir_all(t.path().join("a/b/04007EF01F8AE000/empty")).unwrap();
    assert_eq!(eden_save_dirs(&[t.path().to_path_buf()]), vec![d]);
}

#[test]
fn old_settings_load_with_budget_defaults() {
    let d = tempfile::tempdir().unwrap();
    let put = |t: &str| fs::write(d.path().join("settings.json"), t).unwrap();
    put(r#"{"theme":"Light"}"#);
    let c = Config::load(d.path());
    assert_eq!((c.theme, c.stat_budget, c.points_per_level), (Theme::Light, false, 5));
    put(r#"{"points_per_level":0}"#);
    assert_eq!(Config::load(d.path()).budget().per_level, 1);
    put(r#"{"points_per_level":999}"#);
    assert_eq!(Config::load(d.path()).budget().per_level, 50);
    // a non-number falls back to 5 and keeps the rest of the file
    put(r#"{"theme":"Light","points_per_level":"x"}"#);
    let c = Config::load(d.path());
    assert_eq!((c.theme, c.points_per_level), (Theme::Light, 5));
    assert!(c.budget().per_level == 5 && !c.budget().on);
    for ok in ["1", "50", " 7 "] {
        assert!(parse_per_level(ok).is_ok(), "{ok}");
    }
    for bad in ["0", "51", "x", "", "-1"] {
        assert!(parse_per_level(bad).is_err(), "{bad}");
    }
}
