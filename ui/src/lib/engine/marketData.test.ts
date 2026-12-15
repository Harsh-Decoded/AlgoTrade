import { QueryClient } from '@tanstack/react-query'
import { describe, expect, it } from 'vitest'
import { connected, marketData } from '@/test/rows'
import { acceptStatus, INSTRUMENTS_KEY, MARKET_DATA_KEY, newerStatus } from './marketData'

/** A client with a status on screen and an Instruments view that has been read. */
function client(shown?: ReturnType<typeof marketData>) {
  const qc = new QueryClient()
  if (shown) qc.setQueryData(MARKET_DATA_KEY, shown)
  qc.setQueryData(INSTRUMENTS_KEY, { read: true })
  return qc
}

const instrumentsReadAgain = (qc: QueryClient) => qc.getQueryState(INSTRUMENTS_KEY)?.isInvalidated ?? false

describe('acceptStatus', () => {
  it('shows a newer status and reads the Instruments view again', () => {
    const qc = client(marketData({ revision: 3 }))
    const next = connected({ revision: 4 })
    acceptStatus(qc, next)
    // equal, not the same object: the query cache keeps the unchanged parts of the old status
    expect(qc.getQueryData(MARKET_DATA_KEY)).toEqual(next)
    expect(instrumentsReadAgain(qc)).toBe(true)
  })
  it('keeps the stream’s newer status when the answer to Test and connect arrives after it', () => {
    const streaming = connected({ revision: 7 })
    const answer = connected({
      revision: 6,
      stream: { state: 'connecting', since: '2026-12-14T02:55:03Z' },
      subscriptions: { in_use: 0, today: 0, busiest: 0, limit: null },
    })
    const qc = client(streaming)
    acceptStatus(qc, answer)
    expect(qc.getQueryData(MARKET_DATA_KEY)).toBe(streaming)
    expect(instrumentsReadAgain(qc)).toBe(false)
  })
  it('changes nothing for the same revision twice', () => {
    const shown = connected({ revision: 5 })
    const qc = client(shown)
    acceptStatus(qc, connected({ revision: 5 }))
    expect(qc.getQueryData(MARKET_DATA_KEY)).toBe(shown)
    expect(instrumentsReadAgain(qc)).toBe(false)
  })
  it('shows the first status that arrives', () => {
    const qc = client()
    const first = marketData({ revision: 0 })
    acceptStatus(qc, first)
    expect(qc.getQueryData(MARKET_DATA_KEY)).toBe(first)
  })
})

describe('newerStatus', () => {
  it('takes the higher revision, and the one on screen when they are the same', () => {
    const older = marketData({ revision: 2 })
    const newer = connected({ revision: 3 })
    expect(newerStatus(older, newer)).toBe(newer)
    expect(newerStatus(newer, older)).toBe(newer)
    expect(newerStatus(newer, connected({ revision: 3 }))).toBe(newer)
    expect(newerStatus(undefined, older)).toBe(older)
  })
})
