// Test data builders for the engine's rows (standard 13.8). Fake values only.
import type { DashboardSnapshot, DecisionSummary, Health, ReceiptRow } from '@/lib/engine/types'

let next = 0

/** A receipt; any field can be overridden. Defaults to a rejected request with no claimed fields. */
export function receipt(over: Partial<ReceiptRow> = {}): ReceiptRow {
  next += 1
  return {
    receipt_id: `00000000-0000-7000-8000-${String(next).padStart(12, '0')}`,
    received_at: '2026-12-14T05:54:05.112Z',
    outcome: 'rejected',
    reason: 'invalid_json',
    strategy: null,
    instrument: null,
    side: null,
    candle_time: null,
    decision_id: null,
    handled_us: 400,
    decision: null,
    ...over,
  }
}

export const noAction = (over: Partial<DecisionSummary> = {}): DecisionSummary => ({
  action: 'no_action',
  reason: 'no_strategy_runs',
  decided_at: '2026-12-14T05:54:05.115Z',
  latency_us: 3100,
  ...over,
})

/** An accepted DEMO NIFTY Long alert with its No action decision. */
export const accepted = (over: Partial<ReceiptRow> = {}): ReceiptRow =>
  receipt({
    outcome: 'accepted',
    reason: 'accepted',
    strategy: 'DEMO',
    instrument: 'NIFTY',
    side: 'Long',
    candle_time: '2026-12-14T05:53:00Z',
    decision_id: 1046,
    handled_us: 3100,
    decision: noAction(),
    ...over,
  })

export const healthy: Health = {
  database: { state: 'up', since: '2026-12-14T04:40:00Z', server: 'PostgreSQL 18.7 on 127.0.0.1:54329' },
  receiver: 'listening',
  receiver_address: '127.0.0.1:8443/hooks/tradingview',
  recheck_secs: 5,
}

export const databaseLost: Health = {
  database: { state: 'down', since: '2026-12-14T05:54:40Z', problem: 'connection refused' },
  receiver: 'refusing',
  receiver_address: '127.0.0.1:8443/hooks/tradingview',
  recheck_secs: 5,
}

/** A snapshot of 14 Dec 2026 (IST) holding these receipts. */
export function snapshot(receipts: ReceiptRow[], over: Partial<DashboardSnapshot> = {}): DashboardSnapshot {
  const counts = { accepted: 0, ignored: 0, rejected: 0 }
  for (const r of receipts) counts[r.outcome] += 1
  return { health: healthy, receipts, counts, day_start: '2026-12-13T18:30:00Z', row_limit: 50, ...over }
}
