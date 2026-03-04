use crate::{EngineCommand, EngineEvent};
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct Bus {
    ev_tx: broadcast::Sender<EngineEvent>,
    cmd_tx: broadcast::Sender<EngineCommand>,
}

impl Bus {
    pub fn new(capacity: usize) -> Self {
        let (ev_tx, _) = broadcast::channel(capacity);
        let (cmd_tx, _) = broadcast::channel(capacity);
        Self { ev_tx, cmd_tx }
    }

    pub fn publish_event(&self, ev: EngineEvent) {
        let _ = self.ev_tx.send(ev);
    }

    pub fn publish_cmd(&self, cmd: EngineCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<EngineEvent> {
        self.ev_tx.subscribe()
    }

    pub fn subscribe_cmds(&self) -> broadcast::Receiver<EngineCommand> {
        self.cmd_tx.subscribe()
    }
}