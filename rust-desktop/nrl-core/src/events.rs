use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use tokio::sync::broadcast;

#[derive(Clone, Debug)]
pub struct CoreEvent {
    pub name: String,
    pub payload: Value,
}

#[derive(Clone)]
pub struct CoreHandle {
    data_dir: PathBuf,
    tx: broadcast::Sender<CoreEvent>,
}

impl CoreHandle {
    pub fn new(data_dir: PathBuf) -> Self {
        let (tx, _rx) = broadcast::channel(512);
        Self { data_dir, tx }
    }

    pub fn default_data_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("com.nrl.pulse")
    }

    pub fn config_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn emit<T: Serialize>(&self, event: &str, payload: T) -> Result<(), ()> {
        let value = serde_json::to_value(payload).map_err(|_| ())?;
        let _ = self.tx.send(CoreEvent {
            name: event.to_string(),
            payload: value,
        });
        Ok(())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.tx.subscribe()
    }
}
