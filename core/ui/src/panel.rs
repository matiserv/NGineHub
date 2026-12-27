//! The package boundary for a mounted page. Only the common UI creates views
//! and content. Providers can select components and supply their state.
#[cfg(debug_assertions)]
pub mod preview;
use crate::widgets::{Icon, WidgetHost, banner, column, heading, primary};
use gpui::{AnyElement, AnyView, IntoElement, Render, Window, prelude::*, px};
pub use gpui::{App, AppContext, Context, Entity, Global, KeyDownEvent, SharedString};

#[derive(Clone)]
pub struct PanelView(pub(crate) AnyView);

impl PanelView {
    pub(crate) fn new<P: Render>(entity: Entity<P>) -> Self {
        Self(entity.into())
    }

    pub(crate) fn from_view(view: AnyView) -> Self {
        Self(view)
    }
}

/// A component selected from the common library. Deliberately no public
/// constructor, From<AnyElement> or From<Entity<_>> implementation.
pub struct Content(pub(crate) AnyElement);

impl Content {
    pub(crate) fn new(view: impl IntoElement) -> Self {
        Self(view.into_any_element())
    }

    pub fn with_header(self, control: Option<Self>) -> Self {
        match control {
            Some(control) => Self::new(column().gap_4().child(control.0).child(self.0)),
            None => self,
        }
    }

    pub fn message(title: &'static str, detail: &'static str) -> Self {
        Self::new(heading(title, detail))
    }
}

pub enum Status {
    Ready,
    Warning(&'static str),
    Loading(&'static str, &'static str),
    Offline {
        title: &'static str,
        detail: &'static str,
        action: &'static str,
    },
}

/// Multiple editors may use one service connection. Each mounted tab is
/// cheap and observes the same entity. Only the visible tab asks for content.
pub trait Controller: WidgetHost {
    type Section: Copy + 'static;
    fn activate(&mut self, section: Self::Section, width: f32, cx: &mut Context<Self>);
    fn status(&self) -> Status;
    fn start(&self);
    fn content(&self, cx: &mut Context<Self>) -> Content;
    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool;
}

struct Section<P: Controller> {
    state: Entity<P>,
    section: P::Section,
}

pub fn section<P: Controller>(state: &Entity<P>, section: P::Section, cx: &mut App) -> PanelView {
    PanelView::new(cx.new(|cx| {
        cx.observe(state, |_, _, cx| cx.notify()).detach();
        Section {
            state: state.clone(),
            section,
        }
    }))
}

impl<P: Controller> Render for Section<P> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width / px(1.);
        self.state.update(cx, |state, cx| {
            state.activate(self.section, width, cx);
            let body = match state.status() {
                Status::Loading(title, detail) => heading(title, detail).into_any_element(),
                Status::Offline {
                    title,
                    detail,
                    action,
                } => column()
                    .gap_4()
                    .items_center()
                    .justify_center()
                    .child(heading(title, detail))
                    .child(primary("start", Icon::Play, action, cx, |owner, _| {
                        owner.start()
                    }))
                    .into_any_element(),
                Status::Warning(message) => column()
                    .gap_4()
                    .child(banner(message))
                    .child(state.content(cx).0)
                    .into_any_element(),
                Status::Ready => state.content(cx).0,
            };
            column()
                .child(body)
                .track_focus(&state.focus)
                .on_key_down(cx.listener(|owner, event: &KeyDownEvent, _, cx| {
                    if owner.key(event, cx) {
                        cx.stop_propagation();
                    }
                }))
        })
    }
}
