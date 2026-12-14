import { describe, expect, it } from 'vitest'
import { fmtClock, fmtClockMs, fmtDateTime, fmtDay, fmtHm, fmtInt, fmtMicros, toMs } from './format'

describe('toMs', () => {
  it('reads the engine’s nine fraction digits by cutting them to milliseconds', () => {
    expect(toMs('2026-12-14T05:54:05.094123456Z')).toBe(Date.UTC(2026, 11, 14, 5, 54, 5, 94))
  })
  it('reads an offset and an instant without a fraction', () => {
    expect(toMs('2026-12-14T11:24:05+05:30')).toBe(Date.UTC(2026, 11, 14, 5, 54, 5))
    expect(toMs('2026-12-14T05:54:05.5Z')).toBe(Date.UTC(2026, 11, 14, 5, 54, 5, 500))
  })
})

describe('times are shown in IST whatever the computer’s own zone (addendum C.8, F.6)', () => {
  const at = '2026-12-14T05:54:05.094Z' // 11:24:05.094 IST
  it('formats clocks, candle minutes, days and build times', () => {
    expect(fmtClock(at)).toBe('11:24:05 IST')
    expect(fmtClockMs(at)).toBe('11:24:05.094')
    expect(fmtHm(at)).toBe('11:24')
    expect(fmtDay(at)).toBe('Mon 14 Dec 2026')
    expect(fmtDateTime(at)).toBe('14 Dec 2026, 11:24 IST')
  })
  it('turns the day at midnight IST, not at midnight UTC', () => {
    expect(fmtClock('2026-12-14T18:29:59Z')).toBe('23:59:59 IST')
    expect(fmtDay('2026-12-14T18:29:59Z')).toBe('Mon 14 Dec 2026')
    expect(fmtDay('2026-12-14T18:30:00Z')).toBe('Tue 15 Dec 2026')
  })
  it('shows a dash for a missing or unreadable time', () => {
    expect(fmtClock(null)).toBe('—')
    expect(fmtHm(undefined)).toBe('—')
    expect(fmtDay('not a time')).toBe('—')
  })
})

describe('fmtMicros', () => {
  it('shows whole milliseconds, and under one as <1 ms', () => {
    expect(fmtMicros(0)).toBe('<1 ms')
    expect(fmtMicros(999)).toBe('<1 ms')
    expect(fmtMicros(1000)).toBe('1 ms')
    expect(fmtMicros(3600)).toBe('4 ms')
    expect(fmtMicros(1_204_000)).toBe('1,204 ms')
  })
})

describe('fmtInt', () => {
  it('groups digits the Indian way (addendum F.5)', () => {
    expect(fmtInt(1234567)).toBe('12,34,567')
    expect(fmtInt(0)).toBe('0')
    expect(fmtInt(null)).toBe('—')
  })
})
