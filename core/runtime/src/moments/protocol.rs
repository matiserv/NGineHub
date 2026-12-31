//! A private inherited pipe avoids exposing a recording service to other apps.
//! The child verifies saved consent and the foreground window independently.
use super::{Edit, Failure, Marker, Performance};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, BufRead, Write};

pub const VERSION: u32 = 3;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    pub version: u32,
    pub id: String,
    pub edit: Edit,
}

#[derive(Serialize, Deserialize)]
pub enum ExportReply {
    Progress(u8),
    Done(String),
    Failed(Failure),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Command {
    StartSession {
        version: u32,
        session: u64,
        hwnd: isize,
        pid: u32,
        started: u64,
        mic_muted: bool,
    },
    Mute {
        session: u64,
        muted: bool,
    },
    Mark {
        session: u64,
        marker: Marker,
    },
    Heartbeat {
        session: u64,
    },
    Pause {
        session: u64,
    },
    Stop {
        session: u64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Reply {
    Hello(u32),
    Ready {
        session: u64,
        epoch: u64,
    },
    Buffering {
        session: u64,
        buffered_ms: u64,
        saving: bool,
        #[serde(default)]
        performance: Option<Performance>,
    },
    ClipSaved {
        session: u64,
        id: String,
    },
    Failed {
        session: u64,
        error: Failure,
    },
    Ended {
        session: u64,
    },
}

pub fn send(writer: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    writer.write_all(&crate::ipc::encode(value)?)?;
    writer.flush()
}

pub fn read<T: DeserializeOwned>(reader: &mut impl BufRead) -> io::Result<Option<T>> {
    crate::ipc::read_line(reader)?
        .map(|line| Ok(serde_json::from_slice(&line)?))
        .transpose()
}
