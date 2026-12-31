use super::*;
use crate::{
    config::Rgb,
    desk::{SyncFrame, media::ImageFrame, script::Program},
    layout::Element::*,
};
use std::fs;

#[test]
fn one_group_can_be_assigned_to_multiple_profiles_without_changing_the_selection() {
    let mut lib = Library::default();
    let a = lib.active;
    let b = lib.new_profile("B").unwrap();
    let c = lib.new_profile("C").unwrap();
    let desk = lib.add_group("Desk").unwrap();
    assert!(lib.toggle_member(desk, Keyboard.into()));
    assert!(lib.toggle_group_in(a, desk));
    assert!(lib.toggle_group_in(b, desk));
    assert!(!lib.toggle_group_in(0, desk));
    assert_eq!(lib.active, c);
    assert!(lib.effective_layout().includes(Mouse, None));
    for profile in [a, b] {
        assert!(lib.select(profile));
        assert!(lib.effective_layout().includes(Keyboard, None));
        assert!(!lib.effective_layout().includes(Mouse, None));
    }
    assert!(lib.toggle_group_in(a, desk));
    assert_eq!(lib.active, b);
    assert!(!lib.effective_layout().includes(Mouse, None));
}

fn solid(hue: f32) -> SyncProfile {
    SyncProfile {
        enabled: true,
        mode: SyncMode::Solid,
        color: Rgb::hue(hue),
        brightness: 1.0,
        ..SyncProfile::default()
    }
}

fn output_color(dir: &Path) -> Rgb {
    let output = Output::read(dir).unwrap();
    SyncFrame::new(output.sync, output.layout, Vec::new(), 0).color(Keyboard, 0.5)
}

#[test]
fn per_group_effects_project_by_instance_and_priority_preserving_base_and_hidden_slots() {
    let mut layout = Layout::default();
    layout.assign(Mouse, "A", "A");
    layout.assign(Mouse, "B", "B");
    let mice: Vec<_> = layout.slots(Mouse).collect();
    let base = solid(0.2);
    let mut lib = Library::new(base, layout.clone());
    let first = lib.add_group("First").unwrap();
    let second = lib.add_group("Second").unwrap();
    let third = lib.add_group("Inherited").unwrap();
    // Kolejność przypinania nie zmienia pierwszeństwa w bibliotece.
    for group in [third, second, first] {
        assert!(lib.toggle_group(group));
    }
    lib.toggle_member(first, mice[0]);
    lib.toggle_member(first, Ram.into());
    lib.toggle_member(second, mice[0]);
    lib.toggle_member(second, mice[1]);
    lib.toggle_member(third, Keyboard.into());
    let red = SyncProfile {
        enabled: false,
        pc: true,
        ..solid(0.)
    };
    let blue = solid(0.66);
    lib.active_mut().effects.insert(first, red);
    lib.active_mut().effects.insert(second, blue);
    let projected = lib.project(&layout);
    assert_eq!(projected.effects().count(), 2);
    assert!(projected.effect_for(Ram, None).is_none());
    assert!(!projected.includes(Ram, None));
    let frame = SyncFrame::new(base, projected.clone(), vec![], 0);
    assert!(!frame.animated());
    assert_eq!(frame.color(Keyboard, 0.1), base.color);
    assert_eq!(frame.instance_color(Mouse, Some("A"), 0.7), red.color);
    assert_eq!(frame.instance_point(Mouse, Some("B"), 0.2, 0.7), blue.color);
    let group = frame.for_group(first).unwrap();
    assert!(group.profile.enabled && !group.profile.pc);
    assert_eq!(group.at(layout.keyboard(0., 0.)), red.color);
    assert_eq!(
        serde_json::from_slice::<Layout>(&projected.encoded().unwrap()).unwrap(),
        projected
    );
    assert!(lib.toggle_group(first));
    assert_eq!(
        lib.effective_layout().effect_for(Mouse, Some("A")),
        Some(&blue)
    );
    assert!(lib.toggle_group(first));
    assert_eq!(
        lib.effective_layout().effect_for(Mouse, Some("A")),
        Some(&red)
    );
    lib.duplicate("B").unwrap();
    assert_eq!(lib.effective_layout(), projected);
    lib.new_profile("C").unwrap();
    assert!(lib.active().effects.is_empty());
    assert!(lib.remove_group(first));
    assert!(lib.profiles.iter().all(|p| !p.effects.contains_key(&first)));
}

#[test]
fn changing_only_group_effects_updates_output_and_rejects_invalid_sources() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let mut lib = Library::default();
    lib.active_mut().sync = solid(0.11);
    let id = lib.add_group("Keys").unwrap();
    lib.toggle_member(id, Keyboard.into());
    lib.toggle_group(id);
    lib.active_mut().effects.insert(id, solid(0.33));
    lib.write(path, true, None, None).unwrap();
    assert_eq!(output_color(path), Rgb::hue(0.33));
    let before = fs::read(path.join("desk.json")).unwrap();
    lib.active_mut().effects.insert(id, solid(0.77));
    lib.write(path, true, None, None).unwrap();
    assert_eq!(fs::read(path.join("desk.json")).unwrap(), before);
    assert_eq!(output_color(path), Rgb::hue(0.77));
    assert_eq!(Library::load_in(path).unwrap(), lib);
    let mut bad = serde_json::to_value(lib.effective_layout()).unwrap();
    bad["elements"][0]["effect"] = serde_json::json!(42);
    assert!(serde_json::from_value::<Layout>(bad).is_err());
    for mode in [
        SyncMode::Image,
        SyncMode::Script(Program::parse("color = white").unwrap().script()),
    ] {
        lib.active_mut().effects.get_mut(&id).unwrap().mode = mode;
        assert!(lib.write(path, true, None, None).is_err());
        assert_eq!(output_color(path), Rgb::hue(0.77));
    }
}

#[test]
fn profiles_keep_their_own_hue_and_geometry_across_switches() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    // Istniejące pliki bez biblioteki stają się profilem A.
    solid(0.13).save_in(dir).unwrap();
    let mut layout = Layout::default();
    layout.move_to(Mouse, 10.0, 20.0);
    fs::write(dir.join("layout.json"), layout.encoded().unwrap()).unwrap();
    let mut library = Library::load_in(dir).unwrap();
    let a = library.active;
    let group = library.add_group("Peryferia").unwrap();
    assert!(library.toggle_member(group, Keyboard.into()));
    assert!(library.toggle_group(group));
    let b = library.duplicate("B").unwrap();
    library.active_mut().sync = solid(0.84);
    library.active_mut().layout.move_to(Mouse, 24.0, 27.0);
    assert!(library.toggle_group(group));
    library.write(dir, false, None, None).unwrap();
    assert_eq!(output_color(dir), Rgb::hue(0.13));
    let mut library = Library::load_in(dir).unwrap();
    assert_eq!(library.active, b);
    library.write(dir, true, None, None).unwrap();
    assert_eq!(output_color(dir), Rgb::hue(0.84));
    assert_eq!(Output::read(dir).unwrap().layout.get(Mouse).x, 24.0);
    assert!(library.select(a));
    library.write(dir, true, None, None).unwrap();
    assert_eq!(output_color(dir), Rgb::hue(0.13));
    assert!(!Output::read(dir).unwrap().layout.includes(Mouse, None));
    let mut library = Library::load_in(dir).unwrap();
    assert_eq!(library.active().layout, layout);
    assert!(library.select(b));
    library.write(dir, true, None, None).unwrap();
    assert_eq!(output_color(dir), Rgb::hue(0.84));
    assert!(Output::read(dir).unwrap().layout.includes(Mouse, None));
}

#[test]
fn groups_select_the_union_of_visible_devices_by_identity_across_three_profiles() {
    let mut lib = Library::default();
    let first = lib.active;
    let layout = &mut lib.active_mut().layout;
    layout.assign(Mouse, "hid:A", "Twin #1");
    layout.assign(Mouse, "hid:B", "Twin #2");
    let mouse = layout.slots(Mouse).nth(1).unwrap();
    let left = lib.add_group("Biurko").unwrap();
    let right = lib.add_group("Obudowa").unwrap();
    assert!(lib.toggle_group(left));
    assert!(!lib.effective_layout().includes(Keyboard, None));
    assert!(lib.toggle_member(left, mouse));
    assert!(lib.toggle_member(right, Gpu.into()));
    assert!(lib.toggle_member(right, Ram.into())); // RAM nie jest widoczny.
    assert!(!lib.toggle_member(left, Mouse.into()));
    let second = lib.duplicate("B").unwrap();
    assert!(lib.toggle_group(right));
    let mut reversed = Layout::default();
    reversed.assign(Mouse, "hid:B", "New title");
    reversed.assign(Mouse, "hid:A", "Twin #1");
    lib.active_mut().layout = reversed;
    let visible = lib.effective_layout();
    assert!(visible.includes(Mouse, Some("hid:B")));
    assert!(!visible.includes(Mouse, Some("hid:A")));
    assert!(!visible.includes(Mouse, Some("hid:C")));
    assert!(visible.includes(Gpu, None));
    assert!(!visible.includes(Ram, None));
    assert!(!lib.active().sync.pc);
    let third = lib.new_profile("C").unwrap();
    assert!(lib.active().groups.is_empty());
    assert_eq!(lib.active().sync, SyncProfile::default());
    assert_eq!(lib.active().layout.slots(Mouse).count(), 2);
    assert!(lib.toggle_group(left));
    assert!(lib.toggle_member(left, Headset.into()));
    for id in [first, second, third] {
        assert!(lib.select(id));
        let layout = lib.effective_layout();
        assert!(layout.includes(Headset, None));
        assert!(layout.includes(Mouse, Some("hid:B")));
        assert!(!layout.includes(Mouse, Some("hid:A")));
        assert_eq!(layout.includes(Gpu, None), id == second);
    }
    assert!(lib.remove_group(left));
    assert!(lib.profiles.iter().all(|p| !p.groups.contains(&left)));
    assert!(lib.effective_layout().includes(Mouse, Some("hid:A")));
}

#[test]
fn invalid_names_and_ids_do_not_replace_existing_items() {
    let mut lib = Library::default();
    assert!(!lib.remove_profile(1));
    assert!(!lib.select(77));
    assert!(!lib.toggle_group(77));
    assert!(!lib.rename_group(77, "X"));
    assert_eq!(lib.add_group("   "), None);
    assert_eq!(lib.new_profile("abc\ndef"), None);
    assert_eq!(lib.new_profile(&"Ł".repeat(MAX_NAME + 1)), None);
    let id = lib.duplicate(" Łódź ").unwrap();
    assert_eq!(lib.active().name, "Łódź");
    assert_eq!(lib.duplicate("łódź"), None);
    assert!(!lib.rename_profile(id, "a"));
    assert!(lib.rename_profile(id, "New"));
    let group = lib.add_group("Biurko").unwrap();
    assert!(lib.rename_group(group, "Myszki"));
    assert_eq!(lib.add_group("myszki"), None);
    assert!(lib.remove_profile(id));
    assert_eq!(lib.active, 1);
    assert!(!lib.remove_group(22));
    lib.validate().unwrap();
}

#[test]
fn parallel_edits_and_remote_changes_are_detected_before_writing() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut first = Library::load_in(dir).unwrap();
    let mut stale = first.clone();
    first.add_group("Shared").unwrap();
    first.write(dir, false, None, None).unwrap();
    stale.active_mut().sync = solid(0.81);
    assert_eq!(
        stale.write(dir, true, None, None).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    assert_eq!(Library::load_in(dir).unwrap(), first);
    solid(0.49).save_in(dir).unwrap();
    assert_eq!(
        first.write(dir, true, None, None).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    assert_eq!(Library::load_in(dir).unwrap().active().sync, solid(0.49));
    assert_eq!(output_color(dir), Rgb::hue(0.49));
}

#[test]
fn script_and_image_are_retained_by_an_inactive_profile_and_cleaned_up_after_removal() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut library = Library::load_in(dir).unwrap();
    let mut clip = Clip::default();
    clip.push(70, ImageFrame::from_rgba(vec![12; media::PIXELS]).unwrap())
        .unwrap();
    let first = library.active;
    let picture = SyncProfile {
        mode: SyncMode::Image,
        image_id: 29,
        ..solid(0.5)
    };
    library.active_mut().sync = picture;
    let image = picture.files(dir).pop().unwrap();
    assert!(library.write(dir, true, None, None).is_err());
    assert!(!dir.join(FILE).exists());
    library.write(dir, true, Some(&clip), None).unwrap();
    let second = library.new_profile("B").unwrap();
    let source = "color = white";
    let script = Program::parse(source).unwrap().script();
    library.active_mut().sync = SyncProfile {
        mode: SyncMode::Script(script),
        ..solid(0.3)
    };
    assert!(library.write(dir, true, None, Some("bad")).is_err());
    assert_eq!(Output::read(dir).unwrap().sync, picture);
    library.write(dir, true, None, Some(source)).unwrap();
    // Starszy interfejs SyncProfile::apply również nie może usunąć skryptu.
    solid(0.12).apply_in(dir, None, None).unwrap();
    assert_eq!(fs::read_to_string(script.path(dir)).unwrap(), source);
    assert!(image.is_file());
    let mut library = Library::load_in(dir).unwrap();
    assert!(library.select(first));
    library.write(dir, true, None, None).unwrap();
    assert!(library.remove_profile(second));
    library.write(dir, false, None, None).unwrap();
    assert!(!script.path(dir).exists());
    assert!(image.is_file());
    library.active_mut().sync = solid(0.5);
    library.write(dir, true, None, None).unwrap();
    assert!(!image.exists());
}

#[test]
fn disable_honors_conflicts_and_does_not_replace_or_publish_drafts() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut lib = Library::default();
    lib.active_mut().sync = solid(0.35);
    lib.write(dir, true, None, None).unwrap();
    let mut stale = lib.clone();
    let before = fs::read(dir.join(FILE)).unwrap();
    lib.duplicate("B").unwrap();
    lib.active_mut().sync = solid(0.9);
    lib.active_mut().layout.set_visible(Mouse, false);
    let draft = lib.active().clone();
    lib.disable_in(dir).unwrap();
    assert_eq!(lib.active(), &draft);
    assert_eq!(fs::read(dir.join(FILE)).unwrap(), before);
    assert_eq!(
        lib.output_profile(),
        SyncProfile {
            enabled: false,
            ..solid(0.35)
        }
    );
    assert!(lib.output_layout().includes(Mouse, None));
    assert_eq!(
        stale.disable_in(dir).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    lib.write(dir, true, None, None).unwrap();
    assert_eq!(lib.output_profile(), solid(0.9));
    assert!(!lib.output_layout().includes(Mouse, None));
}

#[test]
fn a_save_waits_for_another_program_that_is_just_finishing_its_own() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut library = Library::load_in(dir).unwrap();
    library.add_group("Late").unwrap();
    let other = media::desk_lock(dir).unwrap();
    std::thread::scope(|scope| {
        let saving = scope.spawn(|| library.write(dir, false, None, None));
        std::thread::sleep(std::time::Duration::from_millis(40));
        assert!(!saving.is_finished());
        drop(other);
        saving.join().unwrap().unwrap();
    });
    // Program, który się zawiesił, nie zatrzymuje okna na długo.
    let _stuck = media::desk_lock(dir).unwrap();
    let start = std::time::Instant::now();
    let refused = library.write(dir, false, None, None).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::WouldBlock);
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn dedicated_pc_group_stays_separate_from_sdk_instances_and_unknown_parts() {
    for part in [Motherboard, Gpu, Ram] {
        let mut lib = Library::default();
        lib.active_mut().layout.set_visible(part, true);
        let group = lib.add_group("PC").unwrap();
        assert!(lib.toggle_member(group, part.into()));
        assert!(lib.toggle_group(group));
        lib.active_mut().effects.insert(group, solid(0.5));
        let layout = &mut lib.active_mut().layout;
        layout.assign_exact(part, "sdk-a", "Part");
        layout.assign_exact(part, "sdk-b", "Part");
        let slot = layout
            .slots(part)
            .find(|&s| layout.instance_id(s) == Some("sdk-a"))
            .unwrap();
        assert_ne!(
            layout.instance_placement(part, Some("sdk-a")),
            layout.instance_placement(part, Some("sdk-b"))
        );
        let active = lib.effective_layout();
        assert!(active.includes(part, None));
        assert_eq!(active.effect_for(part, None), Some(&solid(0.5)));
        assert!(!active.includes(part, Some("sdk-a")));
        assert!(!active.includes(part, Some("unknown")));

        assert!(lib.toggle_member(group, part.into()));
        assert!(lib.toggle_member(group, slot));
        let active = lib.effective_layout();
        assert!(!active.includes(part, None));
        assert!(active.includes(part, Some("sdk-a")));
        assert_eq!(active.effect_for(part, Some("sdk-a")), Some(&solid(0.5)));
        assert!(!active.includes(part, Some("sdk-b")));
    }
}

#[test]
fn exact_devices_cannot_inherit_a_group_by_name_or_by_device_type() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut lib = Library::default();
    lib.active_mut().layout.assign_exact(Mouse, "a", "Twin");
    let first = lib.active().layout.slots(Mouse).next().unwrap();
    let id = lib.add_group("Selected").unwrap();
    assert!(lib.toggle_member(id, first));
    assert!(lib.toggle_member(id, Keyboard.into()));
    assert!(lib.toggle_group(id));
    lib.active_mut().effects.insert(id, solid(0.5));
    lib.write(dir, true, None, None).unwrap();

    Library::follow_in(dir, |layout| {
        layout.assign_exact(Mouse, "b", "Twin");
        layout.assign_exact(Keyboard, "new", "Keyboard");
    })
    .unwrap();
    let layout = Library::load_in(dir).unwrap().effective_layout();
    assert!(layout.includes(Mouse, Some("a")));
    assert_eq!(layout.effect_for(Mouse, Some("a")), Some(&solid(0.5)));
    assert!(!layout.includes(Mouse, Some("b")));
    assert!(!layout.includes(Keyboard, Some("new")));
    assert_eq!(layout.effect_for(Mouse, Some("b")), None);
}

#[test]
fn usb_scan_follows_an_existing_mouse_but_does_not_opt_newcomers_into_the_group() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut lib = Library::default();
    lib.active_mut().layout.assign(Mouse, "old", "G502 HERO");
    let mouse = lib.active().layout.slots(Mouse).next().unwrap();
    let id = lib.add_group("Players").unwrap();
    lib.toggle_member(id, mouse);
    lib.toggle_group(id);
    lib.active_mut().effects.insert(id, solid(0.5));
    lib.duplicate("B").unwrap();
    lib.write(dir, true, None, None).unwrap();
    let scan = |layout: &mut Layout| {
        layout.reconcile(
            Mouse,
            &[
                ("usb", "Logitech G502 HERO"),
                ("extra", "SteelSeries Rival 5"),
            ],
        )
    };
    Library::follow_in(dir, scan).unwrap();
    let mut current = Library::load_in(dir).unwrap();
    let revision = current.revision;
    for profile in 1..=2 {
        assert!(current.select(profile));
        let projected = current.effective_layout();
        assert_eq!(&projected, current.output_layout());
        assert!(projected.includes(Mouse, Some("usb")));
        assert_eq!(projected.effect_for(Mouse, Some("usb")), Some(&solid(0.5)));
        assert_eq!(projected.effect_for(Mouse, Some("extra")), None);
        assert!(!projected.includes(Mouse, Some("extra")));
        assert!(!projected.includes(Mouse, Some("old")));
        assert!(current.active().layout.includes(Mouse, Some("extra")));
    }
    Library::follow_in(dir, scan).unwrap();
    assert_eq!(Library::load_in(dir).unwrap().revision, revision);
}

#[test]
fn invalid_geometry_duplicate_devices_and_dangling_links_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut library = Library::default();
    let id = library.add_group("Input").unwrap();
    library.toggle_member(id, Keyboard.into());
    library.toggle_group(id);
    library.write(dir, true, None, None).unwrap();
    let data = serde_json::to_value(&library).unwrap();
    for (field, invalid) in [
        (
            "/profiles/0/layout/elements/0/placement/x",
            serde_json::json!(-5),
        ),
        ("/profiles/0/groups/0", serde_json::json!(42)),
        ("/profiles/0/sync/brightness", serde_json::json!(1.5)),
        ("/active", serde_json::json!(7)),
        ("/version", serde_json::json!(2)),
        (
            "/groups/0/members",
            serde_json::json!([
                data["groups"][0]["members"][0],
                data["groups"][0]["members"][0]
            ]),
        ),
    ] {
        let mut value = data.clone();
        *value.pointer_mut(field).unwrap() = invalid;
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(dir.join(FILE), &bytes).unwrap();
        assert_eq!(
            Library::load_in(dir).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert!(library.write(dir, false, None, None).is_err());
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), bytes);
    }
}

#[test]
fn partial_file_replacement_rolls_back_created_and_updated_files() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let old = dir.join("old");
    let new = dir.join("new");
    fs::write(&old, b"before").unwrap();
    assert!(
        commit(vec![
            (old.clone(), b"after".to_vec()),
            (new.clone(), b"new".to_vec()),
            (dir.to_path_buf(), Vec::new()),
        ])
        .is_err()
    );
    assert_eq!(fs::read(&old).unwrap(), b"before");
    assert!(!new.exists());
}
