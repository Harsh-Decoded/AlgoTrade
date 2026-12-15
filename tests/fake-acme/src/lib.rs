//! A pretend ACME certificate authority (RFC 8555) for development and tests (brief ALG-7 rule F4): the directory, the
//! account, the order, the TLS-ALPN-01 check (RFC 8737) and Let's Encrypt's renewal information (RFC 9773), in the
//! shapes Let's Encrypt uses. It checks the app's answer by connecting to the address the domain is pointed to, which
//! must be on this computer, and signs with a made-up certificate authority made at start. It does not check request
//! signatures. Tests start it on a free port of 127.0.0.1 and steer it through [`FakeAcme`]; `just fake-acme` runs it
//! for development. It listens on 127.0.0.1 only and connects nowhere else.

mod ca;
mod check;
mod server;

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use jiff::{SignedDuration, Timestamp};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub use ca::ORGANISATION;
pub use server::LIFETIME;

use server::{Shared, World, lock};

/// What the pretend certificate authority has seen and done.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub accounts: usize,
    pub orders: usize,
    pub checks_passed: usize,
    pub checks_failed: usize,
    pub certificates: usize,
    /// The `replaces` of every order that named one (renewals, RFC 9773 section 5).
    pub replaces: Vec<String>,
    pub renewal_info_asks: usize,
}

/// A running pretend certificate authority. Dropping it stops the server.
pub struct FakeAcme {
    address: SocketAddr,
    shared: Shared,
    shutdown: Option<oneshot::Sender<()>>,
    server: JoinHandle<()>,
}

impl fmt::Debug for FakeAcme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeAcme").field("address", &self.address).finish_non_exhaustive()
    }
}

impl FakeAcme {
    /// Starts on a free port of 127.0.0.1.
    pub async fn start() -> io::Result<Self> {
        Self::start_on(SocketAddr::from(([127, 0, 0, 1], 0))).await
    }

    /// Starts on `address`, which must be on this computer.
    pub async fn start_on(address: SocketAddr) -> io::Result<Self> {
        if !address.ip().is_loopback() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the pretend certificate authority listens on 127.0.0.1 only",
            ));
        }
        let ca = ca::Ca::new().map_err(|e| io::Error::other(e.to_string()))?;
        let listener = TcpListener::bind(address).await?;
        let address = listener.local_addr()?;
        let shared: Shared = Arc::new(Mutex::new(World::new(format!("http://{address}"), ca)));
        let app = server::router(Arc::clone(&shared));
        let (shutdown, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let serving = axum::serve(listener, app).with_graceful_shutdown(async {
                let _ = stopped.await;
            });
            if let Err(e) = serving.await {
                tracing::warn!(error = %e, "The pretend certificate authority stopped");
            }
        });
        Ok(Self { address, shared, shutdown: Some(shutdown), server })
    }

    /// The directory address to give the app, such as `http://127.0.0.1:14000/directory`.
    pub fn directory_url(&self) -> String {
        format!("http://{}/directory", self.address)
    }

    /// The pretend certificate authority's own certificate, for a test client that checks the alert address.
    pub fn ca_pem(&self) -> String {
        lock(&self.shared).ca.pem().to_owned()
    }

    /// Where every domain points, as its A record would: the check connects there. `None`: no A record. Only an
    /// address on this computer is taken.
    pub fn point_to(&self, target: Option<SocketAddr>) -> io::Result<()> {
        if target.is_some_and(|address| !address.ip().is_loopback()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the pretend certificate authority checks 127.0.0.1 only",
            ));
        }
        lock(&self.shared).options.target = target;
        Ok(())
    }

    /// Fails every check with `detail` without connecting, as when Let's Encrypt cannot reach the router; `None` to
    /// check again.
    pub fn refuse_checks(&self, detail: Option<&str>) {
        lock(&self.shared).options.refusal = detail.map(str::to_owned);
    }

    /// Answers every call with 503, as during maintenance.
    pub fn set_unavailable(&self, unavailable: bool) {
        lock(&self.shared).options.unavailable = unavailable;
    }

    /// The life of the certificates signed from now on ([`LIFETIME`] unless set).
    pub fn set_lifetime(&self, lifetime: SignedDuration) {
        lock(&self.shared).options.lifetime = lifetime;
    }

    /// The renewal window every certificate's renewal information gives, such as one in the past to ask for renewal
    /// now; `None` for two days around two thirds of its life.
    pub fn set_window(&self, window: Option<(Timestamp, Timestamp)>) {
        lock(&self.shared).options.window = window;
    }

    /// Whether the directory offers renewal information (on unless set).
    pub fn set_ari(&self, offered: bool) {
        lock(&self.shared).options.ari = offered;
    }

    /// Where certificate dates come from (the computer's clock unless set): a test's clock.
    pub fn set_time_source(&self, now: impl Fn() -> Timestamp + Send + Sync + 'static) {
        lock(&self.shared).time = Arc::new(now);
    }

    pub fn stats(&self) -> Stats {
        lock(&self.shared).stats.clone()
    }
}

impl Drop for FakeAcme {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        self.server.abort();
    }
}
