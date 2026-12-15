import { describe, expect, it } from 'vitest'
import {
  fmtBytes,
  fmtClock,
  fmtClockMs,
  fmtDate,
  fmtDateTime,
  fmtDay,
  fmtDayTime,
  fmtDecimal,
  fmtHm,
  fmtInt,
  fmtLongDate,
  fmtMicros,
  fmtPrice,
  fmtShortDate,
  fmtStrike,
  fmtTime,
  istDay,
  toMs,
} from './format'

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

describe('Market Data times and calendar days (brief ALG-5)', () => {
  it('formats a time next to words that say IST, and a moment of the coming days', () => {
    expect(fmtTime('2026-12-14T03:00:07.512Z')).toBe('08:30:07')
    expect(fmtDayTime('2026-12-15T02:55:00Z')).toBe('Tue 15 Dec, 08:25 IST')
  })
  it('reads a calendar day as an IST day, without moving it through a time zone', () => {
    expect(fmtDate('2026-12-14')).toBe('Mon 14 Dec 2026')
    expect(fmtShortDate('2026-12-15')).toBe('Tue 15 Dec')
    expect(fmtLongDate('2027-09-29')).toBe('29 Sep 2027')
    expect(fmtDate('2027-01-01')).toBe('Fri 1 Jan 2027')
    expect(fmtDate('14 Dec')).toBe('—')
    expect(fmtShortDate(null)).toBe('—')
  })
  it('gives the IST day of an instant, which is the next UTC day from 18:30 UTC', () => {
    expect(istDay('2026-12-14T18:29:59Z')).toBe('2026-12-14')
    expect(istDay('2026-12-14T18:30:00Z')).toBe('2026-12-15')
    expect(istDay(null)).toBeNull()
  })
})

describe('prices and decimals from the engine’s text (standard 5.14, addendum F.5)', () => {
  it('shows a price with two decimals and Indian grouping', () => {
    expect(fmtPrice('24238.65')).toBe('24,238.65')
    expect(fmtPrice('1412.3')).toBe('1,412.30')
    expect(fmtPrice('12345678')).toBe('1,23,45,678.00')
    expect(fmtPrice('-1200.5')).toBe('−1,200.50')
    expect(fmtPrice('0.05')).toBe('0.05')
  })
  it('shows a strike gap or tick size without trailing zeros', () => {
    expect(fmtDecimal('50.00')).toBe('50')
    expect(fmtDecimal('2.50')).toBe('2.5')
    expect(fmtDecimal('0.05')).toBe('0.05')
    expect(fmtDecimal('1000')).toBe('1,000')
  })
  it('shows a strike as traders write it: no grouping, no trailing zeros', () => {
    expect(fmtStrike('24250')).toBe('24250')
    expect(fmtStrike('24250.00')).toBe('24250')
    expect(fmtStrike('1262.50')).toBe('1262.5')
    expect(fmtStrike(null)).toBe('—')
    expect(fmtStrike('-5')).toBe('—')
  })
  it('shows a dash for a missing or unreadable number', () => {
    expect(fmtPrice(null)).toBe('—')
    expect(fmtPrice('1e5')).toBe('—')
    expect(fmtDecimal('')).toBe('—')
  })
  it('shows a file size', () => {
    expect(fmtBytes(3_240_000)).toBe('3.2 MB')
    expect(fmtBytes(820_400)).toBe('820 KB')
    expect(fmtBytes(512)).toBe('512 B')
  })
})
