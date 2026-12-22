//! KDE: KWin's own protocol. KWin offers it only to programs whose desktop entry asks for
//! `zkde_screencast_unstable_v1`, which Rubylight's does, and asks nobody then.
use crate::{Cast, Error, Options};
use std::{time::{Duration, Instant}};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop,
    protocol::{
        wl_output::{self, WlOutput},
        wl_registry::{self, WlRegistry},
    },
};
use wayland_protocols_plasma::screencast::v1::client::{
    zkde_screencast_stream_unstable_v1::{self as stream, ZkdeScreencastStreamUnstableV1},
    zkde_screencast_unstable_v1::{Pointer, ZkdeScreencastUnstableV1},
};

#[derive(Default)]
struct State {
    manager: Option<ZkdeScreencastUnstableV1>,
    outputs: Vec<(WlOutput, String)>,
    node: Option<Result<u32, String>>,
}
struct Session {
    stream: ZkdeScreencastStreamUnstableV1,
    connection: Connection,
    _events: EventQueue<State>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stream.close();
        let _ = self.connection.flush();
    }
}
impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        if interface == ZkdeScreencastUnstableV1::interface().name {
            state.manager = Some(registry.bind(name, version.min(3), queue, ()));
        } else if interface == WlOutput::interface().name {
            let output = registry.bind(name, version.min(4), queue, state.outputs.len());
            state.outputs.push((output, String::new()));
        }
    }
}
impl Dispatch<WlOutput, usize> for State {
    fn event(
        state: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            state.outputs[*index].1 = name;
        }
    }
}
impl Dispatch<ZkdeScreencastStreamUnstableV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZkdeScreencastStreamUnstableV1,
        event: stream::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            stream::Event::Created { node } => state.node = Some(Ok(node)),
            stream::Event::Failed { error } => state.node = Some(Err(error)),
            stream::Event::Closed => {
                state.node = Some(Err("KWin ended the screen cast".into()));
            }
            _ => {}
        }
    }
}
delegate_noop!(State: ignore ZkdeScreencastUnstableV1);

pub(crate) fn cast(options: &Options) -> Result<Cast, Error> {
    let lost = |error: &dyn std::fmt::Display| Error::Refused(error.to_string());
    let connection = options.connection.clone().ok_or(Error::Unsupported)?;
    let mut events = connection.new_event_queue();
    let queue = events.handle();
    connection.display().get_registry(&queue, ());
    let mut state = State::default();
    for _ in 0..2 {
        events.roundtrip(&mut state).map_err(|e| lost(&e))?;
    }
    let manager = state.manager.clone().ok_or(Error::Unsupported)?;
    let wanted = options.output.as_deref();
    let output = state
        .outputs
        .iter()
        .find(|(_, name)| wanted.is_none_or(|wanted| wanted == name))
        .map(|(output, _)| output.clone())
        .ok_or_else(|| Error::Refused("KWin does not show that display".into()))?;
    let pointer = if options.cursor {
        Pointer::Embedded
    } else {
        Pointer::Hidden
    };
    let stream = manager.stream_output(&output, pointer.into(), &queue, ());
    let end = Instant::now() + Duration::from_secs(5);
    let node = loop {
        events.roundtrip(&mut state).map_err(|e| lost(&e))?;
        match state.node.take() {
            Some(Ok(node)) => break node,
            Some(Err(why)) => return Err(Error::Refused(why)),
            None if Instant::now() >= end => {
                return Err(Error::Refused("KWin started no stream".into()));
            }
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    };
    Ok(Cast {
        remote: None,
        node,
        _session: Box::new(Session {
            stream,
            connection,
            _events: events,
        }),
    })
}
