use super::*;

#[test]
fn only_suggested_batteries_hide_when_there_are_no_readings() {
    let mut grid = Grid::default();
    assert!(grid.hide_battery(false, 0));
    assert!(!grid.hide_battery(true, 0));
    assert!(!grid.hide_battery(false, 1));
    grid.edit(Edit::Remove(1));
    grid.edit(Edit::Add(Kind::Batteries));
    assert!(!grid.hide_battery(false, 0));
    grid.edit(Edit::Reset);
    grid.edit(Edit::Resize(1, 2));
    assert!(!grid.hide_battery(false, 0));
}

#[test]
fn edit_keeps_order_width_and_all_shared_metrics_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboard.json");
    let before = Grid::read(&path).unwrap();
    let mut grid = before.clone();
    grid.edit(Edit::Remove(0));
    for metric in Metric::ALL {
        grid.edit(Edit::Add(Kind::Metric(metric)));
    }
    let last = grid.widgets.len() - 1;
    let selected = grid.widgets[last].clone();
    grid.edit(Edit::Move(last, 0));
    assert_eq!(grid.widgets[0], selected);
    grid.edit(Edit::Resize(0, 2));
    grid.save(&path, &before).unwrap();
    assert_eq!(Grid::read(&path).unwrap(), grid);
    assert_eq!(grid.widgets[0].span, Some(2));
    grid.edit(Edit::Reset);
    assert_eq!(grid, before);
}

#[test]
fn duplicate_unknown_and_oversized_pins_cannot_be_saved() {
    let mut grid = Grid::default();
    let id = Kind::key("mouse", Some("private-usb-serial")).unwrap();
    assert_ne!(id, Kind::key("other", Some("private-usb-serial")).unwrap());
    assert_ne!(id, Kind::key("mouse", Some("another-serial")).unwrap());
    assert!(Kind::key("mouse", Some(" ")).is_none());
    assert!(Kind::key("mouse", None).is_none());
    grid.edit(Edit::Add(Kind::Pinned(id.clone())));
    let expected = grid.clone();
    grid.edit(Edit::Add(Kind::Pinned(id)));
    grid.edit(Edit::Add(Kind::Pinned("not-an-id".into())));
    grid.edit(Edit::Add(Kind::Lighting));
    grid.edit(Edit::Remove(usize::MAX));
    grid.edit(Edit::Resize(0, 0));
    grid.edit(Edit::Resize(0, 4));
    assert_eq!(grid, expected);
    assert!(
        !serde_json::to_string(&grid)
            .unwrap()
            .contains("private-usb-serial")
    );
    for i in 0..MAX_WIDGETS {
        grid.edit(Edit::Add(Kind::Pinned(interface_key(&i.to_string()))));
    }
    assert_eq!(grid.widgets.len(), MAX_WIDGETS);
    assert!(grid.valid());
    grid.widgets
        .push(Widget::new(Kind::Pinned(interface_key("excess"))));
    assert!(!grid.valid());
}

#[test]
fn bad_or_concurrent_layouts_are_never_silently_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboard.json");
    let before = Grid::default();
    let mut changed = before.clone();
    changed.edit(Edit::Move(0, 1));
    changed.save(&path, &before).unwrap();
    assert_eq!(
        before.save(&path, &before).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(Grid::read(&path).unwrap(), changed);
    for invalid in [
        "{".into(),
        r#"{"version":2,"widgets":[]}"#.into(),
        r#"{"version":1,"widgets":[{"kind":"lighting","span":0}]}"#.into(),
        r#"{"version":1,"widgets":[{"kind":"actions","span":1},{"kind":"actions","span":2}]}"#
            .into(),
        " ".repeat(MAX_BYTES as usize + 1),
    ] {
        fs::write(&path, &invalid).unwrap();
        assert!(Grid::read(&path).is_err());
        assert!(before.save(&path, &before).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
}

#[test]
fn responsive_defaults_and_manual_widths_fit_localized_cards() {
    for width in [820., 969., 970., 1200., 1319., 1320., 1360., 1920., 2560.] {
        let count = columns(width);
        let area = (width - SIDEBAR_WIDTH).min(1440.) - 48. - 16. * (count - 1) as f32;
        assert!(area / count as f32 >= 340.);
        let mut grid = Grid::default();
        assert_eq!(grid.widgets[3].span(count), count);
        assert_eq!(grid.widgets[2].span(count), if count == 2 { 2 } else { 1 });
        for desired in 1..=3 {
            grid.edit(Edit::Resize(2, desired));
            assert_eq!(grid.widgets[2].span(count), usize::from(desired).min(count));
            assert_eq!(grid.widgets[2].span(3), usize::from(desired));
        }
    }
}
