//! `just fake-acme`: the pretend certificate authority for development, on 127.0.0.1:14000 unless `--port` says
//! otherwise. Its checks connect to the alert address's port on this computer (`--check-port`, 8443 unless said), for
//! whatever domain is asked; `--lifetime-days` sets how long its certificates last; `--ca-file` writes its own
//! certificate to a file, for a test client to trust the alert address (such as curl's `--cacert`). Made-up
//! certificates only; it never connects anywhere else.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use fake_acme::{FakeAcme, LIFETIME};
use jiff::SignedDuration;

const USAGE: &str = "usage: fake-acme [--port N] [--check-port N] [--lifetime-days N] [--ca-file PATH]";
const SECONDS_A_DAY: i64 = 86_400;

/// The options: its own port, the port its checks connect to, the certificates' life in days, and where to write its
/// own certificate.
struct Options {
    port: u16,
    check_port: u16,
    lifetime_days: i64,
    ca_file: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let Options { port, check_port, lifetime_days, ca_file } = match options(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("fake-acme: {message}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let fake = match FakeAcme::start_on(SocketAddr::from(([127, 0, 0, 1], port))).await {
        Ok(fake) => fake,
        Err(e) => {
            eprintln!("fake-acme: cannot listen on 127.0.0.1:{port}: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = fake.point_to(Some(SocketAddr::from(([127, 0, 0, 1], check_port)))) {
        eprintln!("fake-acme: {e}");
        return ExitCode::FAILURE;
    }
    fake.set_lifetime(SignedDuration::from_secs(lifetime_days * SECONDS_A_DAY));
    if let Some(path) = &ca_file
        && let Err(e) = std::fs::write(path, fake.ca_pem())
    {
        eprintln!("fake-acme: cannot write its certificate to {}: {e}", path.display());
        return ExitCode::FAILURE;
    }
    println!("Pretend certificate authority on {}.", fake.directory_url());
    println!("In .dev/settings.toml, under [alert_address]: acme_directory = \"{}\"", fake.directory_url());
    println!("Its checks connect to 127.0.0.1:{check_port} for any domain; certificates last {lifetime_days} days.");
    if let Some(path) = &ca_file {
        println!(
            "Its own certificate is in {}: trust it to send to the alert address (curl --cacert).",
            path.display()
        );
    }
    println!("Made-up certificates only. Press Ctrl+C to stop.");
    std::future::pending::<()>().await;
    ExitCode::SUCCESS
}

fn options(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options =
        Options { port: 14000, check_port: 8443, lifetime_days: LIFETIME.as_secs() / SECONDS_A_DAY, ca_file: None };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a number"));
        match arg.as_str() {
            "--port" => options.port = value()?.parse().map_err(|_| "--port needs a port number".to_owned())?,
            "--check-port" => {
                options.check_port = value()?.parse().map_err(|_| "--check-port needs a port number".to_owned())?;
            }
            "--lifetime-days" => {
                options.lifetime_days = value()?
                    .parse()
                    .ok()
                    .filter(|days| (1..=398).contains(days))
                    .ok_or_else(|| "--lifetime-days needs 1 to 398 days".to_owned())?;
            }
            "--ca-file" => options.ca_file = Some(PathBuf::from(args.next().ok_or("--ca-file needs a file name")?)),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}
