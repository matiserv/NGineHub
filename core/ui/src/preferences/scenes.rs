//! Zapisane wyglądy wspólnego RGB. Te same wybierają reguły i inne programy.
use super::*;
use crate::{field::text_field, remote};

impl Settings {
    /// Tylko w hubie, bo zapisane wyglądy dotyczą całego biurka.
    pub(super) fn scenes(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !crate::in_hub(cx) {
            return None;
        }
        let scenes = remote::scenes(cx);
        let tiles: Vec<_> = scenes
            .list
            .iter()
            .map(|scene| {
                let id = scene.id;
                let apply = button(
                    format!("scene-{id}"),
                    scene.name.clone(),
                    supported(&scene.profile),
                    cx,
                    move |view: &mut Self, cx| {
                        let done = remote::user_scene(id, cx);
                        view.notice = done.is_err().then(|| t!("hub.save_error"));
                    },
                );
                let remove = icon_button(
                    format!("scene-remove-{id}"),
                    Icon::Trash,
                    t!("scenes.remove"),
                    true,
                    cx,
                    move |view: &mut Self, cx| {
                        let saved = remote::edit_scenes(cx, |scenes| {
                            scenes.list.retain(|scene| scene.id != id);
                            scenes.save()
                        });
                        view.notice = (!saved).then(|| t!("hub.save_error"));
                    },
                );
                row().gap_1().child(apply).child(remove)
            })
            .collect();
        let ready = !self.scene.trim().is_empty() && supported(&self.draft);
        let save = row()
            .gap_2()
            .child(div().flex_1().child(text_field(
                "scene-name",
                &self.scene,
                t!("scenes.name"),
                self,
                cx,
                |view, text, _| view.scene = text,
            )))
            .child(button(
                "scene-save",
                t!("scenes.save"),
                ready,
                cx,
                |view: &mut Self, cx| {
                    let mut profile = view.draft;
                    profile.enabled = true;
                    let script = view.scripts.source(profile.mode);
                    let clip = match view.media.source_clip(&profile, script) {
                        Ok(clip) => clip,
                        Err(message) => {
                            view.notice = Some(message);
                            return;
                        }
                    };
                    let saved = remote::edit_scenes(cx, |scenes| {
                        scenes.save_look(&view.scene, profile, clip, script)
                    });
                    if saved {
                        view.scene.clear();
                    }
                    view.notice = (!saved).then(|| t!("hub.save_error"));
                },
            ));
        Some(
            card(t!("scenes.title"))
                .child(hint(t!("scenes.hint")))
                .when_some(remote::lighting_program(cx), |card, name| {
                    card.child(hint(t!("remote.leased", name)))
                })
                .when(!tiles.is_empty(), |card| {
                    card.child(row().flex_wrap().gap_3().children(tiles))
                })
                .child(save),
        )
    }
}
