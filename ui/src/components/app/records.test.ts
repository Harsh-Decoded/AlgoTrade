import { describe, expect, it } from 'vitest'
import { NEWEST_FIRST, dayOptions, dayWords, firstDay, isRunId, isSortBy, linkedDecision, nextSorting } from './records'
import { runCard } from '@/test/runs'

describe('the day picker (rules C5, D4)', () => {
  it('lists weekdays from the first day to today, newest first, today always in', () => {
    expect(dayOptions('2026-12-10', '2026-12-15')).toEqual(['2026-12-15', '2026-12-14', '2026-12-11', '2026-12-10'])
    expect(dayOptions(null, '2026-12-15')).toEqual(['2026-12-15'])
    expect(dayOptions('2026-12-20', '2026-12-15')).toEqual(['2026-12-15'])
    expect(dayOptions(null, '2026-12-13')).toEqual(['2026-12-13'])
  })

  it('names today as today', () => {
    expect(dayWords('2026-12-15', '2026-12-15')).toBe('Today · Tue 15 Dec')
    expect(dayWords('2026-12-14', '2026-12-15')).toBe('Mon 14 Dec 2026')
  })

  it('starts at the account’s first run', () => {
    const runs = [runCard({ started_at: '2026-12-08T03:30:00Z' }), runCard({ started_at: '2026-12-07T04:11:00Z' }), runCard({ account_id: 'other', started_at: '2026-12-01T04:11:00Z' })]
    expect(firstDay(runs, runs[0]!.account_id)).toBe('2026-12-07')
    expect(firstDay(runs, 'none')).toBeNull()
  })
})

describe('sorting (rule A4)', () => {
  it('a column picked the first time: runs in their order, times and figures largest or newest first; again: the other way', () => {
    expect(nextSorting(NEWEST_FIRST, 'run')).toEqual({ sort: 'run', ascending: true })
    expect(nextSorting(NEWEST_FIRST, 'latency')).toEqual({ sort: 'latency', ascending: false })
    expect(nextSorting(NEWEST_FIRST, 'time')).toEqual({ sort: 'time', ascending: true })
    expect(nextSorting({ sort: 'run', ascending: true }, 'run')).toEqual({ sort: 'run', ascending: false })
  })

  it('reads back only the sorts and runs it knows', () => {
    expect(isSortBy('pnl')).toBe(true)
    expect(isSortBy('size')).toBe(false)
    expect(isRunId(null)).toBe(true)
    expect(isRunId(4)).toBe(false)
  })
})

describe('a decision opened from Trade history (rule A6)', () => {
  it('takes the day, the decision and the run from the link, whichever way the router parsed them', () => {
    expect(linkedDecision({ day: '2026-12-15', decision: '5092', run: 'r1' })).toEqual({ day: '2026-12-15', decisionId: 5092, runId: 'r1' })
    expect(linkedDecision({ day: '2026-12-15', decision: 5092 })).toEqual({ day: '2026-12-15', decisionId: 5092, runId: null })
  })

  it('ignores a link without both, or with a malformed day or number', () => {
    expect(linkedDecision({})).toBeNull()
    expect(linkedDecision({ day: '2026-12-15' })).toBeNull()
    expect(linkedDecision({ day: '15 Dec', decision: '5092' })).toBeNull()
    expect(linkedDecision({ day: '2026-12-15', decision: 'D-5092' })).toBeNull()
    expect(linkedDecision({ day: '2026-12-15', decision: -3 })).toBeNull()
  })
})
