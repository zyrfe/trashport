//! A pretend router on loopback that speaks NAT-PMP, for tests that must
//! not touch a real one. Point [`crate::Config::natpmp_only`] at
//! [`FakeGateway::addr`].

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::natpmp::{Request, Response, ResultCode};

/// How the pretend router behaves.
#[derive(Clone, Debug)]
pub struct Behaviour {
    /// The outside address it reports.
    pub external_ip: Ipv4Addr,
    /// Answer every mapping request with "not authorized".
    pub refuse: bool,
    /// Outside ports already given to other devices.
    pub taken: Vec<u16>,
    /// The longest lease it grants, in seconds.
    pub max_lifetime: u32,
    /// Stop answering altogether, as a router that went away.
    pub silent: bool,
}

impl Default for Behaviour {
    fn default() -> Self {
        Self {
            // Reads as public. Documentation addresses would not: `classify`
            // calls them unknown. Nothing ever sends to it.
            external_ip: Ipv4Addr::new(81, 2, 69, 160),
            refuse: false,
            taken: Vec::new(),
            max_lifetime: 7200,
            silent: false,
        }
    }
}

/// One mapping the pretend router holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FakeMapping {
    pub internal: u16,
    pub external: u16,
    pub lifetime: u32,
}

#[derive(Default)]
struct State {
    behaviour: Behaviour,
    /// By internal port.
    mappings: BTreeMap<u16, FakeMapping>,
    requests: usize,
    deletes: usize,
}

/// A NAT-PMP responder on 127.0.0.1, on its own thread.
pub struct FakeGateway {
    addr: SocketAddr,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeGateway {
    pub fn start(behaviour: Behaviour) -> std::io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        socket.set_read_timeout(Some(Duration::from_millis(20)))?;
        let addr = socket.local_addr()?;
        let state = Arc::new(Mutex::new(State {
            behaviour,
            ..Default::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (state, stop) = (state.clone(), stop.clone());
            std::thread::Builder::new()
                .name("fake-gateway".into())
                .spawn(move || serve(socket, &state, &stop))?
        };
        Ok(Self {
            addr,
            state,
            stop,
            thread: Some(thread),
        })
    }

    /// Where to send NAT-PMP requests.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The mappings it holds now.
    pub fn mappings(&self) -> Vec<FakeMapping> {
        self.state.lock().unwrap().mappings.values().copied().collect()
    }

    /// Requests answered so far.
    pub fn requests(&self) -> usize {
        self.state.lock().unwrap().requests
    }

    /// Delete requests answered so far.
    pub fn deletes(&self) -> usize {
        self.state.lock().unwrap().deletes
    }

    /// Changes how it behaves from now on.
    pub fn set(&self, change: impl FnOnce(&mut Behaviour)) {
        change(&mut self.state.lock().unwrap().behaviour);
    }
}

impl Drop for FakeGateway {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve(socket: UdpSocket, state: &Mutex<State>, stop: &AtomicBool) {
    let mut buf = [0u8; 1100];
    while !stop.load(Ordering::Relaxed) {
        let Ok((len, from)) = socket.recv_from(&mut buf) else {
            continue;
        };
        let reply = {
            let mut state = state.lock().unwrap();
            if state.behaviour.silent {
                continue;
            }
            match Request::decode(&buf[..len]) {
                Some(request) => {
                    state.requests += 1;
                    answer(&mut state, request)
                }
                // Anything else, PCP included: "unsupported version".
                None => vec![0, buf.get(1).copied().unwrap_or(0) | 0x80, 0, 1, 0, 0, 0, 0],
            }
        };
        let _ = socket.send_to(&reply, from);
    }
}

fn answer(state: &mut State, request: Request) -> Vec<u8> {
    let epoch = 1000;
    match request {
        Request::ExternalAddress => Response::ExternalAddress {
            epoch,
            ip: state.behaviour.external_ip,
        }
        .encode(ResultCode::Success),
        Request::MapUdp {
            internal,
            external,
            lifetime,
        } => {
            let refused = || {
                Response::MapUdp {
                    epoch,
                    internal,
                    external: 0,
                    lifetime: 0,
                }
            };
            if lifetime == 0 {
                state.deletes += 1;
                state.mappings.remove(&internal);
                return Response::MapUdp {
                    epoch,
                    internal,
                    external: 0,
                    lifetime: 0,
                }
                .encode(ResultCode::Success);
            }
            if state.behaviour.refuse {
                return refused().encode(ResultCode::NotAuthorized);
            }
            // Keep a renewing client's port; otherwise the first free one
            // from what it suggested.
            let external = match state.mappings.get(&internal) {
                Some(held) => held.external,
                None => {
                    let used: Vec<u16> = state.mappings.values().map(|m| m.external).collect();
                    let mut port = external.max(1);
                    while state.behaviour.taken.contains(&port) || used.contains(&port) {
                        port = port.wrapping_add(1).max(1);
                    }
                    port
                }
            };
            let lifetime = lifetime.min(state.behaviour.max_lifetime);
            state.mappings.insert(
                internal,
                FakeMapping {
                    internal,
                    external,
                    lifetime,
                },
            );
            Response::MapUdp {
                epoch,
                internal,
                external,
                lifetime,
            }
            .encode(ResultCode::Success)
        }
    }
}
