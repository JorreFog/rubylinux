//! `GET /audio/party` and `POST /audio/party`: Couch Party Audio routing and spatial mix.
//!
//! Permissions:
//! - `GET /audio/party`: `view` or `launch`, or an active guest streaming on this host.
//! - `POST /audio/party`: `launch` or an active guest for `own_mix` and `slot_updates`;
//!   session owner or `host_control` required for `host_output_mode` (`409 not_session_owner`
//!   otherwise).

use super::{Failure, Reply, caller, json, permission_required, read_body};
use axum::{
    Extension,
    extract::{Request, State},
    http::StatusCode,
};
use butterpollo_session::{
    native::{LAUNCH, VIEW},
    state::Client,
};
use butterpollo_stream::{state::Shared, tls::Connection};
use rubylight_native_api::{error::ErrorCode, party_audio::PartyAudioWrite};

fn is_active_participant(h: &Shared, client: &Client) -> bool {
    let sessions = h.sessions.lock().unwrap();
    sessions.active.values().any(|s| {
        !s.stopping()
            && s.launch.role == butterpollo_session::session::Role::Stream
            && s.launch.client.uuid == client.uuid
    })
}

fn require_party_read(h: &Shared, client: &Client) -> Result<(), Failure> {
    if client.allows(VIEW) || client.allows(LAUNCH) || is_active_participant(h, client) {
        return Ok(());
    }
    Err(permission_required("view"))
}

fn require_party_write(h: &Shared, client: &Client) -> Result<(), Failure> {
    if client.allows(LAUNCH) || is_active_participant(h, client) {
        return Ok(());
    }
    Err(permission_required("launch"))
}

pub async fn read(State(h): State<Shared>, Extension(c): Extension<Connection>) -> Reply {
    let client = caller(&h, &c)?;
    require_party_read(&h, &client)?;
    tokio::task::spawn_blocking(move || {
        let state = h.party_audio.api_state(&h, &client);
        Ok(json(StatusCode::OK, &state))
    })
    .await
    .map_err(|error| Failure::internal("read party audio state", error))?
}

pub async fn write(
    State(h): State<Shared>,
    Extension(c): Extension<Connection>,
    request: Request,
) -> Reply {
    let client = caller(&h, &c)?;
    require_party_write(&h, &client)?;
    let body = read_body(request).await?;
    tokio::task::spawn_blocking(move || {
        let client = caller(&h, &c)?;
        require_party_write(&h, &client)?;
        let write: PartyAudioWrite = serde_json::from_slice(&body).map_err(|error| {
            Failure::new(
                ErrorCode::InvalidRequest,
                format!("The body is not a valid party audio write: {error}."),
            )
        })?;
        if write.own_mix.is_none()
            && write.slot_updates.is_empty()
            && write.host_output_mode.is_none()
        {
            return Err(
                Failure::new(ErrorCode::InvalidRequest, "The request changes nothing.").into(),
            );
        }
        let state = h.party_audio.apply_api_write(&h, &client, &write)?;
        Ok(json(StatusCode::OK, &state))
    })
    .await
    .map_err(|error| Failure::internal("write party audio state", error))?
}
