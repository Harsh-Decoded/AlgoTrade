// The engine's contract with the window (Tauri commands and events), mirroring the Rust types field for field. JSON
// is snake_case everywhere, like the alert receiver's. Instants are RFC 3339 strings in UTC (read them with
// lib/format toMs); ids that also appear in the log are 32 hex digits.

export type TradingMode = 'paper'

export type DatabaseHealth = { state: 'up'; since: string; server: string } | { state: 'down'; since: string; problem: string }

export type ReceiverState = 'listening' | 'refusing'

export type Health = {
  database: DatabaseHealth
  receiver: ReceiverState
  /** such as "127.0.0.1:8443/hooks/tradingview" */
  receiver_address: string
  /** how often the engine checks the database (the banner's countdown) */
  recheck_secs: number
}

export type Outcome = 'accepted' | 'ignored' | 'rejected'

export type DecisionSummary = { action: string; reason: string; decided_at: string; latency_us: number }

/** One request to the alert receiver (decision 0023, pick 8). Claimed fields are as sent, cut to 64 characters. */
export type ReceiptRow = {
  receipt_id: string
  received_at: string
  outcome: Outcome
  /** accepted, duplicate, older_candle, wrong_secret, unknown_strategy, invalid_json, body_too_large, missing_<field>, invalid_<field> */
  reason: string
  strategy: string | null
  instrument: string | null
  side: string | null
  candle_time: string | null
  /** accepted: this alert's decision id; ignored: the decision id of the alert it repeats or follows */
  decision_id: number | null
  handled_us: number
  decision: DecisionSummary | null
}

export type Counts = Record<Outcome, number>

export type DashboardSnapshot = {
  health: Health
  /** today's receipts (IST day), newest first, at most row_limit */
  receipts: ReceiptRow[]
  counts: Counts
  /** midnight IST of the day shown */
  day_start: string
  row_limit: number
}

export type EngineEvent =
  | { kind: 'receipt'; row: ReceiptRow }
  | { kind: 'decision'; decision_id: number; decision: DecisionSummary }
  | { kind: 'health'; health: Health }
  | { kind: 'alert_refused'; received_at: string; trace_id: string }

/** A failed command, RFC 9457 shape (standard 12.3). */
export type Problem = { type: string; title: string; status: number; detail: string; code: string; trace_id: string }

export type CheckName = 'settings' | 'log_folder' | 'database' | 'alert_receiver'
export type CheckState = 'passed' | 'failed' | 'skipped'
export type Check = { name: CheckName; state: CheckState; detail: string }

/** Why start-up stopped (decision 0023, pick 1). Paths under the home folder start with ~. */
export type StartupReport = { trace_id: string; checks: Check[]; settings_file: string; log_folder: string; log_file: string | null }

export type VersionInfo = { version: string; commit: string; built_at: string; environment: 'dev' | 'prod' }

/** "About this copy". Paths under the home folder start with ~. */
export type About = {
  version: string
  commit: string
  built_at: string
  mode: TradingMode
  database: string
  alert_receiver: string
  settings_file: string
  log_folder: string
  log_file: string
}

type Phase =
  | { state: 'starting' }
  | { state: 'running'; about: About; health: Health }
  | { state: 'failed'; report: StartupReport }
  /** quitting: the engine stops in order, then the app exits */
  | { state: 'stopping' }

/** The desktop shell's state; `revision` grows with every change, so a late answer never replaces a newer one. */
export type AppState = Phase & { revision: number; version: VersionInfo }
