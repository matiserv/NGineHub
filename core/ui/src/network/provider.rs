//! Umowa warstwy sieciowej z panelem. Tylko typy danych i funkcje.
//! Klucze, sesje i protokoły pozostają w implementacji dostawcy.
use ngine_core::lights::channels::Order;
use std::{
    collections::BTreeMap,
    io,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
};

pub trait Provider: 'static {
    /// Opaque payload for an add or pairing operation.
    type Addition: Clone + Send + 'static;
    /// Uncommitted discovery result. Dropping it must not change the local configuration.
    type Scan: Send + 'static;
    const METHODS: &'static [(Manual, &'static str)];
    fn load() -> io::Result<Config>;
    fn path() -> io::Result<PathBuf>;
    fn change(command: Change<Self::Addition>) -> Result<Config, Failure>;
    fn troubles() -> Troubles;
    fn search(areas_only: bool) -> Result<Self::Scan, Failure>;
    fn accept(scan: Self::Scan) -> Result<Discovery<Self::Addition>, Failure>;
    fn pair(partner: &Partner) -> Result<Option<Self::Addition>, Failure>;
    fn identify(method: Manual, address: &str) -> Result<Target<Self::Addition>, Failure>;
    fn stream(settings: Stream) -> Result<Candidate<Self::Addition>, Failure>;
}

pub struct Discovery<A> {
    pub config: Config,
    pub results: Results<A>,
}

pub struct Config {
    pub lights: Vec<Light>,
    pub bridges: Vec<Bridge>,
}

impl Config {
    pub fn light(&self, id: &str) -> Option<&Light> {
        self.lights.iter().find(|one| one.id == id)
    }
    pub fn bridge(&self, id: &str) -> Option<&Bridge> {
        self.bridges.iter().find(|one| one.id == id)
    }
}

#[derive(Clone)]
pub struct Light {
    pub id: String,
    pub name: String,
    pub details: String,
    pub segments: Option<u8>,
    pub leds: Option<u32>,
    pub bridge: Option<String>,
    pub panels: Option<(SocketAddr, String)>,
    pub conflict: bool,
}

pub struct Bridge {
    pub id: String,
    pub name: String,
    pub address: Option<IpAddr>,
}

#[derive(Clone)]
pub struct Candidate<A> {
    pub id: String,
    pub name: String,
    pub details: String,
    pub data: A,
}

pub enum Change<A> {
    Add(A),
    Edit {
        id: String,
        name: String,
        segments: Option<u8>,
        leds: Option<u32>,
    },
    Remove(String),
    Forget(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manual {
    Wled,
    Govee,
    Nanoleaf,
    E131,
}

pub enum Target<A> {
    Ready(Candidate<A>),
    Panels(SocketAddr),
    Stream(IpAddr),
}

#[derive(Clone)]
pub struct BridgeAddress {
    pub id: String,
    pub name: String,
    pub address: IpAddr,
}

#[derive(Clone)]
pub enum Partner {
    Panels(SocketAddr),
    Bridge(BridgeAddress),
}

pub enum Found<A> {
    Ready(Candidate<A>),
    Panels { address: SocketAddr, name: String },
    Bridge(BridgeAddress),
}

impl<A> Found<A> {
    pub fn is_new(&self, config: &Config) -> bool {
        match self {
            Self::Ready(light) => config.light(&light.id).is_none(),
            Self::Panels { address, name } => !config.lights.iter().any(|light| {
                light
                    .panels
                    .as_ref()
                    .is_some_and(|(known, label)| known.ip() == address.ip() || label == name)
            }),
            Self::Bridge(bridge) => config.bridge(&bridge.id).is_none(),
        }
    }
}

pub struct Area<A> {
    pub bridge: String,
    pub channels: usize,
    pub light: Candidate<A>,
}

pub struct Results<A> {
    pub found: Vec<Found<A>>,
    pub areas: Vec<Area<A>>,
    pub locked: Vec<String>,
    pub silent: Vec<String>,
    pub govee_blocked: bool,
    pub incomplete: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Silent,
    Pair,
    Gone,
    Busy,
}
pub type Troubles = BTreeMap<String, Trouble>;

#[derive(Debug)]
pub struct Stream {
    pub address: Option<IpAddr>,
    pub universe: u16,
    pub channel: u16,
    pub leds: u32,
    pub order: Order,
    pub priority: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    Universe,
    Channel,
    Leds,
    Priority,
}

#[derive(Debug)]
pub enum Failure {
    Read(io::Error),
    Write(io::Error),
    Changed,
    Conflict,
    Search,
    Silent,
    PairSilent,
    NoPanels,
    Refused,
    Credentials,
    Invalid(Wrong),
    Sender,
    Address,
    PortBusy,
    NoLamp,
    OtherDevice,
}
