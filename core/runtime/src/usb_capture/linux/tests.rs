use super::super::pcap::{LINK_USBMON, file_header};
use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn write(path: PathBuf, text: &str, mode: u32) {
    let mut missing: Vec<_> = path
        .ancestors()
        .skip(1)
        .take_while(|folder| !folder.exists())
        .collect();
    while let Some(folder) = missing.pop() {
        fs::create_dir(folder).unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(&path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Od pustego systemu do gotowego, przeszkoda po przeszkodzie.
#[test]
fn every_obstacle_has_its_own_state_and_advice() {
    let machine = tempfile::tempdir().unwrap();
    fs::set_permissions(machine.path(), fs::Permissions::from_mode(0o755)).unwrap();
    let at = |path: &str| machine.path().join(path.trim_start_matches('/'));
    let parts = at("/home/u/it's here/usb-capture");
    let roots = Roots {
        root: machine.path().into(),
        release: "6.18".into(),
        owner: rustix::process::geteuid().as_raw(),
    };
    let look = |agent| {
        let state = state(&roots, Some(3));
        (state, advise(state, &parts, Some(3), agent))
    };
    assert_eq!(look(None), (Availability::Unavailable, None));
    write(at("/sys/bus/usb/devices/readme"), "", 0o644);
    write(at("/lib/modules/6.17/modules.dep"), "", 0o644);
    assert_eq!(look(None), (Availability::Inactive, None));
    write(at("/lib/modules/6.18/modules.dep"), "", 0o644);
    assert_eq!(look(None), (Availability::Missing, None));
    write(
        at("/lib/modules/6.18/modules.dep"),
        "a/usbmon.ko.xz:\n",
        0o644,
    );
    let (state, advice) = look(None);
    assert_eq!(state, Availability::NotPermitted);
    assert_eq!(
        advice.unwrap(),
        "sudo modprobe usbmon && sudo chown \"$(id -un)\" /dev/usbmon3"
    );
    assert_eq!(advise(Availability::NotPermitted, &parts, None, None), None);

    write(at("/usr/bin/pkexec"), "", 0o4755);
    // Bez plików do instalacji nie ma czego radzić.
    assert_eq!(look(None), (Availability::HelperMissing, None));
    write(parts.join("nginehub-usbmon"), "", 0o755);
    let policy = Path::new(POLICY).file_name().unwrap();
    write(parts.join(policy), "", 0o644);
    let (state, advice) = look(None);
    assert_eq!(state, Availability::HelperMissing);
    let advice = advice.unwrap();
    assert!(advice.contains(r"/home/u/it'\''s here/usb-capture/nginehub-usbmon' /usr/lib/"));
    assert!(advice.ends_with(POLICY) && !advice.contains('\n'));

    write(at(HELPER), "", 0o777);
    write(at(POLICY), "", 0o644);
    assert_eq!(look(None), (Availability::Untrusted, Some(advice)));
    write(at(HELPER), "", 0o755);
    assert_eq!(look(None), (Availability::Ready, None));
    let terminal = Some("pkttyagent --process 77".into());
    assert_eq!(look(Some(77)), (Availability::Ready, terminal));
    assert_eq!(question(&roots, Some(3)), Prompt::PermissionAndModule);
    write(at("/dev/usbmon3"), "", 0o000);
    if roots.owner != 0 {
        assert_eq!(question(&roots, Some(3)), Prompt::Permission);
    }
    write(at("/dev/usbmon4"), "", 0o400);
    assert_eq!(question(&roots, Some(4)), Prompt::None);
    assert_eq!(question(&roots, Some(5)), Prompt::Permission);
    fs::remove_file(at("/usr/bin/pkexec")).unwrap();
    assert_eq!(super::state(&roots, Some(4)), Availability::Ready);
    assert_eq!(super::state(&roots, Some(5)), Availability::NotPermitted);
    if roots.owner != 0 {
        assert_eq!(look(None).0, Availability::NotPermitted);
    }
}

#[test]
fn the_stream_starts_exactly_like_the_shared_format() {
    assert_eq!(ngine_usbmon::file_header(), file_header(LINK_USBMON));
}

/// Odbiornik z klawiaturą i kanałem producenta.
fn receiver(devices: &Path, address: u8) {
    let folder = devices.join("1-3.2");
    let put = |name: &str, text: &str| write(folder.join(name), text, 0o644);
    put("busnum", "1\n");
    put("devnum", &format!("{address}\n"));
    put("idVendor", "046d\n");
    put("idProduct", "c52b\n");
    put("bcdDevice", "2411\n");
    for (number, protocol, end) in [("00", "01", "81"), ("01", "00", "82")] {
        let inside = format!("1-3.2:1.{}", &number[1..]);
        put(&format!("{inside}/bInterfaceNumber"), number);
        put(&format!("{inside}/bAlternateSetting"), " 0");
        put(&format!("{inside}/bInterfaceClass"), "03");
        put(&format!("{inside}/bInterfaceSubClass"), protocol);
        put(&format!("{inside}/bInterfaceProtocol"), protocol);
        put(&format!("{inside}/ep_{end}/bEndpointAddress"), end);
        put(&format!("{inside}/ep_{end}/bmAttributes"), "03");
    }
    let node = "1-3.2:1.1/0003:046D:C52B.0002";
    put(&format!("{node}/report_descriptor"), "\u{6}opis");
    let mouse = format!("{node}/0003:046D:4069.0003/uevent");
    put(&mouse, "HID_ID=1\nHID_NAME=MX Master\n");
}

#[test]
fn a_place_tells_the_parser_everything_sysfs_knows() {
    let devices = tempfile::tempdir().unwrap();
    receiver(devices.path(), 7);
    let place = place("key", Device::open(devices.path(), "1-3.2").unwrap());
    assert_eq!((place.bus, place.address), (Some(1), 7));
    assert_eq!((place.vid, place.pid), (0x046d, 0xc52b));
    let details = &place.details;
    assert_eq!(details.revision, Some(0x2411));
    assert_eq!(details.topology, "1-3.2");
    assert_eq!(details.behind, ["MX Master"]);
    assert_eq!(details.report_descriptors, [(1, b"\x06opis".to_vec())]);
    let ends: Vec<_> = details
        .endpoints
        .iter()
        .map(|end| (end.interface, end.address, end.transfer))
        .collect();
    assert_eq!(ends, [(0, 0x81, 3), (1, 0x82, 3)]);
    let keyboard = Interface {
        number: 0,
        class: 3,
        subclass: 1,
        protocol: 1,
    };
    assert_eq!(place.interfaces[0], keyboard);

    let watch = Watch(device(devices.path(), &place).unwrap());
    assert!(watch.is_here());
    fs::remove_dir_all(devices.path().join("1-3.2")).unwrap();
    assert!(!watch.is_here() && device(devices.path(), &place).is_none());
    receiver(devices.path(), 8);
    assert!(!watch.is_here() && device(devices.path(), &place).is_none());
}

#[test]
#[ignore = "Odczyt stanu usbmon na tym komputerze"]
fn this_computer_reports_the_state_of_usbmon() {
    eprintln!("{:?}, {:?}", availability(None), prompt(None));
    for usb in adapters::usb_instances() {
        eprintln!("{:04X}:{:04X} {:?}", usb.vid, usb.pid, find(&usb.id));
    }
}
