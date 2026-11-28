//! UPnP IGD through `igd-next`'s blocking client.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Instant;

use igd_next::{
    AddPortError, Gateway, GetExternalIpError, GetGenericPortMappingEntryError, PortMappingProtocol,
    RemovePortError, RequestError, SearchError, SearchOptions,
};

use crate::{Config, Failure, Handle, Lease, Listed, MapRequest, Mapping, Method, Refusal, UpnpFound};

/// How many entries of a router's mapping list to read at most.
const MAX_LISTED: u32 = 256;

fn search(config: &Config) -> Result<Gateway, Failure> {
    let mut options = SearchOptions::default();
    options.timeout = Some(config.search_timeout);
    options.single_search_timeout = Some(config.search_timeout);
    options.gateway_ip_version = igd_next::GatewayIpVersion::V4;
    igd_next::search_gateway(options).map_err(|err| match err {
        SearchError::NoResponseWithinTimeout => Failure::NoGateway,
        SearchError::IoError(err) if is_timeout(&err) => Failure::NoGateway,
        // Something answered discovery but its description was broken.
        other => Failure::Refused(Refusal::Other(format!("UPnP discovery: {other}"))),
    })
}

/// The service version: `...:WANIPConnection:2` is IGD v2.
fn igd_version(service_type: &str) -> u8 {
    service_type
        .rsplit(':')
        .next()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
}

fn is_timeout(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    )
}

fn request_failure(err: RequestError) -> Failure {
    match err {
        RequestError::IoError(err) if is_timeout(&err) => Failure::TimedOut,
        RequestError::ErrorCode(606, _) => Failure::Refused(Refusal::NotAuthorized),
        RequestError::ErrorCode(728, _) => Failure::Refused(Refusal::NoResources),
        RequestError::ErrorCode(code, detail) => {
            Failure::Refused(Refusal::Other(format!("UPnP error {code}: {detail}")))
        }
        RequestError::UnsupportedAction(action) => Failure::Refused(Refusal::Other(format!(
            "the router does not support {action}"
        ))),
        other => {
            let text = other.to_string();
            if text.contains("timed out") || text.contains("Timeout") || text.contains("timeout") {
                Failure::TimedOut
            } else {
                Failure::Refused(Refusal::Other(format!("UPnP: {text}")))
            }
        }
    }
}

fn gateway_ipv4(gateway: &Gateway) -> Option<Ipv4Addr> {
    match gateway.addr.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

fn external_ip(gateway: &Gateway) -> Result<IpAddr, Failure> {
    gateway.get_external_ip().map_err(|err| match err {
        GetExternalIpError::ActionNotAuthorized => Failure::Refused(Refusal::NotAuthorized),
        GetExternalIpError::RequestError(err) => request_failure(err),
    })
}

/// Maps a port. On failure, also returns the gateway's address when
/// discovery found one, so NAT-PMP can try the same box.
pub(crate) fn map(
    request: &MapRequest,
    config: &Config,
) -> Result<Mapping, (Failure, Option<Ipv4Addr>)> {
    let gateway = search(config).map_err(|failure| (failure, None))?;
    let gateway_ip = gateway_ipv4(&gateway);
    let fail = |failure| (failure, gateway_ip);
    let local_ip = gateway_ip
        .and_then(|ip| crate::local_ipv4_toward(ip).ok())
        .ok_or_else(|| fail(Failure::Refused(Refusal::Other("no route to the router".into()))))?;
    let local = SocketAddrV4::new(local_ip, request.local_port);
    // The outside address is what says whether a mapping is worth anything;
    // a router that will not say still gets asked to map.
    let outside = external_ip(&gateway);
    if let Err(Failure::TimedOut) = outside {
        return Err(fail(Failure::TimedOut));
    }

    let first = request.preferred_external();
    let mut external = first;
    let mut attempts = 0u16;
    let mut permanent = false;
    let mut tried_same = false;
    loop {
        let lease = if permanent { 0 } else { request.lease_secs() };
        let result = gateway.add_port(
            PortMappingProtocol::UDP,
            external,
            SocketAddr::V4(local),
            lease,
            &request.description,
        );
        match result {
            Ok(()) => {
                return Ok(Mapping {
                    method: Method::Upnp {
                        igd: igd_version(&gateway.service_type),
                    },
                    gateway: gateway.addr.ip(),
                    local,
                    external_ip: outside
                        .ok()
                        .filter(|ip| !ip.is_unspecified())
                        .or_else(|| gateway_ip.and_then(|ip| crate::outside_from_natpmp(ip, config))),
                    external_port: external,
                    lease: if permanent {
                        Lease::Permanent
                    } else {
                        Lease::Finite(request.lease)
                    },
                    granted: Instant::now(),
                    request: request.clone(),
                    handle: Handle::Upnp(Box::new(gateway)),
                });
            }
            Err(AddPortError::OnlyPermanentLeasesSupported) if !permanent => permanent = true,
            Err(AddPortError::PortInUse) => {
                attempts += 1;
                match external.checked_add(1) {
                    Some(next) if attempts < config.port_attempts.max(1) => external = next,
                    _ => {
                        return Err(fail(Failure::Refused(Refusal::PortsTaken {
                            first,
                            last: external,
                        })));
                    }
                }
            }
            Err(AddPortError::SamePortValuesRequired) if !tried_same && external != request.local_port => {
                tried_same = true;
                external = request.local_port;
            }
            Err(AddPortError::SamePortValuesRequired) => {
                return Err(fail(Failure::Refused(Refusal::PortsTaken {
                    first: request.local_port,
                    last: request.local_port,
                })));
            }
            Err(AddPortError::ActionNotAuthorized) => {
                return Err(fail(Failure::Refused(Refusal::NotAuthorized)));
            }
            Err(AddPortError::RequestError(err)) => return Err(fail(request_failure(err))),
            Err(other) => return Err(fail(Failure::Refused(Refusal::Other(other.to_string())))),
        }
    }
}

pub(crate) fn renew(gateway: &Gateway, mapping: &Mapping) -> Result<Mapping, Failure> {
    let lease = match mapping.lease {
        Lease::Finite(_) => mapping.request.lease_secs(),
        Lease::Permanent => 0,
    };
    gateway
        .add_port(
            PortMappingProtocol::UDP,
            mapping.external_port,
            SocketAddr::V4(mapping.local),
            lease,
            &mapping.request.description,
        )
        .map_err(|err| match err {
            AddPortError::PortInUse => Failure::Refused(Refusal::PortsTaken {
                first: mapping.external_port,
                last: mapping.external_port,
            }),
            AddPortError::ActionNotAuthorized => Failure::Refused(Refusal::NotAuthorized),
            AddPortError::RequestError(err) => request_failure(err),
            other => Failure::Refused(Refusal::Other(other.to_string())),
        })?;
    let mut renewed = mapping.clone();
    renewed.granted = Instant::now();
    // A blank answer keeps what NAT-PMP said at mapping time.
    if let Ok(ip) = external_ip(gateway)
        && !ip.is_unspecified()
    {
        renewed.external_ip = Some(ip);
    }
    Ok(renewed)
}

pub(crate) fn remove(gateway: &Gateway, external_port: u16) -> Result<(), Failure> {
    match gateway.remove_port(PortMappingProtocol::UDP, external_port) {
        Ok(()) | Err(RemovePortError::NoSuchPortMapping) => Ok(()),
        Err(RemovePortError::ActionNotAuthorized) => Err(Failure::Refused(Refusal::NotAuthorized)),
        Err(RemovePortError::RequestError(err)) => Err(request_failure(err)),
    }
}

pub(crate) fn find(gateway: &Gateway, external_port: u16) -> Result<Option<Listed>, String> {
    for index in 0..MAX_LISTED {
        match gateway.get_generic_port_mapping_entry(index) {
            Ok(entry) => {
                if entry.external_port == external_port && entry.protocol == PortMappingProtocol::UDP {
                    return Ok(Some(Listed {
                        external_port: entry.external_port,
                        internal_client: entry.internal_client,
                        internal_port: entry.internal_port,
                        lease_secs: entry.lease_duration,
                        description: entry.port_mapping_description,
                        enabled: entry.enabled,
                    }));
                }
            }
            Err(GetGenericPortMappingEntryError::SpecifiedArrayIndexInvalid) => return Ok(None),
            Err(err) => return Err(err.to_string()),
        }
    }
    Ok(None)
}

pub(crate) fn survey(config: &Config) -> Result<UpnpFound, Failure> {
    let gateway = search(config)?;
    Ok(UpnpFound {
        gateway: gateway.addr,
        service_type: gateway.service_type.clone(),
        external_ip: external_ip(&gateway).map_err(|failure| failure.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn igd_version_comes_from_the_service_type() {
        assert_eq!(igd_version("urn:schemas-upnp-org:service:WANIPConnection:2"), 2);
        assert_eq!(igd_version("urn:schemas-upnp-org:service:WANIPConnection:1"), 1);
        assert_eq!(igd_version("urn:schemas-upnp-org:service:WANPPPConnection:1"), 1);
        assert_eq!(igd_version("nonsense"), 1);
    }

    #[test]
    fn soap_errors_become_failures() {
        assert_eq!(
            request_failure(RequestError::ErrorCode(606, "Action not authorized".into())),
            Failure::Refused(Refusal::NotAuthorized)
        );
        assert_eq!(
            request_failure(RequestError::IoError(std::io::ErrorKind::TimedOut.into())),
            Failure::TimedOut
        );
        assert!(matches!(
            request_failure(RequestError::ErrorCode(501, "Action Failed".into())),
            Failure::Refused(Refusal::Other(_))
        ));
    }
}
