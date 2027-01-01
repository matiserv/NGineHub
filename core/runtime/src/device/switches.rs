//! Shared keyboard response model. Physical HID usages and opaque matrix indices
//! remain separate. Only axes of the same kind and resolution are editable together.

use std::collections::BTreeSet;

use super::{
    Connection, Error, Identity, Input, Magnetic, Origin, Setting, Settings, SnapPair, Stroke,
    Value,
};
use crate::protocols::onboard::functions::{self, moment};

pub const WASD: [u16; 4] = [0x1a, 4, 0x16, 7];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionValue {
    Same,
    Mixed,
}

/// Assignments, firmware modes and DKS actions belong to a single key. A group
/// edit must never turn a missing per-switch field into a global setting.
pub fn common(settings: &Settings, ids: &[u16], field: Magnetic) -> Option<SelectionValue> {
    let (&first, others) = ids.split_first()?;
    let input = |key| settings.input(Setting::Magnetic(key, field));
    let initial = input(first)?;
    if !others.is_empty()
        && !matches!(
            field,
            Magnetic::Actuation
                | Magnetic::Rapid
                | Magnetic::Press
                | Magnetic::Release
                | Magnetic::Top
                | Magnetic::Bottom
                | Magnetic::Continuous
                | Magnetic::Secondary
        )
    {
        return None;
    }
    let mut result = SelectionValue::Same;
    for &key in others {
        let other = input(key)?;
        match (initial, other) {
            (Input::Toggle(_), Input::Toggle(_)) => {}
            (
                Input::Range {
                    min: a,
                    max: b,
                    step: c,
                    unit: d,
                    ..
                },
                Input::Range {
                    min: x,
                    max: y,
                    step: z,
                    unit: w,
                    ..
                },
            ) if (a, b, c, d) == (x, y, z, w) => {}
            _ => return None,
        }
        if other.value() != initial.value() {
            result = SelectionValue::Mixed;
        }
    }
    Some(result)
}

/// Re-shape the same working copy after each change, checking that the adapter
/// did not drop or change another member. None leaves the original intact.
pub fn edit(
    connection: &dyn Connection,
    saved: &Settings,
    draft: &Settings,
    selection: &[u16],
    setting: Setting,
    value: Value,
) -> Option<Settings> {
    let mut next = draft.clone();
    if let Setting::Magnetic(key, field) = setting
        && selection.len() > 1
    {
        if !selection.contains(&key) {
            return None;
        }
        common(draft, selection, field)?;
        for &id in selection {
            let item = Setting::Magnetic(id, field);
            if next.value(item) != Some(value) {
                if !next.set(item, value) {
                    return None;
                }
                next = connection.reshape_from(saved, item, next);
            }
        }
        if !selection
            .iter()
            .all(|&id| next.value(Setting::Magnetic(id, field)) == Some(value))
        {
            return None;
        }
    } else {
        if !next.set(setting, value) {
            return None;
        }
        next = connection.reshape_from(saved, setting, next);
    }
    (next != *draft).then_some(next)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Tap,
    Hold,
    Release,
}

impl Phase {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Idle => "·",
            Self::Tap => "●",
            Self::Hold => "↓",
            Self::Release => "↑",
        }
    }
}

/// In order of travel: first depth, bottom, lift, release. Unknown patterns
/// remain in the editor unchanged, without guessing how they will fire.
pub fn phases(mask: u32) -> Option<[Phase; 4]> {
    use Phase::*;
    let mask = u8::try_from(mask).ok()?;
    if mask == 0 {
        return Some([Idle; 4]);
    }
    let mut row = [Idle; 4];
    let mut accounted = 0;
    for (index, bits) in moment::HOLDS.iter().copied().enumerate() {
        if mask & bits == bits {
            row[index] = Hold;
            row[index + 1] = Release;
            accounted |= bits;
        }
    }
    for (index, bits) in moment::TAPS.iter().copied().enumerate() {
        if mask & bits != 0 && accounted & bits == 0 {
            if row[index] != Idle {
                return None;
            }
            row[index] = Tap;
            accounted |= bits;
        }
    }
    (accounted == mask).then_some(row)
}

/// Opt-in for firmware allowing independent taps / holds at all four points.
/// Other devices keep exactly the hardware presets offered by their adapter.
pub fn all_timings(mut state: Settings, id: u16) -> Settings {
    use super::Choice;
    use std::sync::{Arc, LazyLock};
    static PATTERNS: LazyLock<Vec<(u32, String)>> = LazyLock::new(|| {
        (0..=255)
            .filter_map(|mask| Some((mask, phases(mask)?.map(Phase::symbol).join("  "))))
            .collect()
    });
    let field = |n| Setting::Magnetic(id, Magnetic::Dks(n, Stroke::Moment));
    let Some(Input::Choice { options, .. }) = state.input(field(1)) else {
        return state;
    };
    let mut list: Vec<_> = options
        .iter()
        .copied()
        .filter(|o| o.label != crate::t!("device.other"))
        .collect();
    for (value, label) in PATTERNS.iter() {
        if !list.iter().any(|o| o.value == *value) {
            list.push(Choice {
                value: *value,
                label,
            });
        }
    }
    let options: Arc<[Choice]> = list.into();
    for n in 1..=4 {
        if let Some(selected) = state.number(field(n)) {
            state = state
                .without(field(n))
                .with(field(n), Input::choice(selected, &options));
        }
    }
    state
}

/// Offer the shortcut only when the adapter actually exposes two independently
/// assignable outputs and two ordered depths. Secondary by itself is insufficient.
pub fn two_stage(
    connection: &dyn Connection,
    saved: &Settings,
    draft: &Settings,
    id: u16,
) -> Option<Settings> {
    let item = |field| Setting::Magnetic(id, field);
    let mode = item(Magnetic::Function);
    if draft.number(mode)? != u32::from(functions::NONE) || saved.number(mode) != draft.number(mode)
    {
        return None;
    }
    let mut result = edit(
        connection,
        saved,
        draft,
        &[id],
        mode,
        Value::Number(functions::DKS.into()),
    )?;
    let start = result
        .number(item(Magnetic::DksStart))
        .or_else(|| result.number(item(Magnetic::Actuation)))?;
    if start >= result.number(item(Magnetic::DksFull))? {
        return None;
    }
    let key = |n| item(Magnetic::Dks(n, Stroke::Key));
    let at = |n| item(Magnetic::Dks(n, Stroke::Moment));
    if result.number(key(1))? == 0
        || !matches!(result.input(key(2)), Some(Input::Choice { .. }))
        || !result.set(at(1), Value::Number(moment::WHOLE.into()))
        || !result.set(at(2), Value::Number(0x7c))
    {
        return None;
    }
    Some(result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    Last,
    FirstKey,
    SecondKey,
    Neutral,
}

impl Priority {
    /// Canonical SnapTapMode after the adapter has normalized device key order.
    /// Rapid Tap mode numbers are unrelated and must not enter this function.
    pub fn from_mode(mode: u32) -> Option<Self> {
        Some(match mode {
            0 => Self::Last,
            1 => Self::FirstKey,
            2 => Self::SecondKey,
            3 => Self::Neutral,
            _ => return None,
        })
    }

    /// The two presses followed by a release of either key and then the other.
    pub fn sequence(self, pair: SnapPair, reverse: bool, release_last: bool) -> [Option<u8>; 4] {
        let [a, b] = pair.keys();
        let [first, last] = if reverse { [b, a] } else { [a, b] };
        let both = match self {
            Self::Last => Some(last),
            Self::FirstKey => Some(a),
            Self::SecondKey => Some(b),
            Self::Neutral => None,
        };
        [
            Some(first),
            both,
            Some(if release_last { first } else { last }),
            None,
        ]
    }
}

fn is_dks(settings: &Settings, key: u8) -> bool {
    settings.number(Setting::Magnetic(key.into(), Magnetic::Function))
        == Some(functions::DKS.into())
}

pub fn dks_pair(settings: &Settings, pair: SnapPair) -> bool {
    pair.keys().into_iter().any(|key| is_dks(settings, key))
}

/// Configurable SOCD uses the physical identity of each key. Fixed firmware
/// pairs retain their own numbering and are not inferred from the layout.
pub fn custom_pairs(settings: &Settings) -> impl Iterator<Item = [u16; 2]> + '_ {
    settings.visible_controls().filter_map(|(setting, input)| {
        let Setting::Magnetic(id, Magnetic::SocdPartner) = setting else {
            return None;
        };
        let Value::Number(partner) = input.value() else {
            return None;
        };
        Some([id, u16::try_from(partner).ok()?])
    })
}

/// Configurable pairs can also keep both inputs. With the optional bottom-out
/// override, this describes motion before both keys reach their lower stop.
pub fn custom_sequence(
    pair: [u16; 2],
    mode: u32,
    reverse: bool,
    release_last: bool,
) -> Option<[Vec<u16>; 4]> {
    let [a, b] = pair;
    let [first, last] = if reverse { [b, a] } else { [a, b] };
    let pressed = match mode {
        0 => vec![first, last],
        1 => vec![],
        2 => vec![a],
        3 => vec![b],
        4 => vec![last],
        _ => return None,
    };
    Some([
        vec![first],
        pressed,
        vec![if release_last { first } else { last }],
        vec![],
    ])
}

fn global(setting: Setting) -> bool {
    matches!(
        setting,
        Setting::ActuationPoint
            | Setting::RapidTrigger
            | Setting::RapidTriggerPress
            | Setting::RapidTriggerRelease
            | Setting::TopDeadZone
            | Setting::BottomDeadZone
            | Setting::StabilityMode
            | Setting::AutoCalibration
    )
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Review {
    pub keys: BTreeSet<u16>,
    /// Keep layer and matrix coordinates intact. A matrix column is not a HID usage.
    assignments: Vec<Setting>,
    pub global: bool,
    pub conflicts: Vec<SnapPair>,
    pub overlaps: Vec<[u16; 2]>,
    pub invalid_dks: Vec<u16>,
    pub rapid_tap: bool,
}

impl Review {
    pub fn blocked(&self) -> bool {
        !self.conflicts.is_empty() || !self.overlaps.is_empty() || !self.invalid_dks.is_empty()
    }

    pub fn affects(&self, id: u16) -> bool {
        self.keys.contains(&id)
            || self.assignments.iter().any(|&s| {
                matches!(s, Setting::FnKey(key) | Setting::LayerKey(_, key) if u16::from(key) == id)
            })
    }

    pub fn labels(&self) -> impl Iterator<Item = String> + '_ {
        self.keys
            .iter()
            .copied()
            .map(Magnetic::key)
            .chain(self.assignments.iter().copied().map(Setting::label))
    }

    pub fn changed(saved: &Settings, draft: &Settings) -> Option<Self> {
        let mut review = Self::default();
        for field in draft.changed_from(saved) {
            match field {
                Setting::Key(code) => {
                    review.keys.insert(code.into());
                }
                Setting::FnKey(_) | Setting::LayerKey(..) | Setting::MatrixKey(..) => {
                    review.assignments.push(field);
                }
                Setting::Magnetic(id, parameter) => {
                    review.keys.insert(id);
                    if matches!(
                        parameter,
                        Magnetic::Socd
                            | Magnetic::SocdPartner
                            | Magnetic::SocdBottom
                            | Magnetic::Function
                    ) {
                        for settings in [saved, draft] {
                            if let Some(partner) =
                                settings.number(Setting::Magnetic(id, Magnetic::SocdPartner))
                            {
                                review.keys.insert(partner as u16);
                            }
                        }
                    }
                    if parameter == Magnetic::Socd {
                        for &[a, b] in &draft.socd_pairs {
                            if id == a {
                                review.keys.insert(b);
                            }
                        }
                    }
                }
                Setting::SnapTap(pair) | Setting::SnapTapMode(pair) => {
                    review.keys.extend(pair.keys().map(u16::from));
                }
                Setting::RapidTap => {
                    review.rapid_tap = true;
                    review
                        .keys
                        .extend(draft.socd_pairs.iter().flatten().copied());
                }
                s if global(s) => review.global = true,
                _ => {}
            }
        }
        if !review.global
            && !review.rapid_tap
            && review.keys.is_empty()
            && review.assignments.is_empty()
        {
            return None;
        }
        for pair in SnapPair::ALL {
            // Some firmwares remove the pair selector as soon as a DKS action is
            // selected. That disappearance is not proof of disabling a live pair.
            let setting = Setting::SnapTap(pair);
            if dks_pair(draft, pair)
                && draft.is_on(setting).or_else(|| saved.is_on(setting)) == Some(true)
            {
                review.conflicts.push(pair);
            }
        }
        let mut occupied = BTreeSet::new();
        for [a, b] in custom_pairs(draft) {
            if !occupied.insert(a)
                || !occupied.insert(b)
                || draft.number(Setting::Magnetic(b, Magnetic::Function))
                    != Some(functions::NONE.into())
            {
                review.overlaps.push([a, b]);
            }
        }
        for &id in &review.keys {
            let value = |field| draft.number(Setting::Magnetic(id, field));
            if value(Magnetic::Function) != Some(functions::DKS.into())
                || value(Magnetic::Dks(1, Stroke::Key)).is_none()
            {
                continue;
            }
            let first = value(Magnetic::DksStart).or_else(|| value(Magnetic::Actuation));
            let ordered = first
                .zip(value(Magnetic::DksFull))
                .is_none_or(|(a, b)| a < b);
            let active = (1..=4).any(|n| {
                let part = |p| value(Magnetic::Dks(n, p)).unwrap_or_default();
                part(Stroke::Key) != 0 && part(Stroke::Moment) != 0
            });
            if !ordered || !active {
                review.invalid_dks.push(id)
            }
        }
        Some(review)
    }
}

/// Run under the same exclusive device lease as the write, before recording
/// history. The instance is pinned by the caller. A new bank, a replaced model
/// or a remotely changed switch invalidates the keyboard draft.
pub fn validate(
    saved: &Settings,
    draft: &Settings,
    current: &Settings,
    review: &Review,
) -> Result<(), Error> {
    if review.blocked()
        || saved.identity == Identity::Unknown
        || [current, draft].iter().any(|s| {
            s.identity != saved.identity
                || !s.same_profile(saved)
                || s.storage != saved.storage
                || s.socd_pairs != saved.socd_pairs
        })
        || (saved.origin == Origin::Device && current.origin != Origin::Device)
    {
        return Err(Error::ChangedMeanwhile);
    }
    if saved.origin == Origin::Device {
        for (setting, input) in saved.visible_controls() {
            if (matches!(
                setting,
                Setting::Magnetic(..)
                    | Setting::Key(_)
                    | Setting::FnKey(_)
                    | Setting::LayerKey(..)
                    | Setting::MatrixKey(..)
                    | Setting::SnapTap(_)
                    | Setting::SnapTapMode(_)
                    | Setting::RapidTap
            ) || global(setting))
                && !saved.not_reported.contains(&setting)
                && current.input(setting) != Some(input)
            {
                return Err(Error::ChangedMeanwhile);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Choice, Storage, Unit};

    struct Sim;

    fn functions() -> functions::Functions {
        functions::Functions {
            kinds: &[functions::DKS],
            keys: &[4, 7, 0x16, 0x1a, 44],
            time: 40,
            has_toggle_delay: false,
            points: Some(([10, 30, 30, 10], 400)),
            hides_travel: false,
        }
    }

    impl Connection for Sim {
        fn read(&self) -> Result<Settings, Error> {
            panic!("draft editing must not read hardware")
        }
        fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
            panic!("draft editing must not write hardware")
        }
        fn reshape_from(&self, stored: &Settings, setting: Setting, next: Settings) -> Settings {
            functions().reshape(stored, setting, next, Setting::Key)
        }
    }

    fn key(id: u16) -> Setting {
        Setting::Magnetic(id, Magnetic::Actuation)
    }

    fn keyboard() -> Settings {
        let mut settings = Settings::new(Storage::Device, Origin::Device).with(
            Setting::ActuationPoint,
            Input::range(200, 10..=400, 5, Unit::Travel),
        );
        settings.physical_profile = Some(1);
        for id in WASD.into_iter().chain([0x2c, 260]) {
            settings = settings
                .with(
                    key(id),
                    Input::range(if id == 4 { 120 } else { 200 }, 10..=400, 5, Unit::Travel),
                )
                .with(
                    Setting::Magnetic(id, Magnetic::Rapid),
                    Input::Toggle(id != 7),
                );
        }
        settings
    }

    #[test]
    fn wasd_mixed_first_value_applies_to_rest_without_touching_matrix_or_global() {
        let saved = keyboard();
        assert_eq!(
            common(&saved, &WASD, Magnetic::Actuation),
            Some(SelectionValue::Mixed)
        );
        let next = edit(&Sim, &saved, &saved, &WASD, key(26), Value::Number(200)).unwrap();
        assert_eq!(
            common(&next, &WASD, Magnetic::Actuation),
            Some(SelectionValue::Same)
        );
        assert_eq!(next.changed_from(&saved), vec![key(4)]);
        let next = edit(&Sim, &saved, &next, &WASD, key(26), Value::Number(95)).unwrap();
        assert_eq!(
            Review::changed(&saved, &next).unwrap().keys,
            BTreeSet::from(WASD)
        );
        assert_eq!(next.number(key(260)), Some(200));
        assert_eq!(next.number(Setting::ActuationPoint), Some(200));
        assert_eq!(
            common(&next, &WASD, Magnetic::Rapid),
            Some(SelectionValue::Mixed)
        );
        let merged = edit(
            &Sim,
            &saved,
            &next,
            &WASD,
            Setting::Magnetic(4, Magnetic::Rapid),
            Value::Toggle(true),
        )
        .unwrap();
        assert!(
            WASD.into_iter()
                .all(|id| merged.is_on(Setting::Magnetic(id, Magnetic::Rapid)) == Some(true))
        );
        assert_eq!(saved.number(key(4)), Some(120));
    }

    #[test]
    fn a_mismatched_unit_step_missing_key_or_bad_value_cancels_the_batch() {
        let saved = keyboard();
        for draft in [
            saved.clone().without(key(7)),
            saved
                .clone()
                .without(key(7))
                .with(key(7), Input::range(120, 10..=400, 10, Unit::Travel)),
            saved
                .clone()
                .without(key(7))
                .with(key(7), Input::range(120, 10..=400, 5, Unit::Level)),
            saved
                .clone()
                .without(key(7))
                .with(key(7), Input::range(120, 10..=350, 5, Unit::Travel)),
        ] {
            assert!(edit(&Sim, &saved, &draft, &WASD, key(26), Value::Number(90)).is_none());
        }
        assert!(edit(&Sim, &saved, &saved, &WASD, key(26), Value::Number(91)).is_none());
        assert!(edit(&Sim, &saved, &saved, &WASD, key(260), Value::Number(90)).is_none());
    }

    #[test]
    fn dks_press_hold_lift_and_release_stay_in_travel_order() {
        use Phase::*;
        for (mask, states) in [
            (0, [Idle; 4]),
            (0x01, [Tap, Idle, Idle, Idle]),
            (0x04, [Idle, Tap, Idle, Idle]),
            (0x20, [Idle, Idle, Tap, Idle]),
            (0x80, [Idle, Idle, Idle, Tap]),
            (0x03, [Hold, Release, Idle, Idle]),
            (0x1f, [Hold, Hold, Release, Idle]),
            (0x1c, [Idle, Hold, Release, Idle]),
            (0x7c, [Idle, Hold, Hold, Release]),
            (0x60, [Idle, Idle, Hold, Release]),
            (0x05, [Tap, Tap, Idle, Idle]),
            (0x81, [Tap, Idle, Idle, Tap]),
            (0x7f, [Hold, Hold, Hold, Release]),
        ] {
            assert_eq!(phases(mask), Some(states), "mask {mask:02x}");
        }
        assert_eq!(phases(0x02), None);
        assert_eq!(phases(0x101), None);
    }

    #[test]
    fn two_stage_requires_a_real_second_output_and_distinct_depths() {
        let saved = keyboard().with(
            Setting::Magnetic(4, Magnetic::Secondary),
            Input::range(260, 10..=400, 5, Unit::Travel),
        );
        assert!(two_stage(&Sim, &saved, &saved, 4).is_none());
        let saved = functions().describe(saved, 4, functions::NONE, &Default::default());
        let mut next = two_stage(&Sim, &saved, &saved, 4).unwrap();
        let k = |field| Setting::Magnetic(4, field);
        assert_eq!(next.number(k(Magnetic::DksStart)), Some(100));
        assert_eq!(next.number(k(Magnetic::DksFull)), Some(300));
        assert!(next.set(k(Magnetic::Dks(2, Stroke::Key)), Value::Number(44)));
        let mut extra = functions::Extra::default();
        extra.take(4, &next, |_| true);
        assert_eq!(extra.outputs, [4, 44, 0, 0]);
        assert_eq!(extra.moments, [0x7f, 0x7c, 0, 0]);
        assert_eq!(extra.points, [10, 30, 30, 10]);
        assert!(two_stage(&Sim, &saved, &next, 4).is_none());
    }

    #[test]
    fn snap_tap_respects_priority_and_each_release_order() {
        for pair in SnapPair::ALL {
            for reverse in [false, true] {
                let [a, b] = pair.keys();
                let (first, last) = if reverse { (b, a) } else { (a, b) };
                for (mode, winner) in [(0, Some(last)), (1, Some(a)), (2, Some(b)), (3, None)] {
                    for release_last in [false, true] {
                        let left = if release_last { first } else { last };
                        assert_eq!(
                            Priority::from_mode(mode).unwrap().sequence(
                                pair,
                                reverse,
                                release_last
                            ),
                            [Some(first), winner, Some(left), None]
                        );
                    }
                }
            }
        }
        assert_eq!(Priority::from_mode(128), None);
    }

    #[test]
    fn dks_does_not_silently_discard_a_live_or_hidden_pair() {
        let pair = SnapPair::LeftRight;
        let saved = keyboard().with(Setting::SnapTap(pair), Input::Toggle(true));
        let next = functions().describe(
            saved.clone(),
            4,
            functions::DKS,
            &functions().fresh(4, functions::DKS),
        );
        for draft in [next.clone(), next.without(Setting::SnapTap(pair))] {
            let review = Review::changed(&saved, &draft).unwrap();
            assert_eq!(review.conflicts, vec![pair]);
            assert_eq!(
                validate(&saved, &draft, &saved, &review),
                Err(Error::ChangedMeanwhile)
            );
        }
    }

    #[test]
    fn review_includes_assignments_across_layers_and_preserves_matrix_coordinates() {
        let fields = [
            Setting::Key(4),
            Setting::Key(7),
            Setting::FnKey(22),
            Setting::LayerKey(2, 26),
            Setting::MatrixKey(1, 3, 5),
        ];
        let options = Choice::list(&[(4, "A"), (7, "D")]);
        let saved = fields.into_iter().fold(keyboard(), |s, field| {
            s.with(field, Input::choice(4, &options))
        });
        let mut next = saved.clone();
        assert!(next.set(key(4), Value::Number(100)));
        for field in fields {
            assert!(next.set(field, Value::Number(7)));
        }
        let review = Review::changed(&saved, &next).unwrap();
        assert!(WASD.into_iter().all(|id| review.affects(id)));
        assert!(!review.affects(5));
        assert_eq!(
            review.labels().collect::<Vec<_>>(),
            fields.map(Setting::label)
        );
        assert_eq!(validate(&saved, &next, &saved, &review), Ok(()));
        for field in fields {
            let mut other = saved.clone();
            assert!(other.set(field, Value::Number(7)));
            let single = Review::changed(&saved, &other).unwrap();
            assert_eq!(single.labels().collect::<Vec<_>>(), [field.label()]);
            assert_eq!(
                validate(&saved, &next, &other, &review),
                Err(Error::ChangedMeanwhile)
            );
        }
    }

    #[test]
    fn rapid_tap_pair_scope_and_new_bank_are_checked_before_writing() {
        let mode = Setting::Magnetic(4, Magnetic::Socd);
        let mut saved =
            keyboard().with(mode, Input::choice(0, &Choice::list(&[(0, "0"), (1, "1")])));
        saved.socd_pairs.push([4, 7]);
        let mut next = saved.clone();
        assert!(next.set(mode, Value::Number(1)));
        let review = Review::changed(&saved, &next).unwrap();
        assert_eq!(review.keys, BTreeSet::from([4, 7]));
        let mut live = saved.clone();
        live.battery_percent = Some(99);
        assert_eq!(validate(&saved, &next, &live, &review), Ok(()));
        for change in 0..4 {
            let mut other = live.clone();
            match change {
                0 => other.physical_profile = Some(2),
                1 => other.identity = Identity::Own("different".into()),
                2 => other.socd_pairs[0] = [4, 26],
                _ => {
                    assert!(other.set(key(26), Value::Number(100)));
                }
            }
            assert_eq!(
                validate(&saved, &next, &other, &review),
                Err(Error::ChangedMeanwhile)
            );
        }
    }
}
