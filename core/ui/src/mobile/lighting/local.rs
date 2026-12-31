use super::*;
use crate::device_panel::Lights;
use ngine_core::{
    config::Rgb,
    keys,
    lights::{self, Look, Shape},
};

#[derive(Clone)]
pub(in crate::mobile) struct Local {
    pub id: String,
    name: String,
    pub key: String,
    signature: String,
    element: Element,
    instance: String,
    lights: Lights,
    map: crate::rgb_outputs::Map,
}
impl Local {
    #[cfg(test)]
    pub(in crate::mobile) fn fixture(n: u8) -> Self {
        let id = format!("rgb-device-fixture{n}");
        Self {
            name: format!("Rival 5  #{n}"),
            signature: id.clone(),
            element: Element::Mouse,
            key: id.clone(),
            instance: id.clone(),
            id,
            map: Default::default(),
            lights: Shape::zones((0..6).map(|i| {
                lights::Spot::new(0.2 + 0.3 * (i % 3) as f32, 0.3 + 0.4 * (i / 3) as f32)
            }))
            .into(),
        }
    }

    pub fn from_device(
        id: String,
        d: &crate::DeviceItem,
        dev: &crate::device_panel::Device,
        integration: &crate::Integration,
        cx: &mut App,
    ) -> Option<Self> {
        let lights = dev.lights.clone()?;
        let key = lights::key(dev.kind.art(), &dev.instance);
        let map = crate::rgb_outputs::for_panel(integration, dev, cx);
        let signature = token(&format!("{lights:?}"));
        Some(Self {
            id,
            signature,
            element: dev.kind.art(),
            instance: dev.instance.clone(),
            name: d.name.clone(),
            key,
            lights,
            map,
        })
    }
    fn target(&self) -> Target {
        Target::Device {
            still: self.lights.still,
        }
    }
    fn item(&self, look: &Look, g: &Access, brief: bool) -> Item {
        let mut i = Item::new(&self.id, "rgb", &self.name, t!("lights.zones_outputs"));
        let p = look.lighting.profile();

        let hidden = self.map.hidden(
            &lights::outputs::current(),
            &self.key,
            self.lights.shape.spots().len(),
        );
        i.version = rgb_version(&(look, &hidden, &self.signature));
        if brief {
            return i;
        }
        configure(&mut i, &p, self.target(), self.lights.single_colour);
        if !self.lights.single_colour {
            for (page, points) in paint(&self.lights.shape, look, &hidden)
                .chunks(256)
                .enumerate()
            {
                let grid = i.field(
                    &format!("paint{page}"),
                    t!("lights.zones_outputs"),
                    "grid",
                    points,
                    true,
                    true,
                );
                grid["paint"] = true.into();
                grid["samples"] = true.into();
                if let Shape::Keys { full } = self.lights.shape {
                    grid["aspect"] = json!(keys::width(full) / 6.)
                }
            }
        }
        i.action("apply", t!("mobile.apply"), false, self.lights.still);
        if !g.control || self.lights.still && !g.hardware {
            i.read_only();
        }
        i
    }
    pub fn add(&self, g: &Access, out: &mut Vec<Item>) {
        if let Ok(look) = lights::load(&self.key) {
            out.push(self.item(&look, g, false))
        }
    }
    pub fn run(&self, req: &Request, a: &Action) -> Outcome {
        let old = lights::load(&self.key).map_err(|_| Failure::Unavailable)?;
        let item = self.item(
            &old,
            &req.access,
            matches!(req.call, Call::Render(_)) && (a.action == "tile" || a.changes.is_empty()),
        );
        let target = self.target();
        if matches!(req.call, Call::Render(_)) {
            if a.action == "tile" {
                return render_effect(&item, old.lighting.profile(), target, a);
            }
            if item.version != a.version {
                return Err(Failure::Conflict);
            }
            let mut draft = a.clone();
            draft.action = "apply".into();
            let next = if draft.changes.is_empty() {
                old
            } else {
                item.check(&draft)?;
                edited(&old, &item, &draft, target)?
            };
            let hidden = self.map.hidden(
                &lights::outputs::current(),
                &self.key,
                self.lights.shape.spots().len(),
            );
            return render_local(
                self.element,
                &self.instance,
                &self.lights.shape,
                &next,
                &hidden,
                &a.action,
            );
        }
        item.check(a)?;
        let stars = gallery::stars(&item, a, target)?;
        let next = edited(&old, &item, a, target)?;
        access(req)?;
        if next != old
            && !lights::save_current(&self.key, &old, &next).map_err(|_| Failure::Unavailable)?
        {
            return Err(Failure::Conflict);
        }
        gallery::finish_stars(stars, a, Ok(Response::Lights))
    }
}

/// Both save and render go through the same patch and hardware restrictions.
fn edited(old: &Look, item: &Item, a: &Action, target: Target) -> Result<Look> {
    let mut next = old.clone();
    let mut draft = a.clone();
    for (k, v) in &a.changes {
        if k.starts_with("paint") {
            let field = item
                .fields
                .iter()
                .find(|f| f["key"] == *k)
                .ok_or(Failure::Invalid)?;
            recolor(&mut next, &field["value"], v)?;
            draft.changes.remove(k);
        }
    }
    let mut p = old.lighting.profile();
    edit_for(&mut p, &draft, target)?;
    if p != old.lighting.profile() {
        if !catalogue::available(p.mode, target) {
            return Err(Failure::Invalid);
        }
        if matches!(p.mode, SyncMode::Script(_)) {
            let src = gallery::source(p.mode)
                .or_else(|| old.lighting.script_source().map(str::to_owned))
                .ok_or(Failure::Invalid)?;
            next.lighting
                .set_script(p, &src)
                .map_err(|_| Failure::Invalid)?;
        } else {
            if p.mode == old.lighting.profile().mode {
                next.lighting.update_profile(p);
            } else {
                next.lighting.set_profile(p);
            }
            if next.lighting.profile().mode != p.mode {
                return Err(Failure::Invalid);
            }
        }
    }
    Ok(next)
}

/// A paint sheet requests one row of exact LED samples per frame. The main
/// card uses the same colors on the device layout. Never sample hidden outputs.
fn render_local(
    element: Element,
    instance: &str,
    shape: &Shape,
    look: &Look,
    hidden: &[bool],
    action: &str,
) -> Outcome {
    let points = paint(shape, look, hidden);
    let row = action != "frame";
    let points = if row {
        let page = action
            .strip_prefix("paint")
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or(Failure::Invalid)?;
        points.chunks(256).nth(page).ok_or(Failure::Invalid)?
    } else {
        &points
    };
    if points.is_empty() {
        return Err(Failure::Unavailable);
    }
    let size = if row {
        (points.len() as u32, 1)
    } else if let Shape::Keys { full } = shape {
        (450, (450. * 6. / keys::width(*full)).round() as u32)
    } else {
        (300, 180)
    };
    let samples: Vec<_> = points
        .iter()
        .enumerate()
        .map(|(n, pt)| {
            let id = pt["id"].as_str().unwrap();
            let index = id[1..].parse::<usize>().unwrap();
            let rect = if row {
                (n as u32, 0, 1, 1)
            } else {
                let pixels = |k: &str, d: u32| {
                    (pt[k].as_f64().unwrap_or_default() * d as f64).round() as u32
                };
                let w = pixels("width", size.0);
                let h = pixels("height", size.1);
                let gap = 2.min(w.min(h) / 4);
                (
                    pixels("x", size.0) + gap,
                    pixels("y", size.1) + gap,
                    w.saturating_sub(2 * gap).max(1),
                    h.saturating_sub(2 * gap).max(1),
                )
            };
            (id.starts_with('k'), index, rect)
        })
        .collect();
    let profile = look.lighting.profile();
    let count = if lights::is_moving(&look.lighting) {
        14
    } else {
        1
    };
    let mut images = Vec::with_capacity(count);
    for n in 0..count {
        let moment = catalogue::sample_moment(&profile, 3. + n as f32 * 0.14);
        let frame =
            lights::paint_for(&moment, element, Some(instance), shape, look).unwrap_or_default();
        let mut image =
            image::RgbaImage::from_pixel(size.0, size.1, image::Rgba([15, 17, 23, 255]));
        for &(key, index, (x, y, w, h)) in &samples {
            let Rgb(r, g, b) = if key {
                frame.key(index as u8)
            } else {
                frame.zones.get(index).copied()
            }
            .unwrap_or_default();
            let radius = 4.min(w.min(h) / 4);
            for j in 0..h.min(size.1.saturating_sub(y)) {
                for i in 0..w.min(size.0.saturating_sub(x)) {
                    let dx = radius.saturating_sub(i.min(w - 1 - i));
                    let dy = radius.saturating_sub(j.min(h - 1 - j));
                    if dx * dx + dy * dy <= radius * radius {
                        image.put_pixel(x + i, y + j, image::Rgba([r, g, b, 255]));
                    }
                }
            }
        }
        images.push(image);
    }
    frames(images, 140)
}
fn paint(shape: &Shape, look: &Look, hidden: &[bool]) -> Vec<Value> {
    let hex = |c: Option<&Rgb>| c.map(|c| model::color(*c));
    if let Shape::Keys { full } = shape {
        let w = keys::width(*full);
        return keys::KEYS.iter().filter(|k|*full||!k.is_numpad()).map(|k|json!({
            "id":format!("k{}",k.hid),"label":k.name,"x":((k.x-k.width*0.5)/w).max(0.),"y":k.row as f32/6.,
            "width":k.width/w,"height":1./6.,"color":hex(look.keys.get(&k.hid))
        })).collect();
    }
    let spots = shape.spots();
    let size = (0.72 / (spots.len().max(1) as f32).sqrt()).clamp(0.016, 0.12);
    spots.iter().enumerate().take(65536).filter(|(index,_)|!hidden.get(*index).copied().unwrap_or(false)).map(|(index,spot)|json!({
        "id":format!("z{index}"),"label":spot.key.map(keys::hid_name).unwrap_or_else(||(index+1).to_string()),
        "x":(spot.x-size*0.5).clamp(0.,1.-size),"y":(spot.y-size*0.5).clamp(0.,1.-size),
        "width":size,"height":size,"color":hex(look.zones.get(&(index as u16)))
    })).collect()
}
fn recolor(look: &mut Look, base: &Value, patch: &Value) -> Result {
    let mut allowed = base
        .as_array()
        .ok_or(Failure::Invalid)?
        .iter()
        .filter_map(|s| s["id"].as_str())
        .collect::<std::collections::HashSet<_>>();
    for spot in patch.as_array().ok_or(Failure::Invalid)? {
        let id = spot["id"]
            .as_str()
            .filter(|id| allowed.remove(*id))
            .ok_or(Failure::Invalid)?;
        let color = if spot["color"].is_null() {
            None
        } else {
            Some(model::parse_color(&spot["color"]).ok_or(Failure::Invalid)?)
        };
        let index = id[1..].parse::<u16>().map_err(|_| Failure::Invalid)?;
        if id.starts_with('k') {
            if let Some(rgb) = color {
                look.keys.insert(index as u8, rgb);
            } else {
                look.keys.remove(&(index as u8));
            }
        } else if let Some(rgb) = color {
            look.zones.insert(index, rgb);
        } else {
            look.zones.remove(&index);
        }
    }
    allowed.is_empty().then_some(()).ok_or(Failure::Invalid)
}

#[test]
fn painted_keys_cannot_target_hidden_leds() {
    let mut look = Look::default();
    let shape = Shape::Keys { full: false };
    let mut points = Value::Array(paint(&shape, &look, &[]));
    let before = points.clone();
    points[0]["color"] = "#112233".into();
    recolor(&mut look, &before, &points).unwrap();
    assert_eq!(look.keys.len(), 1);
    points[0]["id"] = "z23".into();
    assert!(recolor(&mut look, &before, &points).is_err());
    assert!(look.zones.is_empty());
}

#[test]
fn draft_frames_use_the_same_painted_leds_as_the_device_and_never_mutate_the_base() {
    let mut base = Look::default();
    base.lighting.set_profile(SyncProfile {
        mode: SyncMode::Rainbow,
        brightness: 1.,
        ..Default::default()
    });
    let target = Target::Device { still: false };
    for (element, shape, hidden) in [
        (Element::Keyboard, Shape::Keys { full: false }, vec![]),
        (
            Element::Mouse,
            Shape::zones([
                lights::Spot::new(0.1, 0.2),
                lights::Spot::new(0.3, 0.4),
                lights::Spot::new(0.7, 0.8),
            ]),
            vec![true, false, false],
        ),
    ] {
        let original = paint(&shape, &base, &hidden);
        let mut item = Item::new("rgb-device-test", "rgb", "", "");
        item.field("paint0", "", "grid", &original, true, true);
        item.action("apply", "", false, false);
        let mut points = original.clone();
        points[0]["color"] = "#112233".into();
        let a = crate::mobile::tests::patch(&item, "apply", json!({"paint0":points}));
        item.check(&a).unwrap();
        let next = edited(&base, &item, &a, target).unwrap();
        assert!(base.keys.is_empty() && base.zones.is_empty());
        let Response::Json(data) =
            render_local(element, "fixture", &shape, &next, &hidden, "paint0").unwrap()
        else {
            panic!()
        };
        let mut expected = image::RgbaImage::new(original.len() as u32, 1);
        let moment = catalogue::sample_moment(&next.lighting.profile(), 3.);
        let frame = lights::paint_for(&moment, element, Some("fixture"), &shape, &next).unwrap();
        for (i, p) in original.iter().enumerate() {
            let id = p["id"].as_str().unwrap();
            let n = id[1..].parse::<usize>().unwrap();
            let Rgb(r, g, b) = if id.starts_with('k') {
                frame.key(n as u8).unwrap()
            } else {
                frame.zones[n]
            };
            expected.put_pixel(i as u32, 0, image::Rgba([r, g, b, 255]));
        }
        assert_eq!(expected.get_pixel(0, 0).0, [17, 34, 51, 255]);
        let Response::Json(pc) = frames(vec![expected], 140).unwrap() else {
            panic!()
        };
        assert_eq!(data["frames"][0], pc["frames"][0]);
        assert_ne!(data["frames"][0], data["frames"][6]);
        assert!(render_local(element, "fixture", &shape, &next, &hidden, "paint1").is_err());
    }
}
