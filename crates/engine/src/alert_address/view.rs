//! What the screens show of the alert address (brief ALG-7 part 7b, approved TradingView alerts preview of 2026-12-15):
//! its state in one word, the header's TradingView light (rule H1, PICK 26) and the Setup tab. Pure: built from what
//! the service knows, so every state is unit-tested.

use std::net::{Ipv4Addr, SocketAddr};

use jiff::Timestamp;
use serde::Serialize;

use domain::alert_address::{
    CertificateLife, RENEWAL_ALERT_DAYS, RenewalWindow, TRADINGVIEW_SENDERS, is_tradingview_sender,
};

use super::checks::DnsCheck;
use super::records::{
    AddressRow, AttemptEnd, AttemptKind, AttemptOutcome, AttemptRecord, CertificateRecord, OutsideMessage,
};
use crate::accounts::words::{ist_date, short_day};
use crate::market_data::status::{Light, LightLevel};
use crate::market_data::words::{day_date, ist_day_time, ist_time};
use crate::platform::config::ReceiverSettings;
use crate::signals::internet::DroppedToday;
use crate::strategies::view::QuietRow;

/// The alert address in one word (the Setup tab's big status word, the light and the Dashboard signal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AddressState {
    /// No domain saved: alerts reach the app only from this PC.
    NotSet,
    /// Saved and listening; no certificate yet, none being got and no try failed.
    Ready,
    /// The first certificate is being got.
    Getting,
    /// Saved, but TradingView cannot send: the reason says why.
    NotWorking { problem: Problem },
    /// A valid certificate is in place (a renewal may be failing or under way).
    Working,
}

/// Why the alert address does not work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Problem {
    /// The port on this PC cannot be used (rule F3); the words name it.
    Port { text: String },
    /// Let's Encrypt's check failed: it could not reach the address (rule F4).
    CheckFailed { text: String, at: Timestamp },
    /// No certificate for another reason (Let's Encrypt unreachable or refusing, the key store).
    NoCertificate { text: String, at: Timestamp },
    /// The certificate ran out (renewals kept failing, rule F8).
    Expired { at: Timestamp },
    /// The certificate is not valid yet: this PC's clock is behind.
    NotYetValid { from: Timestamp },
    /// The certificate's private key is not in the key store (a memory key store forgets it at a restart).
    KeyMissing,
}

/// What the header light, the Dashboard signal, the status bar and the top of the Setup tab need. Published on
/// every change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertAddressStatus {
    pub state: AddressState,
    /// Rule H1 (PICK 26), but for the database: while it is not reachable the light is red whatever this says.
    pub light: Light,
    pub domain: Option<String>,
    pub port: Option<u16>,
    /// "https://alerts.yourdomain.example/hooks/tradingview", once saved.
    pub address: Option<String>,
    /// The receiver on this PC, such as "127.0.0.1:8442" (rule F6).
    pub local_receiver: String,
    /// A certificate being got, first or renewal.
    pub getting: Option<Getting>,
    /// The certificate for the saved domain, if any (valid or not).
    pub certificate: Option<CertificateBrief>,
    /// Rule F8: renewals failing since, why, and the next try.
    pub renewal: Option<RenewalFailing>,
    /// The last message from outside this PC, whatever its result.
    pub last_message: Option<MessageBrief>,
    /// Rule H1: alert rows quiet past their strategy's alert time in market hours.
    pub quiet: Vec<QuietRow>,
    /// The newest alert address event, for the status bar.
    pub latest: Option<AddressEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Getting {
    pub kind: AttemptKind,
    pub since: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CertificateBrief {
    pub domain: String,
    pub issuer: String,
    pub not_before: Timestamp,
    pub not_after: Timestamp,
    /// Whole days of its life ("90 days").
    pub length_days: i64,
    /// Whole days left now.
    pub days_left: i64,
    /// Rule F8: when it is renewed.
    pub renew_from: Timestamp,
    /// Let's Encrypt's renewal information gave a window (renewal may come earlier than two thirds).
    pub window: Option<Window>,
    pub got_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Window {
    pub start: Timestamp,
    pub end: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RenewalFailing {
    pub since: Timestamp,
    pub reason: String,
    pub next_try: Option<Timestamp>,
    /// Fewer whole days are left than the alert threshold: it alerts once a day and the light is amber.
    pub alerting: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageBrief {
    pub at: Timestamp,
    pub strategy: Option<String>,
    pub instrument: Option<String>,
    pub handled_us: i64,
}

impl From<&OutsideMessage> for MessageBrief {
    fn from(message: &OutsideMessage) -> Self {
        Self {
            at: message.received_at,
            strategy: message.strategy.clone(),
            instrument: message.instrument.clone(),
            handled_us: message.handled_us,
        }
    }
}

/// A status bar line: "alert address saved: alerts.yourdomain.example, port 8443".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddressEvent {
    pub at: Timestamp,
    pub text: String,
    /// `warning` or `error`; `None` for a plain line.
    pub level: Option<&'static str>,
}

/// The certificate for the saved domain as the service holds it.
#[derive(Debug, Clone, Copy)]
pub struct InUse<'a> {
    pub record: &'a CertificateRecord,
    /// Why its private key could not be used, if it could not.
    pub key_problem: Option<&'a str>,
}

/// What the status is made from.
#[derive(Debug, Clone, Copy)]
pub struct StatusInput<'a> {
    pub now: Timestamp,
    pub address: &'a AddressRow,
    pub local_receiver: SocketAddr,
    /// Why the internet listener is not listening, while it is not.
    pub listen_problem: Option<&'a str>,
    pub certificate: Option<InUse<'a>>,
    pub getting: Option<Getting>,
    /// The tries for the saved domain, newest first.
    pub attempts: &'a [AttemptRecord],
    /// Rule F8: the next renewal try, while renewals fail.
    pub next_renewal: Option<Timestamp>,
    pub last_message: Option<&'a OutsideMessage>,
    pub quiet: &'a [QuietRow],
    pub latest: Option<&'a AddressEvent>,
}

/// The status in every state of the approved preview.
pub fn status(input: &StatusInput<'_>) -> AlertAddressStatus {
    let certificate = input.certificate.map(|in_use| brief(in_use.record, input.now));
    let renewal = renewal_failing(input);
    let last_message = input.last_message.map(MessageBrief::from);
    let state = state(input);
    let light = light(input, &state, renewal.as_ref(), last_message.as_ref());
    AlertAddressStatus {
        state,
        light,
        domain: input.address.domain.as_ref().map(ToString::to_string),
        port: input.address.port,
        address: input.address.domain.as_ref().map(|domain| domain.alert_address(ReceiverSettings::PATH)),
        local_receiver: input.local_receiver.to_string(),
        getting: input.getting,
        certificate,
        renewal,
        last_message,
        quiet: input.quiet.to_vec(),
        latest: input.latest.cloned(),
    }
}

fn state(input: &StatusInput<'_>) -> AddressState {
    if input.address.domain.is_none() {
        return AddressState::NotSet;
    }
    if let Some(text) = input.listen_problem {
        return AddressState::NotWorking { problem: Problem::Port { text: text.to_owned() } };
    }
    let now = input.now;
    if let Some(in_use) = input.certificate {
        let life = in_use.record.life;
        if in_use.key_problem.is_none() && life.is_valid_at(now) {
            return AddressState::Working;
        }
        if input.getting.is_some() {
            return AddressState::Getting;
        }
        // A new certificate asked for since this one could not be used, and refused: its reason is the news.
        if let Some(end) = first_failure_since(input.attempts, in_use.record.got_at) {
            return AddressState::NotWorking { problem: failure_problem(end) };
        }
        let problem = if in_use.key_problem.is_some() {
            Problem::KeyMissing
        } else if now < life.not_before {
            Problem::NotYetValid { from: life.not_before }
        } else {
            Problem::Expired { at: life.not_after }
        };
        return AddressState::NotWorking { problem };
    }
    if input.getting.is_some() {
        return AddressState::Getting;
    }
    match last_failure(input.attempts) {
        Some((_, end)) => AddressState::NotWorking { problem: failure_problem(end) },
        None => AddressState::Ready,
    }
}

fn failure_problem(end: &AttemptEnd) -> Problem {
    let text = end.reason.clone().unwrap_or_else(|| "the try failed".to_owned());
    if end.check_failed {
        Problem::CheckFailed { text, at: end.at }
    } else {
        Problem::NoCertificate { text, at: end.at }
    }
}

/// The newest first-certificate try since `got_at` that ended in a failure, when none got a certificate after it.
fn first_failure_since(attempts: &[AttemptRecord], got_at: Timestamp) -> Option<&AttemptEnd> {
    for attempt in attempts.iter().take_while(|attempt| attempt.started_at >= got_at) {
        let Some(end) = attempt.ended.as_ref().filter(|_| attempt.kind == AttemptKind::First) else { continue };
        match end.outcome {
            AttemptOutcome::Got => return None,
            AttemptOutcome::Failed => return Some(end),
            AttemptOutcome::Cancelled | AttemptOutcome::Interrupted => {}
        }
    }
    None
}

/// The newest try that ended in a failure, when no try got a certificate after it (cancelled and interrupted tries
/// are passed over).
pub fn last_failure(attempts: &[AttemptRecord]) -> Option<(&AttemptRecord, &AttemptEnd)> {
    for attempt in attempts {
        let Some(end) = &attempt.ended else { continue };
        match end.outcome {
            AttemptOutcome::Got => return None,
            AttemptOutcome::Failed => return Some((attempt, end)),
            AttemptOutcome::Cancelled | AttemptOutcome::Interrupted => {}
        }
    }
    None
}

/// Rule F8: renewals failing in a row since the certificate in use was got: since the first of them, with the newest's
/// reason.
fn renewal_failing(input: &StatusInput<'_>) -> Option<RenewalFailing> {
    let in_use = input.certificate?;
    let mut since = None;
    let mut reason = None;
    for attempt in input.attempts {
        let Some(end) = &attempt.ended else { continue };
        if attempt.started_at < in_use.record.got_at || attempt.kind != AttemptKind::Renewal {
            break;
        }
        match end.outcome {
            AttemptOutcome::Failed => {
                since = Some(attempt.started_at);
                if reason.is_none() {
                    reason = end.reason.clone();
                }
            }
            AttemptOutcome::Got => break,
            AttemptOutcome::Cancelled | AttemptOutcome::Interrupted => {}
        }
    }
    Some(RenewalFailing {
        since: since?,
        reason: reason.unwrap_or_else(|| "the renewal failed".to_owned()),
        next_try: input.next_renewal,
        alerting: in_use.record.life.days_left(input.now) < RENEWAL_ALERT_DAYS,
    })
}

fn brief(record: &CertificateRecord, now: Timestamp) -> CertificateBrief {
    let life = record.life;
    CertificateBrief {
        domain: record.domain.clone(),
        issuer: record.issuer.clone(),
        not_before: life.not_before,
        not_after: life.not_after,
        length_days: life.length().as_secs() / 86_400,
        days_left: life.days_left(now),
        renew_from: life.renew_from(record.window),
        window: record.window.map(|RenewalWindow { start, end }| Window { start, end }),
        got_at: record.got_at,
    }
}

fn lit(level: LightLevel, code: &'static str, text: impl Into<String>) -> Light {
    Light { level, text: text.into(), code }
}

/// Rule H1 (PICK 26) as the approved preview shows it; the database's red is added by the screens, which know its
/// health.
fn light(
    input: &StatusInput<'_>,
    state: &AddressState,
    renewal: Option<&RenewalFailing>,
    last_message: Option<&MessageBrief>,
) -> Light {
    let domain = input.address.domain.as_ref().map(ToString::to_string).unwrap_or_default();
    match state {
        AddressState::NotSet | AddressState::Ready => lit(
            LightLevel::Off,
            "this_pc_only",
            format!("TradingView: listening on this PC only ({})", input.local_receiver),
        ),
        AddressState::Getting => {
            lit(LightLevel::Warn, "getting", format!("TradingView: getting the certificate for {domain}"))
        }
        AddressState::NotWorking { problem } => lit(
            LightLevel::Error,
            "not_working",
            format!("TradingView: the alert address is not working: {}", problem_short(problem, input.address.port)),
        ),
        AddressState::Working => {
            let last = match last_message {
                Some(message) => format!("last message {}", when(message.at, input.now)),
                None => "no message yet".to_owned(),
            };
            if let Some(quiet) = input.quiet.first() {
                let more = match input.quiet.len() - 1 {
                    0 => String::new(),
                    1 => " (and 1 more row)".to_owned(),
                    n => format!(" (and {n} more rows)"),
                };
                let since = match quiet.last_today {
                    Some(at) => format!("since {} IST", ist_time(at)),
                    None => "since the open".to_owned(),
                };
                let text =
                    format!("TradingView: {} {} has sent no message {since}{more}", quiet.strategy, quiet.instrument);
                return lit(LightLevel::Warn, "row_quiet", text);
            }
            let days_left = input.certificate.map(|in_use| in_use.record.life.days_left(input.now));
            if let (Some(_), Some(days_left)) = (renewal, days_left)
                && days_left < RENEWAL_ALERT_DAYS
            {
                let text = format!("TradingView: certificate renewal failing, valid {}; {last}", days_words(days_left));
                return lit(LightLevel::Warn, "renewal_failing", text);
            }
            lit(LightLevel::Ok, "working", format!("TradingView: alerts arrive at {domain}; {last}"))
        }
    }
}

/// The light's short reason for "not working".
fn problem_short(problem: &Problem, port: Option<u16>) -> String {
    match problem {
        Problem::Port { .. } => match port {
            Some(port) => format!("port {port} on this PC cannot be used"),
            None => "its port on this PC cannot be used".to_owned(),
        },
        Problem::CheckFailed { .. } => "Let’s Encrypt could not reach it".to_owned(),
        Problem::NoCertificate { .. } => "no certificate yet".to_owned(),
        Problem::Expired { at } => format!("the certificate ran out on {}", short_day(ist_date(*at))),
        Problem::NotYetValid { .. } => "the certificate is not valid yet: check this PC’s clock".to_owned(),
        Problem::KeyMissing => "the certificate’s private key is not in the key store".to_owned(),
    }
}

/// "valid 9 more days", "valid 1 more day", "valid less than a day".
fn days_words(days_left: i64) -> String {
    match days_left {
        0 => "less than a day".to_owned(),
        1 => "1 more day".to_owned(),
        n => format!("{n} more days"),
    }
}

/// "11:24:01 IST" today, else "Mon 14 Dec, 15:30 IST".
fn when(at: Timestamp, now: Timestamp) -> String {
    if ist_date(at) == ist_date(now) { format!("{} IST", ist_time(at)) } else { ist_day_time(at) }
}

/// "certificate got, valid until Sun 14 Mar 2027".
pub fn got_words(life: &CertificateLife) -> String {
    format!("certificate got, valid until {}", day_date(ist_date(life.not_after)))
}

/// The Setup tab (approved preview: steps 1 to 6, the certificate, the allowed senders).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertAddressView {
    pub status: AlertAddressStatus,
    /// The port the alert address may not use: the receiver on this PC's.
    pub local_port: u16,
    /// Step 2's first value.
    pub suggested_port: u16,
    /// Step 1: what the domain pointed to when last checked.
    pub dns: Option<DnsCheck>,
    /// Step 3: this PC's address on its network, for the router's rule.
    pub lan_address: Option<Ipv4Addr>,
    /// Step 2: listening since (HTTPS once a certificate is in place).
    pub listening_since: Option<Timestamp>,
    /// Steps 3 and 4: proved by Let's Encrypt's check, when a try got a certificate for this domain and port.
    pub proved_at: Option<Timestamp>,
    /// Step 5: Let's Encrypt's checks for this domain that failed in the last hour (it allows 5), and when the
    /// oldest of them stops counting.
    pub failed_checks: usize,
    pub checks_free_at: Option<Timestamp>,
    /// Rule F4: the Subscriber Agreement, agreed when the account was made; `None` until then (or when the account key
    /// is not in the key store, which asks again).
    pub agreed: Option<Agreement>,
    /// The Subscriber Agreement to link to.
    pub terms_url: String,
    /// Rule F5.
    pub senders: Vec<SenderView>,
    pub senders_are_tradingview: bool,
    /// TradingView's published addresses (Reset to TradingView's four) and the most the list holds.
    pub tradingview_senders: Vec<String>,
    pub max_senders: usize,
    pub dropped_today: DroppedToday,
    /// Step 6: TradingView's first message.
    pub first_message: Option<MessageBrief>,
    /// Whether the market is open now (messages may come any minute), and when the next session opens (messages start
    /// a minute later).
    pub market_open: bool,
    pub next_open: Timestamp,
    /// "system" or "memory": where the private keys are kept.
    pub key_store: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Agreement {
    pub at: Timestamp,
    pub terms_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SenderView {
    pub address: String,
    /// One of TradingView's published four.
    pub tradingview: bool,
    pub last_message: Option<Timestamp>,
}

/// TradingView's published addresses, in its order.
pub fn tradingview_senders() -> Vec<String> {
    TRADINGVIEW_SENDERS.iter().map(ToString::to_string).collect()
}

/// The allowed senders with their last messages.
pub fn senders(address: &AddressRow, last: &[(String, Timestamp)]) -> Vec<SenderView> {
    address
        .senders
        .addresses()
        .iter()
        .map(|sender| {
            let text = sender.to_string();
            SenderView {
                tradingview: is_tradingview_sender(*sender),
                last_message: last.iter().find(|(address, _)| *address == text).map(|(_, at)| *at),
                address: text,
            }
        })
        .collect()
}

/// Steps 3 and 4: the newest try that got a certificate for this domain and port proves the router and firewall rules.
pub fn proved_at(attempts: &[AttemptRecord], domain: &str, port: u16) -> Option<Timestamp> {
    attempts.iter().find_map(|attempt| {
        let end = attempt.ended.as_ref()?;
        (end.outcome == AttemptOutcome::Got && attempt.domain == domain && attempt.port == port).then_some(end.at)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert_address::records::AttemptEnd;
    use domain::alert_address::{AlertDomain, SenderList};
    use jiff::SignedDuration;
    use uuid::Uuid;

    const DOMAIN: &str = "alerts.yourdomain.example";

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn saved() -> AddressRow {
        AddressRow {
            domain: Some(AlertDomain::parse(DOMAIN).unwrap()),
            port: Some(8443),
            senders: SenderList::tradingview(),
            updated_at: at("2026-12-14T10:40:30Z"),
        }
    }

    fn not_set() -> AddressRow {
        AddressRow { domain: None, port: None, ..saved() }
    }

    fn certificate() -> CertificateRecord {
        CertificateRecord {
            certificate_id: Uuid::nil(),
            acme_account_id: Uuid::nil(),
            domain: DOMAIN.to_owned(),
            chain_pem: String::new(),
            issuer: "Let's Encrypt".to_owned(),
            life: CertificateLife { not_before: at("2026-12-14T09:42:00Z"), not_after: at("2027-03-14T09:42:00Z") },
            window: None,
            window_checked_at: None,
            got_at: at("2026-12-14T10:42:07Z"),
        }
    }

    fn attempt(
        kind: AttemptKind,
        started: &str,
        outcome: AttemptOutcome,
        check_failed: bool,
        reason: &str,
    ) -> AttemptRecord {
        let started_at = at(started);
        AttemptRecord {
            attempt_id: Uuid::now_v7(),
            kind,
            domain: DOMAIN.to_owned(),
            port: 8443,
            started_at,
            ended: Some(AttemptEnd {
                at: started_at + SignedDuration::from_secs(40),
                outcome,
                check_failed,
                reason: (!reason.is_empty()).then(|| reason.to_owned()),
            }),
            trace_id: Uuid::nil(),
        }
    }

    fn local() -> SocketAddr {
        "127.0.0.1:8442".parse().unwrap()
    }

    fn input<'a>(address: &'a AddressRow, now: &str) -> StatusInput<'a> {
        StatusInput {
            now: at(now),
            address,
            local_receiver: local(),
            listen_problem: None,
            certificate: None,
            getting: None,
            attempts: &[],
            next_renewal: None,
            last_message: None,
            quiet: &[],
            latest: None,
        }
    }

    #[test]
    fn h1_not_set_up_is_grey_and_listens_on_this_pc_only() {
        let address = not_set();
        let status = status(&input(&address, "2026-12-15T10:11:10Z"));
        assert_eq!(status.state, AddressState::NotSet);
        assert_eq!(status.light.level, LightLevel::Off);
        assert_eq!(status.light.text, "TradingView: listening on this PC only (127.0.0.1:8442)");
        assert_eq!(status.address, None);
    }

    #[test]
    fn h1_saved_and_waiting_for_the_certificate_stays_grey() {
        let address = saved();
        let status = status(&input(&address, "2026-12-14T10:40:30Z"));
        assert_eq!(status.state, AddressState::Ready);
        assert_eq!(status.light.level, LightLevel::Off);
        assert_eq!(status.address.as_deref(), Some("https://alerts.yourdomain.example/hooks/tradingview"));
    }

    #[test]
    fn h1_getting_the_first_certificate_is_amber() {
        let address = saved();
        let getting = Some(Getting { kind: AttemptKind::First, since: at("2026-12-14T10:41:02Z") });
        let status = status(&StatusInput { getting, ..input(&address, "2026-12-14T10:41:10Z") });
        assert_eq!(status.state, AddressState::Getting);
        assert_eq!(status.light.level, LightLevel::Warn);
        assert_eq!(status.light.text, "TradingView: getting the certificate for alerts.yourdomain.example");
    }

    #[test]
    fn f4_h1_a_failed_check_is_red_with_lets_encrypts_words() {
        let address = saved();
        let reason = "203.0.113.24: Timeout during connect (likely firewall problem)";
        let attempts = [attempt(AttemptKind::First, "2026-12-14T10:41:02Z", AttemptOutcome::Failed, true, reason)];
        let status = status(&StatusInput { attempts: &attempts, ..input(&address, "2026-12-14T10:42:00Z") });
        let problem = Problem::CheckFailed { text: reason.to_owned(), at: at("2026-12-14T10:41:42Z") };
        assert_eq!(status.state, AddressState::NotWorking { problem });
        assert_eq!(status.light.level, LightLevel::Error);
        assert_eq!(
            status.light.text,
            "TradingView: the alert address is not working: Let’s Encrypt could not reach it"
        );
    }

    #[test]
    fn a_cancelled_try_after_a_failure_still_shows_the_failure_and_a_got_one_clears_it() {
        let address = saved();
        let attempts = [
            attempt(AttemptKind::First, "2026-12-14T10:45:00Z", AttemptOutcome::Cancelled, false, ""),
            attempt(
                AttemptKind::First,
                "2026-12-14T10:41:02Z",
                AttemptOutcome::Failed,
                false,
                "Could not reach Let's Encrypt",
            ),
        ];
        let failed = status(&StatusInput { attempts: &attempts, ..input(&address, "2026-12-14T10:46:00Z") });
        assert!(matches!(failed.state, AddressState::NotWorking { problem: Problem::NoCertificate { .. } }));
        assert_eq!(failed.light.text, "TradingView: the alert address is not working: no certificate yet");
        let cancelled_only = [attempts[0].clone()];
        let ready = status(&StatusInput { attempts: &cancelled_only, ..input(&address, "2026-12-14T10:46:00Z") });
        assert_eq!(ready.state, AddressState::Ready);
    }

    #[test]
    fn f3_h1_a_port_that_cannot_listen_is_red_even_with_a_certificate() {
        let address = saved();
        let record = certificate();
        let problem = "Port 8443 on this PC is used by another program. Close it or choose another port.";
        let status = status(&StatusInput {
            listen_problem: Some(problem),
            certificate: Some(InUse { record: &record, key_problem: None }),
            ..input(&address, "2026-12-15T05:54:01Z")
        });
        assert_eq!(status.state, AddressState::NotWorking { problem: Problem::Port { text: problem.to_owned() } });
        assert_eq!(
            status.light.text,
            "TradingView: the alert address is not working: port 8443 on this PC cannot be used"
        );
    }

    #[test]
    fn h1_working_is_green_with_the_last_message_time() {
        let address = saved();
        let record = certificate();
        let message = OutsideMessage {
            received_at: at("2026-12-15T05:54:01Z"),
            strategy: Some("ADC TF".to_owned()),
            instrument: Some("NIFTY".to_owned()),
            handled_us: 3_100,
        };
        let status = status(&StatusInput {
            certificate: Some(InUse { record: &record, key_problem: None }),
            last_message: Some(&message),
            ..input(&address, "2026-12-15T05:54:31Z")
        });
        assert_eq!(status.state, AddressState::Working);
        assert_eq!(status.light.level, LightLevel::Ok);
        assert_eq!(
            status.light.text,
            "TradingView: alerts arrive at alerts.yourdomain.example; last message 11:24:01 IST"
        );
        let certificate = status.certificate.unwrap();
        assert_eq!((certificate.length_days, certificate.days_left), (90, 89));
        // Rule F8: renewed once a third of its life is left (60 days in).
        assert_eq!(certificate.renew_from, at("2027-02-12T09:42:00Z"));
    }

    #[test]
    fn h1_working_with_no_message_yet() {
        let address = saved();
        let record = certificate();
        let status = status(&StatusInput {
            certificate: Some(InUse { record: &record, key_problem: None }),
            ..input(&address, "2026-12-14T10:42:30Z")
        });
        assert_eq!(status.light.text, "TradingView: alerts arrive at alerts.yourdomain.example; no message yet");
    }

    #[test]
    fn h1_a_quiet_row_in_market_hours_is_amber_and_named() {
        let address = saved();
        let record = certificate();
        let quiet = [
            QuietRow {
                strategy: "EMA Band".to_owned(),
                instrument: "BANKNIFTY".to_owned(),
                last_today: Some(at("2026-12-15T05:35:02Z")),
            },
            QuietRow { strategy: "ADC TF".to_owned(), instrument: "NIFTY".to_owned(), last_today: None },
        ];
        let status = status(&StatusInput {
            certificate: Some(InUse { record: &record, key_problem: None }),
            quiet: &quiet,
            ..input(&address, "2026-12-15T05:54:31Z")
        });
        assert_eq!(status.light.level, LightLevel::Warn);
        assert_eq!(
            status.light.text,
            "TradingView: EMA Band BANKNIFTY has sent no message since 11:05:02 IST (and 1 more row)"
        );
    }

    #[test]
    fn f8_h1_renewal_failing_turns_amber_under_14_days_left() {
        let address = saved();
        let record = certificate();
        let attempts = [
            attempt(
                AttemptKind::Renewal,
                "2027-03-05T04:30:00Z",
                AttemptOutcome::Failed,
                false,
                "Could not reach Let's Encrypt from this PC",
            ),
            attempt(AttemptKind::Renewal, "2027-02-12T09:42:00Z", AttemptOutcome::Failed, false, "older reason"),
            attempt(AttemptKind::First, "2026-12-14T10:41:02Z", AttemptOutcome::Got, false, ""),
        ];
        let next = at("2027-03-05T10:30:40Z");
        let message = OutsideMessage {
            received_at: at("2027-03-05T04:32:01Z"),
            strategy: None,
            instrument: None,
            handled_us: 2_000,
        };
        let base = StatusInput {
            certificate: Some(InUse { record: &record, key_problem: None }),
            attempts: &attempts,
            next_renewal: Some(next),
            last_message: Some(&message),
            ..input(&address, "2027-03-05T04:32:31Z")
        };
        let status = status(&base);
        assert_eq!(status.state, AddressState::Working);
        let renewal = status.renewal.unwrap();
        assert_eq!(renewal.since, at("2027-02-12T09:42:00Z"));
        assert_eq!(renewal.reason, "Could not reach Let's Encrypt from this PC");
        assert_eq!(renewal.next_try, Some(next));
        assert_eq!(status.light.level, LightLevel::Warn);
        assert_eq!(
            status.light.text,
            "TradingView: certificate renewal failing, valid 9 more days; last message 10:02:01 IST"
        );
        // With 14 days or more left the light stays green; the Setup tab still says it.
        let earlier = status_at(&base, "2027-02-20T04:32:31Z");
        assert_eq!(earlier.light.level, LightLevel::Ok);
        assert!(earlier.renewal.is_some());
    }

    fn status_at(base: &StatusInput<'_>, now: &str) -> AlertAddressStatus {
        status(&StatusInput { now: at(now), ..*base })
    }

    #[test]
    fn f8_an_expired_certificate_or_a_missing_key_is_red() {
        let address = saved();
        let record = certificate();
        let expired = status(&StatusInput {
            certificate: Some(InUse { record: &record, key_problem: None }),
            ..input(&address, "2027-03-14T09:42:00Z")
        });
        assert_eq!(expired.state, AddressState::NotWorking { problem: Problem::Expired { at: record.life.not_after } });
        assert_eq!(
            expired.light.text,
            "TradingView: the alert address is not working: the certificate ran out on Sun 14 Mar"
        );
        let missing = status(&StatusInput {
            certificate: Some(InUse { record: &record, key_problem: Some("not in the key store") }),
            ..input(&address, "2026-12-15T05:54:31Z")
        });
        assert_eq!(missing.state, AddressState::NotWorking { problem: Problem::KeyMissing });
    }

    #[test]
    fn f4_a_refused_new_certificate_after_the_key_was_lost_shows_the_refusal() {
        let address = saved();
        let record = certificate();
        let reason = "203.0.113.24: Connection refused";
        let attempts = [
            attempt(AttemptKind::First, "2026-12-15T06:10:00Z", AttemptOutcome::Failed, true, reason),
            attempt(AttemptKind::First, "2026-12-14T10:41:02Z", AttemptOutcome::Got, false, ""),
        ];
        let lost = InUse { record: &record, key_problem: Some("not in the key store") };
        let refused = status(&StatusInput {
            certificate: Some(lost),
            attempts: &attempts,
            ..input(&address, "2026-12-15T06:11:00Z")
        });
        let problem = Problem::CheckFailed { text: reason.to_owned(), at: at("2026-12-15T06:10:40Z") };
        assert_eq!(refused.state, AddressState::NotWorking { problem });
        // A failed renewal of a certificate that still works is not such a refusal.
        let renewal = [attempt(AttemptKind::Renewal, "2027-02-12T09:42:00Z", AttemptOutcome::Failed, true, reason)];
        let working = status(&StatusInput {
            certificate: Some(InUse { record: &record, key_problem: None }),
            attempts: &renewal,
            ..input(&address, "2027-02-12T09:43:00Z")
        });
        assert_eq!(working.state, AddressState::Working);
    }

    #[test]
    fn f4_steps_3_and_4_are_proved_by_a_got_certificate_for_this_domain_and_port() {
        let attempts = [
            attempt(AttemptKind::Renewal, "2027-02-12T09:42:00Z", AttemptOutcome::Failed, false, "x"),
            attempt(AttemptKind::First, "2026-12-14T10:41:02Z", AttemptOutcome::Got, false, ""),
        ];
        assert_eq!(proved_at(&attempts, DOMAIN, 8443), Some(at("2026-12-14T10:41:42Z")));
        assert_eq!(proved_at(&attempts, DOMAIN, 9443), None, "another port is not proved");
    }

    #[test]
    fn f5_senders_show_who_and_their_last_message() {
        let address = AddressRow { senders: SenderList::parse(&["52.89.214.238", "198.51.100.7"]).unwrap(), ..saved() };
        let last = [("52.89.214.238".to_owned(), at("2026-12-15T05:54:01Z"))];
        let senders = senders(&address, &last);
        assert_eq!(
            senders[0],
            SenderView {
                address: "52.89.214.238".to_owned(),
                tradingview: true,
                last_message: Some(at("2026-12-15T05:54:01Z"))
            }
        );
        assert_eq!(
            senders[1],
            SenderView { address: "198.51.100.7".to_owned(), tradingview: false, last_message: None }
        );
    }

    #[test]
    fn the_status_bar_line_for_a_got_certificate() {
        assert_eq!(got_words(&certificate().life), "certificate got, valid until Sun 14 Mar 2027");
    }
}
