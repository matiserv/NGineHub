//! Project Riot's local snapshot onto the current player's lighting only.
//! https://static.developer.riotgames.com/docs/lol/liveclientdata_events.json
use ngine_core::game::Action;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Snapshot {
    active_player: Active,
    all_players: Vec<Player>,
    events: Events,
    game_data: Clock,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Clock {
    game_time: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Active {
    #[serde(flatten)]
    name: Name,
    champion_stats: Stats,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stats {
    current_health: f32,
    max_health: f32,
}

#[derive(Deserialize)]
struct Player {
    #[serde(flatten)]
    name: Name,
    scores: Scores,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Name {
    riot_id: String,
    riot_id_game_name: String,
    summoner_name: String,
}

impl Name {
    fn id(&self) -> &str {
        if self.riot_id.is_empty() {
            &self.summoner_name
        } else {
            &self.riot_id
        }
    }

    fn matches(&self, alias: &str) -> bool {
        !alias.trim().is_empty()
            && (alias == self.riot_id
                || alias == self.summoner_name
                || alias == self.riot_id_game_name)
    }
}

#[derive(Deserialize)]
struct Scores {
    kills: u32,
    deaths: u32,
    assists: u32,
}

#[derive(Deserialize)]
struct Events {
    #[serde(rename = "Events")]
    events: Vec<Event>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
struct Event {
    #[serde(rename = "EventID")]
    id: u64,
    event_name: String,
    event_time: f64,
    #[serde(default)]
    killer_name: String,
    #[serde(default)]
    victim_name: String,
    #[serde(default)]
    assisters: Vec<String>,
}

use ngine_core::game::Trigger;
const TOPICS: [&str; 3] = [Trigger::KILL, Trigger::DEATH, Trigger::ASSIST];

impl Snapshot {
    pub(super) fn level(&self) -> Option<f32> {
        let Stats {
            current_health,
            max_health,
        } = self.active_player.champion_stats;
        (current_health.is_finite() && max_health.is_finite() && max_health > 0.)
            .then(|| (current_health / max_health).clamp(0., 1.))
    }

    fn player(&self) -> Option<&Player> {
        let id = self.active_player.name.id();
        if id.trim().is_empty() {
            return None;
        }
        let mut matches = self.all_players.iter().filter(|p| p.name.id() == id);
        let player = matches.next()?;
        matches.next().is_none().then_some(player)
    }

    fn topic(&self, event: &Event, player: &Player) -> Option<usize> {
        // ChampionKill is the sole source of K/D/A. Multikill, Ace, etc.
        // describe the same occurrence. A short name must be unique.
        if event.event_name != "ChampionKill" {
            return None;
        }
        let mine = |alias: &str| {
            player.name.matches(alias)
                && self
                    .all_players
                    .iter()
                    .filter(|p| p.name.matches(alias))
                    .count()
                    == 1
        };
        match (
            mine(&event.killer_name),
            mine(&event.victim_name),
            event.assisters.iter().any(|a| mine(a)),
        ) {
            (true, false, false) => Some(0),
            (false, true, false) => Some(1),
            (false, false, true) => Some(2),
            _ => None,
        }
    }
}

// Nothing identifying a player survives the snapshot.
#[derive(Clone)]
struct Cursor {
    start: f64,
    time: f64,
    id: u64,
    scores: [u32; 3],
}

#[derive(Clone, Default)]
pub(super) struct Tracker {
    previous: Option<Cursor>,
    generation: u64,
    pub(super) ages: Vec<u64>,
}

impl Tracker {
    pub(super) fn verified(&self) -> bool {
        self.previous.is_some()
    }

    pub(super) fn discontinuity(&mut self) {
        self.previous = None;
    }

    pub(super) fn consume(&mut self, data: Snapshot) -> Vec<Action> {
        self.ages.clear();
        let events = &data.events.events;
        let clock = data.game_data.game_time;
        let Some(player) = data.player() else {
            self.previous = None;
            return Vec::new();
        };
        if events.first().is_none_or(|e| e.event_name != "GameStart")
            || events
                .windows(2)
                .any(|w| w[0].id > w[1].id || (w[0].id == w[1].id && w[0] != w[1]))
        {
            self.previous = None;
            return Vec::new();
        }
        let next = Cursor {
            start: events[0].event_time,
            time: clock,
            id: events.last().unwrap().id,
            scores: [
                player.scores.kills,
                player.scores.deaths,
                player.scores.assists,
            ],
        };
        let Some(prev) = self.previous.as_ref() else {
            self.previous = Some(next);
            return Vec::new();
        };
        if next.start != prev.start
            || (next.time < prev.time && next.id < prev.id && next.time < 5.)
        {
            self.generation += 1;
            self.previous = Some(next);
            return Vec::new();
        }
        if next.time < prev.time || next.id < prev.id {
            return Vec::new();
        }
        let mut pending = Vec::new();
        let mut counts = [0u32; 3];
        let mut cursor = prev.id;
        for event in events {
            if event.id <= cursor {
                continue;
            }
            cursor = event.id;
            if event.event_time < prev.time - 1. || event.event_time > next.time + 1. {
                continue;
            }
            if let Some(topic) = data.topic(event, player) {
                counts[topic] += 1;
                let age_ms = ((clock - event.event_time).max(0.) * 1000.).round() as u64;
                pending.push((topic, event.id, age_ms));
            }
        }
        // Scores corroborate attribution. They never generate a pulse or
        // supply an invented event ID, even on a large score jump.
        let actions = pending
            .into_iter()
            .filter(|&(i, _, _)| next.scores[i].checked_sub(prev.scores[i]) == Some(counts[i]))
            .map(|(i, id, age_ms)| {
                self.ages.push(age_ms);
                Action {
                    match_id: format!("league-{:x}-{}", next.start.to_bits(), self.generation),
                    topic: TOPICS[i].into(),
                    id,
                }
            })
            .collect();
        self.previous = Some(next);
        actions
    }
}
