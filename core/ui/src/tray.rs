//! Biblioteka zasobnika ma po jednym odbiorcy kliknięć i menu na proces.
//! Kierujemy polecenia po identyfikatorze, nawet gdy działają dwa panele.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Once};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconEvent, menu::MenuEvent};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

type Handler = Arc<dyn Fn(&str) + Send + Sync>;
static HANDLERS: LazyLock<Mutex<HashMap<&'static str, Handler>>> = LazyLock::new(Default::default);

pub struct Listener(&'static str);

impl Drop for Listener {
    fn drop(&mut self) {
        HANDLERS.lock().unwrap().remove(self.0);
    }
}

fn dispatch(id: &str, action: &str) {
    let handler = HANDLERS.lock().unwrap().get(id).cloned();
    if let Some(handler) = handler {
        handler(action);
    }
}

/// Identyfikator ikony to `id`, a pozycji menu `id/akcja`. Lewy przycisk otwiera okno.
pub fn listen(id: &'static str, handle: impl Fn(&str) + Send + Sync + 'static) -> Listener {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        TrayIconEvent::set_event_handler(Some(|event| {
            if let TrayIconEvent::Click {
                id,
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                dispatch(id.as_ref(), "open");
            }
        }));
        MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| {
            if let Some((id, action)) = event.id.as_ref().split_once('/') {
                dispatch(id, action);
            }
        })));
    });
    HANDLERS.lock().unwrap().insert(id, Arc::new(handle));
    Listener(id)
}

pub fn icon(badge: ngine_core::badge::Badge, connected: bool, muted: bool) -> anyhow::Result<Icon> {
    picture(|size| badge.rgba(size, connected, muted))
}

/// Ikona w rozmiarze, którego używa teraz pasek zadań.
pub(crate) fn picture(draw: impl Fn(u32) -> Vec<u8>) -> anyhow::Result<Icon> {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    Ok(Icon::from_rgba(draw(size), size, size)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn click_is_only_forwarded_to_the_named_panel() {
        let (send, recv) = std::sync::mpsc::channel();
        let _a = listen("panel-test-a", |_| panic!("unexpected event"));
        let b = listen("panel-test-b", move |action| {
            send.send(action.to_owned()).unwrap()
        });
        dispatch("panel-test-b", "pause");
        assert_eq!(recv.try_recv().unwrap(), "pause");
        drop(b);
        dispatch("panel-test-b", "open");
        assert!(recv.try_recv().is_err());
    }
}
