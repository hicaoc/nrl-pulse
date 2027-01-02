pub mod at;
pub mod audio;
#[cfg(target_os = "macos")]
pub mod audio_aec_mac;
#[cfg(target_os = "windows")]
pub mod audio_aec_win;
pub mod config;
pub mod cw;
pub mod dmr;
pub mod events;
pub mod fmo;
pub mod g711;
pub mod machine_id;
pub mod models;
pub mod nrl;
pub mod opus;
pub mod platform;
pub mod recordings;
pub mod rigctld;
pub mod rotctld;
pub mod runtime;
pub mod serial_tunnel;
pub mod udp;
pub mod updater;

pub use events::{CoreEvent, CoreHandle};
pub use runtime::RuntimeState;

use std::sync::Arc;

pub async fn init_core(handle: CoreHandle) -> RuntimeState {
    g711::warmup_tables();
    let state = RuntimeState::new();
    state.set_app_handle(handle.clone()).await;

    let fmo_dir = handle.config_dir().join("fmo");
    let fmo = Arc::new(fmo::state::FmoState::new(fmo_dir));
    fmo.set_app(handle.clone()).await;
    state.attach_fmo(fmo).await;

    let dmr_dir = handle.config_dir().join("dmr");
    let dmr = dmr::DmrState::new(dmr_dir);
    dmr.set_app(handle).await;
    state.attach_dmr(dmr).await;

    state
}
