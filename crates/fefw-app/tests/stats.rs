use fefw_app::model::stats::*;

#[test]
fn budget_and_points() {
    assert_eq!(budget(10, 5), 50);
    assert_eq!(budget(99, 50), 4950);
    assert_eq!(points(&[5, 5, 0, 4, 5, 2, 4, 3, 0]), 28);
    assert_eq!(points(&[5, 5, 0, 4, 5, 2, 4, 3, -3]), 25);
    assert_eq!(Budget::default(), Budget { on: false, per_level: 5 });
    assert_eq!(Budget::default().limit(10), None);
    assert_eq!(Budget { on: true, per_level: 5 }.limit(10), Some(50));
}

#[test]
fn slider_range_extends() {
    assert_eq!(slider_range(10, 4), (0, 10));
    assert_eq!(slider_range(10, 15), (0, 15));
    assert_eq!(slider_range(10, -2), (-2, 10));
    assert_eq!(slider_max(7), 7);
}

#[test]
fn budget_off_caps_at_level() {
    let s = [0i16; 9];
    assert!(can_set(&s, 1, 10, 10, None).is_ok());
    let e = can_set(&s, 1, 11, 10, None).unwrap_err();
    assert!(e.contains("up to the unit's level (10)"), "{e}");
    let e = can_set(&s, 1, -1, 10, None).unwrap_err();
    assert!(e.contains("cannot go below 0"), "{e}");
    assert_eq!(can_set(&s, 9, 1, 10, None).unwrap_err(), "No such stat");
}

#[test]
fn budget_on_stops_at_budget() {
    // sum 48, Str (index 1) = 5
    let s = [5, 5, 0, 4, 5, 2, 4, 3, 20];
    assert_eq!(points(&s), 48);
    assert!(can_set(&s, 1, 7, 10, Some(50)).is_ok());
    let e = can_set(&s, 1, 8, 10, Some(50)).unwrap_err();
    assert_eq!(e, "Only 2 stat point(s) left of 50");
    assert_eq!(max_allowed(&s, 1, 10, Some(50)), 7);
}

#[test]
fn over_budget_lowering_only() {
    let s = [6, 6, 0, 4, 5, 2, 4, 3, 22];
    assert_eq!(points(&s), 52);
    assert!(can_set(&s, 1, 5, 10, Some(50)).is_ok());
    let e = can_set(&s, 1, 7, 10, Some(50)).unwrap_err();
    assert!(e.contains("over its stat budget (52 / 50)"), "{e}");
    assert!(can_set(&s, 1, 6, 10, Some(50)).is_ok());
    assert_eq!(max_allowed(&s, 1, 10, Some(50)), 6);
}

#[test]
fn above_level_and_negative() {
    let mut s = [0i16; 9];
    s[1] = 15;
    assert!(can_set(&s, 1, 14, 10, None).is_ok());
    assert!(can_set(&s, 1, 16, 10, None).is_err());
    assert!(can_set(&s, 1, 15, 10, None).is_ok());
    assert_eq!(max_allowed(&s, 1, 10, None), 15);
    s[1] = -3;
    assert!(can_set(&s, 1, -3, 10, None).is_ok());
    assert!(can_set(&s, 1, 0, 10, None).is_ok());
    assert!(can_set(&s, 1, 4, 10, None).is_ok());
    for bad in [-4, -1] {
        let e = can_set(&s, 1, bad, 10, None).unwrap_err();
        assert!(e.contains("cannot go below 0"), "{e}");
    }
    assert_eq!(clamp_stat(&s, 1, -1, 10, None), -3);
}

#[test]
fn clamp_matches_can_set() {
    for level in [1u8, 10, 99] {
        for b in [None, Some(0), Some(10), Some(50)] {
            for old in [-3i16, 0, 5, 12, 120] {
                let mut s = [3i16; 9];
                s[1] = old;
                for new in -5..=130i32 {
                    let c = clamp_stat(&s, 1, new, level, b);
                    assert_eq!(
                        can_set(&s, 1, new, level, b).is_ok(),
                        i32::from(c) == new,
                        "level {level} budget {b:?} old {old} new {new}"
                    );
                    assert!(can_set(&s, 1, i32::from(c), level, b).is_ok());
                }
            }
        }
    }
}

#[test]
fn points_line_text() {
    let on = Budget { on: true, per_level: 5 };
    assert_eq!(points_line(38, 10, on), ("Points 38 / 50   (level 10 × 5)".to_string(), false));
    assert!(points_line(52, 10, on).1);
    assert_eq!(points_line(38, 10, Budget::default()), ("Points 38".to_string(), false));
}
