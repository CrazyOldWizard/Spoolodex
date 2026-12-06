//! In-process event bus — the seam for phase-2 webhook/WASM/Rhai plugins.
//!
//! Nothing publishes or subscribes yet; Milestone 7 wires handlers to
//! `Bus::publish` and the webhook listener to `Bus::subscribe`.
#![allow(dead_code)]

use serde::Serialize;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    SpoolCreated {
        spool_id: i64,
        short_code: String,
    },
    SpoolMoved {
        spool_id: i64,
        to_location_id: Option<i64>,
    },
    LocationCreated {
        location_id: i64,
        short_code: String,
    },
}

#[derive(Clone)]
pub struct Bus {
    sender: broadcast::Sender<Event>,
}

impl Bus {
    const CAPACITY: usize = 256;

    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(Self::CAPACITY);
        Self { sender }
    }

    /// Best-effort publish: with no subscribers the message is dropped.
    pub fn publish(&self, event: Event) {
        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.sender.subscribe()
    }
}

impl Default for Bus {
    fn default() -> Self {
        Self::new()
    }
}
