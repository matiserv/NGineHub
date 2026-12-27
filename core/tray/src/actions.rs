//! Biblioteka zasobnika ma po jednym odbiorcy kliknięć i menu na proces.
//! Kierujemy polecenia po identyfikatorze, nawet gdy działają dwa panele.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Once};
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent, menu::MenuEvent};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Quit,
    ToggleMic,
    Settings,
    Pause,
    Resume,
}

impl Action {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Quit => "quit",
            Self::ToggleMic => "mute",
            Self::Settings => "settings",
            Self::Pause => "pause",
            Self::Resume => "resume",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        [
            Self::Open,
            Self::Quit,
            Self::ToggleMic,
            Self::Settings,
            Self::Pause,
            Self::Resume,
        ]
        .into_iter()
        .find(|action| action.id() == id)
    }
}

type Handler = Arc<dyn Fn(Action) + Send + Sync>;
static HANDLERS: LazyLock<Mutex<HashMap<&'static str, Handler>>> = LazyLock::new(Default::default);

pub struct Listener(&'static str);

impl Drop for Listener {
    fn drop(&mut self) {
        HANDLERS.lock().unwrap().remove(self.0);
    }
}

fn dispatch(id: &str, action: Action) {
    let handler = HANDLERS.lock().unwrap().get(id).cloned();
    if let Some(handler) = handler {
        handler(action);
    }
}

/// Identyfikator ikony to `id`, a pozycji menu `id/akcja`. Lewy przycisk otwiera okno.
pub fn listen(id: &'static str, handle: impl Fn(Action) + Send + Sync + 'static) -> Listener {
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
                dispatch(id.as_ref(), Action::Open);
            }
        }));
        MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| {
            if let Some((id, action)) = event.id.as_ref().split_once('/')
                && let Some(action) = Action::from_id(action)
            {
                dispatch(id, action);
            }
        })));
    });
    HANDLERS.lock().unwrap().insert(id, Arc::new(handle));
    Listener(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn click_is_only_forwarded_to_the_named_panel() {
        let (send, recv) = std::sync::mpsc::channel();
        let _a = listen("panel-test-a", |_| panic!("unexpected event"));
        let b = listen("panel-test-b", move |action| send.send(action).unwrap());
        dispatch("panel-test-b", Action::Pause);
        assert_eq!(recv.try_recv().unwrap(), Action::Pause);
        drop(b);
        dispatch("panel-test-b", Action::Open);
        assert!(recv.try_recv().is_err());
    }
}
