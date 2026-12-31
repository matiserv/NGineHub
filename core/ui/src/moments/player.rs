//! The decoder owns the playback clock. Only the current video frame lives
//! in the GPUI atlas. The original, including all its tracks, stays intact.
use super::*;
use crate::spatial::Spatial;
use gpui::{KeyDownEvent, ObjectFit, RenderImage, img, relative};
use ngine_core::moments::{
    Edit, Track,
    player::{Player, State},
};
use std::sync::Arc;

pub(super) struct Playback {
    clip: Clip,
    player: Option<Player>,
    state: State,
    edit: Edit,
    previous_gain: Vec<u32>,
    image: Option<Arc<RenderImage>>,
    first_render: bool,
    scheduled: bool,
    exported_here: bool,
    #[cfg(debug_assertions)]
    demo_time: std::time::Instant,
}

fn timestamp(ms: u64) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

impl Playback {
    fn new(clip: Clip, live: bool) -> Self {
        let player = live.then(|| Player::open(&clip));
        if let Some(player) = &player {
            player.play();
        }
        Self {
            edit: Edit::new(&clip),
            previous_gain: vec![100; clip.tracks.len()],
            state: State::default(),
            clip,
            player,
            image: None,
            first_render: true,
            scheduled: false,
            exported_here: false,
            #[cfg(debug_assertions)]
            demo_time: std::time::Instant::now(),
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Clips>) {
        if let Some(player) = &self.player {
            let next = player.snapshot();
            if let Some(frame) = &next.frame
                && !self
                    .state
                    .frame
                    .as_ref()
                    .is_some_and(|old| Arc::ptr_eq(old, frame))
                && let Some(data) =
                    image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.clone())
            {
                let image = Arc::new(RenderImage::new(vec![image::Frame::new(data)]));
                if let Some(old) = self.image.replace(image) {
                    let _ = window.drop_image(old);
                }
            }
            self.state = next;
        }
        #[cfg(debug_assertions)]
        if self.player.is_none() && self.state.playing {
            self.state.position_ms = (self.state.position_ms
                + self.demo_time.elapsed().as_millis() as u64)
                .min(self.edit.end_ms);
            self.state.playing = self.state.position_ms < self.edit.end_ms;
            self.demo_time = std::time::Instant::now();
        }
        if !self.scheduled && (self.state.playing || self.state.loading) {
            self.scheduled = true;
            crate::motion::preview(window, cx, |view, _, cx| {
                if let Some(p) = &mut view.playback {
                    p.scheduled = false;
                    cx.notify();
                }
            });
        }
    }

    fn pause(&mut self) {
        if let Some(player) = &self.player {
            player.pause();
        }
        self.state.playing = false;
    }

    fn play(&mut self) {
        if let Some(player) = &self.player {
            player.play();
        }
        #[cfg(debug_assertions)]
        if self.player.is_none() {
            if !(self.edit.start_ms..self.edit.end_ms).contains(&self.state.position_ms) {
                self.state.position_ms = self.edit.start_ms;
            }
            self.state.playing = true;
            self.demo_time = std::time::Instant::now();
        }
    }

    fn toggle(&mut self) {
        if self.state.playing {
            self.pause()
        } else {
            self.play()
        }
    }

    fn seek(&mut self, ms: u64) {
        // Paused scrubbing also reaches the discarded parts of the source,
        // so an earlier trim can be extended without resetting the mixer.
        self.pause();
        self.state.position_ms = ms.min(self.clip.duration_ms);
        if let Some(player) = &self.player {
            player.seek(self.state.position_ms);
        }
    }

    fn preview(&mut self) {
        self.seek(self.edit.start_ms);
        self.play();
    }

    fn apply(&mut self) {
        self.exported_here = false;
        if let Some(player) = &self.player {
            player.edit(self.edit.clone());
        }
    }

    fn trim(&mut self, start: bool) {
        self.pause();
        let minimum = self.clip.duration_ms.min(100);
        if start {
            self.edit.start_ms = self
                .state
                .position_ms
                .min(self.edit.end_ms.saturating_sub(minimum));
        } else {
            self.edit.end_ms = self.state.position_ms.max(self.edit.start_ms + minimum);
        }
        self.apply();
    }

    fn gain(&mut self, index: usize, level: u32) {
        if level != 0 {
            self.previous_gain[index] = level;
        }
        self.edit.gains[index] = level;
        self.apply();
    }

    fn mute(&mut self, index: usize) {
        let next = if self.edit.gains[index] == 0 {
            self.previous_gain[index]
        } else {
            0
        };
        self.gain(index, next);
    }

    fn reset(&mut self) {
        self.edit = Edit::new(&self.clip);
        self.previous_gain.fill(100);
        self.apply();
    }
}

impl Clips {
    pub(super) fn open_player(&mut self, id: &str) {
        let Some(clip) = self.state.clips.iter().find(|c| c.id == id) else {
            return;
        };
        self.playback = Some(Playback::new(clip.clone(), self.controller.is_some()));
        self.tab = Tab::Library;
        self.notice = None;
        self.confirm_clip = None;
        self.menu = None;
    }

    pub(super) fn close_player(&mut self, cx: &mut App) {
        if let Some(p) = self.playback.take()
            && let Some(image) = p.image
        {
            cx.drop_image(image, None);
        }
        self.notice = None;
        self.dragging = None;
    }

    fn control(&mut self, change: impl FnOnce(&mut Playback)) {
        if let Some(p) = &mut self.playback {
            change(p);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.playback else { return };
        let key = &event.keystroke;
        let mods = key.modifiers;
        if mods.alt || mods.control || mods.platform {
            return;
        }
        let step = if mods.shift { 100 } else { 1_000 };
        let position = p.state.position_ms;
        match key.key.as_str() {
            "escape" => self.close_player(cx),
            "space" => {
                if !event.is_held {
                    p.toggle();
                }
            }
            "home" => p.seek(p.edit.start_ms),
            "end" => p.seek(p.edit.end_ms),
            "left" => p.seek(position.saturating_sub(step)),
            "right" => p.seek(position.saturating_add(step)),
            "i" | "o" if self.state.exporting.as_ref() != Some(&p.clip.id) => {
                p.trim(key.key == "i")
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        if let (Some(p), Some(controller)) = (&mut self.playback, &self.controller)
            && self.state.exporting.is_none()
            && p.edit.valid(&p.clip)
        {
            p.pause();
            p.exported_here = controller.export(&p.clip.id, p.edit.clone());
            // Publish the reservation immediately. A quick retry can fail
            // with the same error before the next 400 ms controller poll.
            cx.global_mut::<background::Runtime>().snapshot = controller.snapshot();
        }
    }

    pub(super) fn export_status(&self) -> Option<Div> {
        if self.state.exporting.is_some() {
            let percent = self.state.export_percent.min(100);
            return Some(
                row()
                    .gap_3()
                    .child(hint(t!("moments.exporting", percent)))
                    .child(
                        div()
                            .flex_1()
                            .h(px(4.))
                            .rounded_full()
                            .bg(rgb(TRACK))
                            .child(
                                div()
                                    .rounded_full()
                                    .h_full()
                                    .bg(rgb(ACCENT))
                                    .w(relative(percent as f32 / 100.)),
                            ),
                    ),
            );
        }
        if let Some(error) = self.state.export_error {
            return Some(banner(message(error)));
        }
        self.state
            .exported
            .as_ref()
            .filter(|id| self.state.clips.iter().any(|c| &c.id == *id))
            .map(|_| hint(t!("moments.exported")).text_color(rgb(GOOD)))
    }
}

impl Clips {
    pub(super) fn player(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.playback.as_mut().unwrap();
        if p.first_render {
            window.focus(&self.controls.focus, cx);
            p.first_render = false;
        }
        p.refresh(window, cx);
        let p = self.playback.as_ref().unwrap();
        let locked = self.state.exporting.as_ref() == Some(&p.clip.id);
        let can_export = self.controller.is_some()
            && self.state.exporting.is_none()
            && p.state.error.is_none()
            && p.edit.valid(&p.clip);
        let export = if can_export {
            primary(
                "clip-export",
                Icon::Save,
                t!("moments.export"),
                cx,
                Self::export,
            )
        } else {
            button_with(
                "clip-export",
                Icon::Save,
                t!("moments.export"),
                false,
                cx,
                Self::export,
            )
        };
        let header = row()
            .gap_3()
            .child(button_with(
                "clip-back",
                Icon::Left,
                t!("moments.library"),
                true,
                cx,
                |v, cx| v.close_player(cx),
            ))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(card_title(p.clip.game.clone()).truncate())
                    .child(hint(library::date(p.clip.created_ms)).truncate()),
            )
            .child(icon_button(
                "clip-external",
                Icon::External,
                t!("moments.external"),
                self.controller.is_some(),
                cx,
                |v, _| {
                    if let Some(p) = &mut v.playback {
                        p.pause();
                        v.notice =
                            (!platform::play(&p.clip.movie)).then(|| t!("moments.open_error"));
                    }
                },
            ))
            .child(export);
        let mut page = panel_page().child(header);
        if let Some(notice) = self.notice {
            page = page.child(warning(notice));
        }
        if (p.exported_here || self.state.exporting.is_some())
            && let Some(status) = self.export_status()
        {
            page = page.child(status);
        }
        let viewport = window.viewport_size();
        let available = f32::from(viewport.width) - SIDEBAR_WIDTH - 48.;
        let stack = available < 680.;
        let side = (available * 0.3).clamp(266., 360.);
        let width = available - if stack { 0. } else { side + 16. };
        let height = ((width - 26.) * 9. / 16.)
            .min(f32::from(viewport.height) - 342.)
            .max(176.);
        let mut media = panel_box()
            .gap_2()
            .p_3()
            .min_w_0()
            .flex_1()
            .child(self.screen(p, height, cx))
            .child(self.scrubber(p, cx))
            .child(self.transport(p, cx));
        if !p.clip.markers.is_empty() {
            let events = p.clip.markers.iter().enumerate().map(|(i, m)| {
                let at = m.at_ms;
                let color = library::action(m.kind).1;
                let name = library::marker_label(m);
                row()
                    .gap_1p5()
                    .child(div().rounded_full().size(px(7.)).bg(rgb(color)))
                    .child(button(
                        format!("clip-marker-{i}"),
                        format!("{} · {name}", library::clock(at)),
                        p.state.error.is_none(),
                        cx,
                        move |v, _| v.control(|p| p.seek(at)),
                    ))
            });
            media = media
                .child(divider())
                .child(row().gap_3().flex_wrap().children(events));
        }
        media = media.child(hint(t!("moments.shortcuts")));
        let side = column()
            .gap_3()
            .min_w_0()
            .when(!stack, |d| d.w(px(side)).flex_none())
            .child(self.trim_controls(p, locked, cx))
            .child(self.mixer(p, locked, cx));
        let body = if stack {
            column().gap_3().child(media.flex_none()).child(side)
        } else {
            div().flex().items_start().gap_4().child(media).child(side)
        };
        device_page("moments-player", page.child(body))
            .track_focus(&self.focus)
            // Space controls playback even when focus is on a trim button.
            // Let focused gain sliders handle the arrow keys first.
            .capture_key_down(cx.listener(|v, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "space" {
                    v.key(event, window, cx);
                }
            }))
            .on_key_down(cx.listener(Self::key))
    }

    fn screen(&self, p: &Playback, height: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let mut view = row()
            .relative()
            .justify_center()
            .rounded_md()
            .overflow_hidden()
            .bg(rgb(SIDEBAR))
            .w_full()
            .h(px(height));
        if let Some(error) = p.state.error {
            return view.p_4().child(warning(message(error))).id("clip-video");
        }
        if let Some(image) = &p.image {
            view = view.child(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        } else if self.controller.is_some() {
            view = view.child(hint(t!("moments.loading")));
        } else {
            view = view.child(
                column()
                    .items_center()
                    .gap_2()
                    .child(icon(Icon::Film, 36., TRACK))
                    .child(badge(t!("hub.sync.stats_demo"), CHAT)),
            );
        }
        view.spatial_id("clip-video", cx)
            .cursor_pointer()
            .on_click(cx.listener(|v, _, _, cx| {
                v.control(Playback::toggle);
                cx.notify();
            }))
    }

    fn scrubber(&self, p: &Playback, cx: &mut Context<Self>) -> Div {
        let duration = p.clip.duration_ms.max(1);
        let at = |ms: u64| relative(ms.min(duration) as f32 / duration as f32);
        let marks = p.clip.markers.iter().map(|marker| {
            let (_, color) = library::action(marker.kind);
            div()
                .absolute()
                .left(at(marker.at_ms))
                .ml(px(-3.))
                .size(px(6.))
                .rounded_full()
                .bg(rgb(color))
        });
        let bar = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(6.))
            .right(px(6.))
            .child(
                div()
                    .absolute()
                    .top(px(12.))
                    .w_full()
                    .h(px(10.))
                    .rounded_sm()
                    .bg(rgb(TRACK))
                    .child(
                        div()
                            .absolute()
                            .left(at(p.edit.start_ms))
                            .w(at(p.edit.end_ms - p.edit.start_ms))
                            .h_full()
                            .rounded_sm()
                            .bg(faded(ACCENT, 0.42))
                            .child(div().absolute().left_0().w(px(2.)).h_full().bg(rgb(ACCENT)))
                            .child(
                                div()
                                    .absolute()
                                    .right_0()
                                    .w(px(2.))
                                    .h_full()
                                    .bg(rgb(ACCENT)),
                            ),
                    ),
            )
            .children(marks)
            .child(
                div()
                    .absolute()
                    .left(at(p.state.position_ms))
                    .ml(px(-1.))
                    .w(px(2.))
                    .top(px(7.))
                    .bottom_0()
                    .bg(rgb(TEXT))
                    .child(div().ml(px(-4.)).size(px(10.)).rounded_full().bg(rgb(TEXT))),
            );
        div()
            .relative()
            .h(px(30.))
            .child(bar)
            .when(p.state.error.is_none(), |d| {
                d.cursor_pointer().child(drag_area(
                    "clip-time".into(),
                    6.,
                    self,
                    cx,
                    move |v, (x, _), _| {
                        v.control(|p| p.seek((x * duration as f32).round() as u64));
                    },
                ))
            })
    }

    fn transport(&self, p: &Playback, cx: &mut Context<Self>) -> Div {
        let (symbol, text) = if p.state.playing {
            (Icon::Pause, t!("moments.pause"))
        } else if p.state.position_ms >= p.edit.end_ms {
            (Icon::Refresh, t!("moments.replay"))
        } else {
            (Icon::Play, t!("moments.play"))
        };
        let enabled = p.state.error.is_none();
        row()
            .gap_2()
            .flex_wrap()
            .child(button_with(
                "play-pause",
                symbol,
                text,
                enabled,
                cx,
                |v, _| v.control(Playback::toggle),
            ))
            .child(
                hint(format!(
                    "{} / {}",
                    timestamp(p.state.position_ms),
                    timestamp(p.clip.duration_ms)
                ))
                .font_family(MONO_FONT)
                .text_color(rgb(TEXT)),
            )
            .child(div().flex_1())
            .child(icon_button(
                "clip-start",
                Icon::Left,
                t!("moments.to_start"),
                enabled,
                cx,
                |v, _| v.control(|p| p.seek(p.edit.start_ms)),
            ))
            .child(icon_button(
                "clip-end",
                Icon::Right,
                t!("moments.to_end"),
                enabled,
                cx,
                |v, _| v.control(|p| p.seek(p.edit.end_ms)),
            ))
    }

    fn trim_controls(&self, p: &Playback, locked: bool, cx: &mut Context<Self>) -> Div {
        let mut trim = card_with(
            t!("moments.trim"),
            icon_button(
                "clip-reset",
                Icon::Undo,
                t!("moments.reset"),
                !locked,
                cx,
                |v, _| v.control(Playback::reset),
            ),
        )
        .p_3()
        .gap_2();
        for (start, label, ms) in [
            (true, t!("moments.trim_start"), p.edit.start_ms),
            (false, t!("moments.trim_end"), p.edit.end_ms),
        ] {
            trim = trim.child(
                row()
                    .gap_1()
                    .justify_between()
                    .child(button(
                        format!("clip-set-{start}"),
                        label,
                        !locked,
                        cx,
                        move |v, _| v.control(|p| p.trim(start)),
                    ))
                    .child(hint(timestamp(ms)).font_family(MONO_FONT)),
            );
        }
        trim.child(divider()).child(
            row()
                .gap_1()
                .justify_between()
                .flex_wrap()
                .child(button_with(
                    "clip-preview",
                    Icon::Play,
                    t!("moments.selection"),
                    p.state.error.is_none(),
                    cx,
                    |v, _| v.control(Playback::preview),
                ))
                .child(
                    hint(timestamp(p.edit.end_ms - p.edit.start_ms))
                        .font_family(MONO_FONT)
                        .text_color(rgb(ACCENT)),
                ),
        )
    }

    fn mixer(&self, p: &Playback, locked: bool, cx: &mut Context<Self>) -> Div {
        let mut mixer = card(t!("moments.mixer")).gap_2().p_3();
        let tracks = &p.clip.tracks;
        if p.state.silent || tracks.is_empty() {
            return mixer.child(hint(t!("moments.silent")));
        }
        if p.state.audio_unavailable {
            mixer = mixer.child(warning(t!("moments.no_output")));
        }
        for (i, track) in tracks.iter().enumerate() {
            let (name, color) = match track {
                Track::Mix if tracks.len() > 1 => continue,
                Track::Mix => (t!("moments.mix"), ACCENT),
                Track::Game => (t!("moments.sound"), ACCENT),
                Track::Microphone => (t!("moments.mic"), GOOD),
                Track::Discord => (t!("moments.discord"), CHAT),
            };
            let gain = p.edit.gains[i];
            let (symbol, tip) = if gain == 0 {
                (Icon::VolumeOff, t!("moments.restore_track", name))
            } else {
                (Icon::Volume, t!("moments.mute_track", name))
            };
            let mut channel = column().flex_1().min_w_0().child(
                row()
                    .gap_2()
                    .justify_between()
                    .child(div().min_w_0().truncate().child(name))
                    .child(hint(format!("{gain}%")).text_color(rgb(color))),
            );
            if !locked {
                channel = channel.child(track_step(
                    format!("clip-gain-{i}"),
                    gain as f32 / 150.,
                    1. / 150.,
                    color,
                    self,
                    cx,
                    move |v, value, _| v.control(|p| p.gain(i, (value * 150.).round() as u32)),
                ));
            }
            mixer = mixer.child(row().gap_2().child(channel).child(icon_button(
                format!("clip-mute-{i}"),
                symbol,
                tip,
                !locked,
                cx,
                move |v, _| v.control(|p| p.mute(i)),
            )));
        }
        mixer.child(divider()).child(hint(if tracks.len() == 1 {
            t!("moments.mixed_help")
        } else {
            t!("moments.mix_help")
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo(duration_ms: u64, tracks: Vec<Track>) -> Playback {
        Playback::new(
            Clip {
                id: "fixture".into(),
                game: "Example".into(),
                session: 1,
                created_ms: 0,
                bytes: 0,
                markers: vec![],
                pinned: false,
                edited: false,
                movie: Default::default(),
                poster: Default::default(),
                duration_ms,
                tracks,
            },
            false,
        )
    }

    #[test]
    fn scrubbing_and_retrimming_keep_a_valid_selection() {
        for duration in [45, 100, 14_500, 90_000] {
            let mut p = demo(duration, vec![]);
            p.seek(duration + 1);
            assert_eq!(p.state.position_ms, duration);
            p.trim(true);
            assert_eq!(p.edit.start_ms, duration.saturating_sub(100));
            p.seek(0);
            p.trim(false);
            assert!(p.edit.valid(&p.clip));
            p.trim(true);
            p.trim(false);
            assert!(p.edit.valid(&p.clip));
            assert_eq!(p.edit.end_ms, duration.min(100));
            p.reset();
            assert_eq!(p.edit, Edit::new(&p.clip));
        }
        assert_eq!(timestamp(79_013), "01:19.013");
    }

    #[test]
    fn mute_restores_each_source_without_adding_the_compatibility_mix() {
        use Track::*;
        let mut p = demo(13_000, vec![Mix, Game, Microphone, Discord]);
        let original = p.clip.clone();
        p.gain(1, 150);
        p.gain(2, 45);
        p.mute(2);
        p.mute(3);
        assert_eq!(p.edit.gains, [0, 150, 0, 0]);
        p.mute(2);
        p.gain(1, 0);
        p.mute(1);
        assert_eq!(p.edit.gains, [0, 150, 45, 0]);
        p.seek(8_500);
        p.trim(true);
        assert!(p.edit.valid(&p.clip));
        p.preview();
        assert_eq!(p.state.position_ms, 8_500);
        p.reset();
        assert_eq!(p.edit.gains, [0, 100, 100, 100]);
        assert_eq!(p.clip, original);

        let mut legacy = demo(4_000, vec![Mix]);
        legacy.mute(0);
        assert_eq!(legacy.edit.gains, [0]);
        legacy.mute(0);
        assert_eq!(legacy.edit.gains, [100]);
    }
}
