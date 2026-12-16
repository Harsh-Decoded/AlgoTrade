import { describe, expect, it } from 'vitest'
import { accepted, noAction, receipt, runLine, snapshot, traded } from '@/test/rows'
import { withDecision, withReceipt } from './dashboard'

describe('withReceipt', () => {
  it('puts a new receipt on top and counts its outcome', () => {
    const older = accepted({ received_at: '2026-12-14T05:50:00Z' })
    const newer = receipt({ received_at: '2026-12-14T05:55:00Z' })
    const next = withReceipt(snapshot([older]), newer)!
    expect(next.receipts.map((r) => r.receipt_id)).toEqual([newer.receipt_id, older.receipt_id])
    expect(next.counts).toEqual({ accepted: 1, ignored: 0, rejected: 1 })
  })
  it('changes nothing for the same receipt twice', () => {
    const row = accepted()
    const once = snapshot([row])
    expect(withReceipt(once, row)).toBe(once)
  })
  it('keeps receipts newest first even when events arrive out of order, and at most row_limit of them', () => {
    const rows = [3, 1, 2].map((m) => accepted({ received_at: `2026-12-14T05:5${m}:00Z` }))
    let d = snapshot([], { row_limit: 2 })
    for (const r of rows) d = withReceipt(d, r)!
    expect(d.receipts.map((r) => r.received_at)).toEqual(['2026-12-14T05:53:00Z', '2026-12-14T05:52:00Z'])
    expect(d.counts.accepted).toBe(3)
  })
  it('asks for a new snapshot when a receipt belongs to the next IST day', () => {
    expect(withReceipt(snapshot([]), receipt({ received_at: '2026-12-14T18:29:59.999Z' }))).not.toBeNull()
    expect(withReceipt(snapshot([]), receipt({ received_at: '2026-12-14T18:30:00Z' }))).toBeNull()
  })
})

describe('withDecision', () => {
  it('adds the decision to the accepted receipt with its decision id only', () => {
    const pending = accepted({ decision: null, decision_id: 9 })
    const duplicate = receipt({ outcome: 'ignored', reason: 'duplicate', decision_id: 9 })
    const d = withDecision(snapshot([duplicate, pending]), 9, noAction())
    expect(d.receipts[1]!.decision).toEqual(noAction())
    expect(d.receipts[0]!.decision).toBeNull()
  })
  it('changes nothing for a decision whose receipt is not shown', () => {
    const d = snapshot([accepted({ decision_id: 1 })])
    expect(withDecision(d, 2, noAction())).toBe(d)
  })
  it('keeps a run’s outcome when the first sending of the decision arrives after the one with the outcome (brief ALG-8 B8)', () => {
    const preparing = traded([runLine({ held: 'flat', action: 'enter_long', reason: 'side_differs' })])
    const sent = traded()
    const once = withDecision(snapshot([accepted({ decision: null, decision_id: 9 })]), 9, sent)
    expect(once.receipts[0]!.decision!.runs[0]!.outcome).toBe('placed')
    const late = withDecision(once, 9, preparing)
    expect(late.receipts[0]!.decision!.runs[0]!.outcome).toBe('placed')
  })
})
