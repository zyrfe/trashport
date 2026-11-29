//! `cargo run -p portmap --bin probe`: what this network's router offers for
//! automatic port opening, and whether a mapping would make this machine
//! reachable. Talks only to the local router.
//!
//! - `probe` looks, and maps nothing.
//! - `probe --map <port>` maps UDP `<port>`, checks the router lists it,
//!   waits for Enter (or `--wait` seconds), then removes it and checks it
//!   is gone.
//!
//! Options: `--lease <secs>` (default 120), `--wait <secs>` (default 60),
//! `--no-upnp`, `--no-natpmp`, `--no-pcp`, `--show-addresses` (addresses
//! are masked to their first octet by default, so output can be shared).

use std::io::BufRead;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use portmap::{AddressKind, Config, Lease, MapRequest, Outcome, classify, masked};

struct Args {
    map: Option<u16>,
    lease: u64,
    wait: u64,
    show: bool,
    config: Config,
}

fn parse() -> Result<Args, String> {
    let mut args = Args {
        map: None,
        lease: 120,
        wait: 60,
        show: false,
        config: Config::default(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| -> Result<u64, String> {
            it.next()
                .and_then(|v| v.parse().ok())
                .ok_or_else(|| format!("{name} needs a number"))
        };
        match arg.as_str() {
            "--map" => {
                let port = value("--map")?;
                if port == 0 || port > u16::MAX as u64 {
                    return Err("--map needs a port from 1 to 65535".into());
                }
                args.map = Some(port as u16);
            }
            "--lease" => args.lease = value("--lease")?.max(1),
            "--wait" => args.wait = value("--wait")?,
            "--no-upnp" => args.config.upnp = false,
            "--no-natpmp" => args.config.natpmp = false,
            "--no-pcp" => args.config.pcp = false,
            "--show-addresses" => args.show = true,
            "-h" | "--help" => {
                return Err("usage: probe [--map <port>] [--lease <secs>] [--wait <secs>] \
                     [--no-upnp] [--no-natpmp] [--no-pcp] [--show-addresses]"
                    .into());
            }
            other => return Err(format!("unknown argument `{other}`; try --help")),
        }
    }
    Ok(args)
}

fn show(ip: IpAddr, full: bool) -> String {
    let kind = classify(ip);
    if full {
        format!("{ip} ({kind:?})")
    } else {
        format!("{} ({kind:?})", masked(ip))
    }
}

/// A router's own error text in one short line: its first line, without
/// the response it came with.
fn brief(err: &impl std::fmt::Display) -> String {
    let text = err.to_string();
    let line = text.lines().next().unwrap_or_default();
    let line = line.split('<').next().unwrap_or_default().trim();
    let line = line.trim_end_matches([':', ',', ';', '(']).trim();
    match line.chars().count() {
        0 => "the router's answer had no address in it".to_owned(),
        1..=100 => line.to_owned(),
        _ => format!("{}...", line.chars().take(100).collect::<String>()),
    }
}

/// What looking alone says about hosting from this network: whether the
/// router will open ports when asked, and what kind of address it has on
/// the outside.
fn verdict(any: bool, outside: Option<AddressKind>) -> &'static str {
    match (any, outside) {
        (false, _) => {
            "Nothing here opens ports when asked: UPnP, NAT-PMP and PCP are off or missing. \
             Hosting from this network needs a port forwarded by hand."
        }
        (true, Some(AddressKind::Public)) => {
            "The router opens ports when asked and has a public address: \
             hosting from this network should just work."
        }
        (true, Some(AddressKind::Private)) => {
            "The router opens ports when asked, but its outside address is a private one: \
             there is another router between it and the internet (double NAT). \
             A port opened here will not be reachable from outside until that one forwards it too."
        }
        (true, Some(AddressKind::CarrierNat)) => {
            "The router opens ports when asked, but the internet provider shares its public \
             address among customers (carrier NAT). Nothing on this network can be reached \
             from outside."
        }
        (true, Some(AddressKind::Unknown) | None) => {
            "The router opens ports when asked, but did not say what its outside address is, \
             so this cannot tell whether a port would be reachable."
        }
    }
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };
    let full = args.show;
    let v4 = |ip: Option<Ipv4Addr>| ip.map(|ip| show(ip.into(), full)).unwrap_or("none".into());

    println!("Looking at this network (only the local router is contacted)...");
    let survey = portmap::survey(&args.config);
    println!("  this machine:     {}", v4(survey.local));
    println!("  default gateway:  {}", v4(survey.default_gateway));
    match &survey.upnp {
        Ok(found) => {
            println!(
                "  UPnP:             found at {}, service {}",
                show(found.gateway.ip(), full),
                found.service_type
            );
            match &found.external_ip {
                Ok(ip) => println!("    outside address: {}", show(*ip, full)),
                Err(err) => println!("    outside address: not given ({})", brief(err)),
            }
        }
        Err(failure) => println!("  UPnP:             {failure}"),
    }
    match &survey.natpmp {
        Ok(ip) => println!("  NAT-PMP:          answered; outside address {}", show(*ip, full)),
        Err(failure) => println!("  NAT-PMP:          {failure}"),
    }
    match &survey.pcp {
        Ok(()) => println!("  PCP:              answered"),
        Err(failure) => println!("  PCP:              {failure}"),
    }

    let Some(port) = args.map else {
        let any = survey.upnp.is_ok() || survey.natpmp.is_ok() || survey.pcp.is_ok();
        let outside = survey
            .upnp
            .as_ref()
            .ok()
            .and_then(|found| found.external_ip.as_ref().ok().copied())
            .or(survey.natpmp.as_ref().ok().copied());
        println!("\n{}", verdict(any, outside.map(classify)));
        println!("Run with --map <port> to try opening a port.");
        return ExitCode::SUCCESS;
    };

    // Listen on the port, so the mapping points at something real.
    let _listener = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port));
    let request = MapRequest {
        lease: Duration::from_secs(args.lease),
        ..MapRequest::udp(port)
    };
    println!("\nAsking the router to open UDP port {port} for {} s...", args.lease);
    let outcome = portmap::map(&request, &args.config);
    println!("  result:    {}", outcome.detail());
    if let Some(mapping) = outcome.mapping() {
        println!("  method:    {}", mapping.method);
        println!(
            "  forwards:  outside port {} -> {}:{}",
            mapping.external_port,
            if full {
                mapping.local.ip().to_string()
            } else {
                masked((*mapping.local.ip()).into())
            },
            mapping.local.port()
        );
        match mapping.external_ip {
            Some(ip) => println!("  outside:   {}", show(ip, full)),
            None => println!("  outside:   the router did not say"),
        }
        match mapping.lease {
            Lease::Finite(lease) => println!("  lease:     {} s", lease.as_secs()),
            Lease::Permanent => println!("  lease:     permanent (the router refused a finite one)"),
        }
    }
    println!("\n  {}", outcome.summary());
    println!("  {}", outcome.next_step());

    let Some(mapping) = outcome.mapping().cloned() else {
        return if matches!(outcome, Outcome::NoGateway { .. }) {
            ExitCode::from(2)
        } else {
            ExitCode::from(3)
        };
    };
    match portmap::find_listing(&mapping) {
        Ok(Some(listed)) => println!(
            "\nThe router lists it: outside port {} -> {}:{}, {} s left, \"{}\"{}",
            listed.external_port,
            if full {
                listed.internal_client.clone()
            } else {
                listed
                    .internal_client
                    .parse::<IpAddr>()
                    .map(masked)
                    .unwrap_or("?".into())
            },
            listed.internal_port,
            listed.lease_secs,
            listed.description,
            if listed.enabled { "" } else { " (disabled)" }
        ),
        Ok(None) => println!("\nThe router said yes but does not list the mapping."),
        Err(why) => println!("\nCannot check the router's list: {why}."),
    }

    println!("\nPress Enter to remove the mapping (or wait {} s)...", args.wait);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        // A closed stdin (EOF) is not Enter: keep waiting for the timeout.
        if let Ok(n) = std::io::stdin().lock().read_line(&mut line)
            && n > 0
        {
            let _ = tx.send(());
        }
    });
    let _ = rx.recv_timeout(Duration::from_secs(args.wait));

    println!("Removing the mapping...");
    let removed = portmap::unmap(&mapping, &args.config);
    match &removed {
        Ok(()) => println!("  the router accepted the removal"),
        Err(failure) => println!("  REMOVAL FAILED: {failure}. It expires on its own after the lease."),
    }
    match portmap::find_listing(&mapping) {
        Ok(None) => println!("  the router no longer lists it"),
        Ok(Some(_)) => println!("  WARNING: the router still lists it"),
        Err(_) => {}
    }
    if removed.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(4)
    }
}
