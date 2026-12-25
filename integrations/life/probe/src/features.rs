//! Pozostałe urządzenia Logitech z HID++. Tylko odczyt.

use std::rc::Rc;

use anyhow::Result;
use lifengine_device::gadget::Session;
use lifengine_device::hidpp::{Channel, Line, ports};

pub fn show() -> Result<()> {
    let mut found = 0;
    for port in ports() {
        let Some(channel) = Channel::open(&port).map(Rc::new) else {
            continue;
        };
        for line in Line::all(&port, &channel) {
            if let Ok(session) = Session::open(line, port.product) {
                println!("{:#?}", session.gadget);
                found += 1;
            }
        }
    }
    println!("Znalezione urządzenia poza kierownicą: {found}");
    Ok(())
}
