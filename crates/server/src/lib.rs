//! The headless server app: [`sim::SimPlugins`] hosting on a UDP port.
//!
//! The dedicated server binary runs it on the main thread; the game runs it
//! on a background thread with [`ServerHandle::spawn`] and connects its own
//! client to it over UDP, like any other player.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bevy::app::PluginsState;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use sim::SimPlugins;
use sim::grid::GridPlugin;
use sim::net::{ListenAddr, NetMode, NetPlugin};

/// Server frame length. Replication is sent once a frame; simulation ticks
/// run on their own fixed clock inside frames.
pub const FRAME: Duration = Duration::from_micros(1_000_000 / 30);

#[derive(Clone, Debug)]
pub struct ServerOptions {
    /// UDP port. 0 picks a free one.
    pub port: u16,
    /// Map id from `maps.ron`; the first map when `None`.
    pub map: Option<String>,
    /// Install a logger. Leave off when another app in the process has one.
    pub log: bool,
    /// Stop after this long.
    pub exit_after: Option<Duration>,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            port: sim::net::DEFAULT_PORT,
            map: None,
            log: true,
            exit_after: None,
        }
    }
}

/// Builds the headless server app.
pub fn server_app(options: &ServerOptions) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    if options.log {
        app.add_plugins(LogPlugin::default());
    }
    app.add_plugins(
        SimPlugins
            .set(NetPlugin {
                mode: NetMode::Host { port: options.port },
            })
            .set(GridPlugin {
                map: options.map.clone(),
            }),
    );
    app
}

/// Runs a server app until it exits, `shutdown` is set, or `exit_after`
/// passes. Calls `ready` once after the first frame with the listening
/// address, or an error if the server could not start.
pub fn run(
    mut app: App,
    shutdown: &AtomicBool,
    exit_after: Option<Duration>,
    ready: impl FnOnce(Result<SocketAddr, String>),
) -> AppExit {
    while app.plugins_state() == PluginsState::Adding {
        std::thread::yield_now();
    }
    app.finish();
    app.cleanup();

    let started = Instant::now();
    let mut ready = Some(ready);
    loop {
        let frame_start = Instant::now();
        app.update();
        if let Some(ready) = ready.take() {
            match app.world().get_resource::<ListenAddr>() {
                Some(addr) => ready(Ok(addr.0)),
                None => ready(Err("the server did not start; see the log".into())),
            }
        }
        if let Some(exit) = app.should_exit() {
            return exit;
        }
        let expired = exit_after.is_some_and(|limit| started.elapsed() >= limit);
        if shutdown.load(Ordering::Relaxed) || expired {
            info!("server stopping");
            if let Some(mut server) = app.world_mut().get_resource_mut::<sim::net::RenetServer>() {
                server.disconnect_all();
            }
            // One more frame to send the disconnects.
            app.update();
            return AppExit::Success;
        }
        std::thread::sleep(FRAME.saturating_sub(frame_start.elapsed()));
    }
}

/// A server running on a background thread.
pub struct ServerHandle {
    /// Where the server listens. The port is the real one when 0 was asked for.
    pub addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ServerHandle {
    /// Starts a server thread and waits until it listens.
    pub fn spawn(options: ServerOptions) -> Result<Self, String> {
        Self::spawn_with(options, |_| {})
    }

    /// As [`ServerHandle::spawn`], calling `configure` on the server app
    /// before it runs: to choose how the game starts, for example
    /// `app.insert_resource(sim::scenario::StartingScenario::inherited_station())`.
    pub fn spawn_with(
        options: ServerOptions,
        configure: impl FnOnce(&mut App) + Send + 'static,
    ) -> Result<Self, String> {
        let shutdown = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel();
        let flag = shutdown.clone();
        let thread = std::thread::Builder::new()
            .name("server".into())
            .spawn(move || {
                let mut app = server_app(&options);
                configure(&mut app);
                run(app, &flag, options.exit_after, |result| {
                    let _ = ready_tx.send(result);
                });
            })
            .map_err(|err| format!("cannot start the server thread: {err}"))?;
        let addr = ready_rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "the server did not start in time".to_owned())??;
        Ok(Self {
            addr,
            shutdown,
            thread: Some(thread),
        })
    }

    /// Stops the server and waits for its thread.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}
