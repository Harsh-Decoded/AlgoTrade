// The Strategies screen in words (brief ALG-7 part 7a): the lights, lines and hints of the approved preview, from
// the preview's sample (Tue 15 Dec 2026, 11:24 IST). Sample values only.
import { describe, expect, it } from 'vitest'
import { alertRowView, demoView, emaBandView, lastMessage, scriptCopyView, strategyView, trendView } from '@/test/rows'
import {
  candleWords,
  candlesLabel,
  dayAndMinute,
  durationWords,
  firstMessageWords,
  historyTone,
  lastCandleWords,
  lateWords,
  listLamp,
  listLine,
  missingSidesWords,
  notFollowedLine,
  parseDuration,
  quietHint,
  rowLamp,
  sampleMessage,
  sidesWords,
  todayDetail,
  valuesLine,
  type LampContext,
} from './strategyWords'

const LIVE: LampContext = { stale: false, asOf: '2026-12-15T05:54:31Z', marketOpen: true, nextOpen: '2026-12-16T03:45:00Z' }
const MONDAY_EVENING: LampContext = { stale: false, asOf: '2026-12-14T11:03:20Z', marketOpen: false, nextOpen: '2026-12-15T03:45:00Z' }
/** Options still trade, the day's messages have ended (brief ALG-24 N4). */
const MONDAY_1535: LampContext = { ...MONDAY_EVENING, asOf: '2026-12-14T10:05:00Z', marketOpen: true }
const DOWN: LampContext = { stale: true, asOf: '2026-12-15T05:50:14Z', marketOpen: true, nextOpen: '2026-12-16T03:45:00Z' }

/** EMA Band with BANKNIFTY quiet since its 10:55 candle's message at 11:05:02 (the preview's "A row late"). */
function emaLate() {
  const ema = emaBandView()
  const bank = ema.rows[1]!
  const late = alertRowView({
    ...bank,
    last: lastMessage({ side: 'flat', candle_time: '2026-12-15T05:25:00Z', received_at: '2026-12-15T05:35:02Z', decision_id: 377 }),
    accepted_today: 10,
    light: { state: 'quiet', last_today: '2026-12-15T05:35:02Z' },
  })
  return { ...ema, rows: [ema.rows[0]!, late] }
}

describe('missing-signal times', () => {
  it('a9 writes a time as the engine does and reads what the operator types', () => {
    expect(durationWords(90)).toBe('1 min 30 s')
    expect(durationWords(300)).toBe('5 min')
    expect(durationWords(45)).toBe('45 s')
    expect(durationWords(7200)).toBe('120 min')
    expect(parseDuration('1 min 30 s')).toBe(90)
    expect(parseDuration(' 11 min ')).toBe(660)
    expect(parseDuration('45 s')).toBe(45)
    expect(parseDuration('1m30s')).toBe(90)
    expect(parseDuration('2 minutes')).toBe(120)
    expect(parseDuration('5 mins')).toBe(300)
  })

  it('a9 does not read a bare number or a time with a unit missing', () => {
    expect(parseDuration('90')).toBeNull()
    expect(parseDuration('1 min 30')).toBeNull()
    expect(parseDuration('')).toBeNull()
    expect(parseDuration('soon')).toBeNull()
  })
})

describe('candles and sides', () => {
  it('a7 names the candle length, the day’s last candle and when a message is late', () => {
    expect(candleWords(1)).toBe('1 minute')
    expect(candleWords(10)).toBe('10 minutes')
    expect(candlesLabel(15)).toBe('15-minute candles')
    expect(lastCandleWords(strategyView())).toBe('the 15:29 candle ends at 15:30')
    expect(lastCandleWords(emaBandView())).toBe('the 15:25 candle ends at 15:30, after 5 minutes')
    expect(lateWords(1)).toBe('more than 1 minute after its candle ends')
  })

  it('a8 c5 says which sides a strategy sends and which messages it rejects', () => {
    expect(sidesWords(['long', 'short', 'flat'])).toBe('Long, Short, Flat')
    expect(sidesWords(['long', 'flat'])).toBe('Long, Flat')
    expect(sidesWords(['long'])).toBe('Long')
    expect(missingSidesWords(['long', 'short', 'flat'])).toBeNull()
    expect(missingSidesWords(['long', 'flat'])).toBe('a Short message is rejected')
    expect(missingSidesWords(['long'])).toBe('Short and Flat messages are rejected')
  })

  it('dates when a strategy was added or retired to the minute, in IST', () => {
    expect(dayAndMinute('2026-12-14T11:01:05Z')).toBe('Mon 14 Dec 2026 16:31 IST')
  })

  it('the first message of the next session comes when the 09:15 candle ends', () => {
    expect(firstMessageWords(1, '2026-12-15T03:45:00Z')).toBe('Messages start with the 09:15 candle on Tue 15 Dec, at 09:16 IST')
    expect(firstMessageWords(10, '2026-12-16T03:45:00Z')).toBe('Messages start with the 09:15 candle on Wed 16 Dec, at 09:25 IST')
    expect(firstMessageWords(1, '2026-12-15T03:45:00Z', '2026-12-14')).toBe('Messages start with the 09:15 candle tomorrow, Tue 15 Dec, at 09:16 IST')
    expect(firstMessageWords(1, '2026-12-15T03:45:00Z', '2026-12-15')).toBe('Messages start with the 09:15 candle today, Tue 15 Dec, at 09:16 IST')
    expect(firstMessageWords(1, '2027-01-01T03:45:00Z', '2026-12-31')).toBe('Messages start with the 09:15 candle tomorrow, Fri 1 Jan, at 09:16 IST')
    expect(firstMessageWords(1, '2026-12-21T03:45:00Z', '2026-12-18')).toBe('Messages start with the 09:15 candle on Mon 21 Dec, at 09:16 IST')
  })
})

describe('an alert row’s on-time light (rule D4)', () => {
  it('d4 is green while the last accepted message is inside the alert time', () => {
    const s = strategyView()
    expect(rowLamp(s, s.rows[0]!, LIVE)).toEqual({ tone: 'ok', word: 'On time', title: 'Last accepted message at 11:24:01 IST, inside ADC TF’s alert time of 1 min 30 s' })
  })

  it('d4 is amber with the last time once the alert time has passed, or “none today”', () => {
    const s = emaLate()
    expect(rowLamp(s, s.rows[1]!, LIVE)).toEqual({
      tone: 'warn',
      word: 'Late · none since 11:05:02',
      title: 'No accepted message since 11:05:02 IST: longer than EMA Band’s alert time of 11 min',
    })
    const none = alertRowView({ last: null, light: { state: 'quiet', last_today: null } })
    expect(rowLamp(s, none, LIVE)).toMatchObject({ tone: 'warn', word: 'Late · none today' })
  })

  it('d4 is grey when the market is closed, for a retired strategy, and while the view is not current', () => {
    const fresh = strategyView({ rows: [alertRowView({ last: null, light: { state: 'market_closed' } })] })
    expect(rowLamp(fresh, fresh.rows[0]!, MONDAY_EVENING)).toEqual({ tone: 'off', word: 'Market closed', title: 'Messages start with the 09:15 candle on Tue 15 Dec, at 09:16 IST' })
    expect(rowLamp(fresh, fresh.rows[0]!, MONDAY_1535)).toMatchObject({ tone: 'off', word: 'Messages ended' })
    const trend = trendView()
    expect(rowLamp(trend, trend.rows[0]!, LIVE)).toEqual({ tone: 'off', word: 'Retired', title: 'A retired strategy’s messages are rejected' })
    expect(rowLamp(strategyView(), alertRowView(), DOWN)).toEqual({ tone: 'off', word: 'Not updating', title: 'As of 11:20:14 IST: the database is not reachable' })
  })
})

describe('a strategy’s light and line in the list', () => {
  it('shows what most needs a look: not mapped, then a differing version, then late rows', () => {
    const unmapped = strategyView({ not_mapped: [{ instrument: 'BANKNIFTY', count: 3, last_at: '2026-12-15T05:52:01Z' }] })
    expect(listLamp(unmapped, LIVE)).toEqual({ tone: 'warn', word: 'Not mapped', title: 'Messages for BANKNIFTY are rejected: no alert for it' })
    const differs = strategyView({ message_version: { version: '2026-12-15.1', since: '2026-12-15T05:40:01Z', matches_newest_copy: false } })
    expect(listLamp(differs, LIVE)).toEqual({ tone: 'warn', word: 'Version differs', title: 'Its messages carry script version 2026-12-15.1; the newest copy is 2026-12-14.1' })
    const noCopy = strategyView({ copies: [], message_version: { version: '2026-12-15.1', since: '2026-12-15T05:40:01Z', matches_newest_copy: false } })
    expect(listLamp(noCopy, LIVE)?.title).toBe('Its messages carry script version 2026-12-15.1; it has no script copy yet')
    expect(listLamp(emaLate(), LIVE)).toEqual({ tone: 'warn', word: '1 late', title: 'BANKNIFTY: no accepted message since 11:05:02 IST' })
  })

  it('is green when every alert is on time, grey with no alert, market closed or not updating, none when retired', () => {
    expect(listLamp(strategyView(), LIVE)).toEqual({ tone: 'ok', word: 'On time', title: 'Every alert on time' })
    expect(listLamp(demoView(), LIVE)).toEqual({ tone: 'ok', word: 'On time', title: 'From just send-alert on this PC' })
    expect(listLamp(strategyView({ rows: [] }), LIVE)).toMatchObject({ tone: 'off', word: 'No alert' })
    const fresh = strategyView({ rows: [alertRowView({ last: null, light: { state: 'market_closed' } })] })
    expect(listLamp(fresh, MONDAY_EVENING)).toMatchObject({ tone: 'off', word: 'Market closed' })
    expect(listLamp(fresh, MONDAY_1535)).toMatchObject({ tone: 'off', word: 'Messages ended' })
    expect(listLamp(strategyView(), DOWN)).toEqual({ tone: 'off', word: 'Not updating', title: 'As of 11:20:14 IST' })
    expect(listLamp(trendView(), LIVE)).toBeNull()
  })

  it('the line names the instruments with the newest accepted message, or when the strategy retired', () => {
    expect(listLine(strategyView())).toBe('NIFTY · 11:24:01')
    expect(listLine(emaBandView())).toBe('NIFTY, BANKNIFTY · 11:15:03')
    expect(listLine(strategyView({ rows: [alertRowView({ last: null })] }))).toBe('NIFTY · no message yet')
    expect(listLine(strategyView({ rows: [] }))).toBe('no alert yet')
    expect(listLine(trendView())).toBe('Retired Mon 14 Dec · NIFTY')
  })
})

describe('what was not followed today', () => {
  it('c6 c7 lists each message that was not followed, newest first, and how many more', () => {
    const row = alertRowView()
    expect(todayDetail(row)).toBe('Ignored, same candle as D-400: the 11:19 candle at 11:20:01; Ignored, same candle as D-314: the 10:06 candle at 10:07:03')
    expect(todayDetail(alertRowView({ not_followed_today: 5 }))).toMatch(/; and 3 more$/)
    expect(todayDetail(alertRowView({ not_followed_today: 0, not_followed: [] }))).toBe('Every message today was accepted')
    expect(notFollowedLine({ received_at: '2026-12-15T05:26:20Z', outcome: 'ignored', reason: 'late', candle_time: '2026-12-15T05:05:00Z', decision_id: null })).toBe(
      'Ignored, late: the 10:35 candle at 10:56:20',
    )
    expect(notFollowedLine({ received_at: '2026-12-15T05:40:00Z', outcome: 'rejected', reason: 'wrong_secret', candle_time: null, decision_id: null })).toBe('Rejected, wrong secret code: at 11:10:00')
  })

  it('d4 a late row’s hint says which candle has had no message since', () => {
    const s = emaLate()
    expect(quietHint(s, s.rows[1]!)).toBe(
      'BANKNIFTY: no accepted message since 11:05:02 IST, and the 11:05 candle ended at 11:15. TradingView’s alert log shows whether that alert fired. The missing-signal watch of each run on it acts on this.',
    )
    expect(quietHint(s, alertRowView({ last: null, light: { state: 'quiet', last_today: null } }))).toMatch(/^NIFTY: no accepted message since the market opened\. /)
    expect(quietHint(s, s.rows[0]!)).toBeNull()
  })
})

describe('history, script copies and the example message', () => {
  it('colours the added line green, the start-up line amber and the rest plain', () => {
    const [script, , , added] = strategyView().history
    expect(historyTone(added!)).toBe('success')
    expect(historyTone(script!)).toBe('neutral')
    expect(historyTone(demoView().history[0]!)).toBe('warning')
  })

  it('e2 sums up a copy’s values', () => {
    expect(valuesLine(scriptCopyView().values)).toBe(
      '6 values: slow view candles 30 minutes, lead factor 1.27, slow average 63 candles of HLC3, fast view averages 14, from 5 to 300 candles, base average 113 candles, trend average last 30 calendar days',
    )
    expect(valuesLine([{ name: 'Lead factor', value: '1.27' }])).toBe('1 value: lead factor 1.27')
    expect(valuesLine([])).toBe('No values')
  })

  it('b2 the example message is on the strategy’s own candles, carries its newest copy’s version and never the secret', () => {
    const adc = JSON.parse(sampleMessage(strategyView(), 'NIFTY', '2026-12-15')) as Record<string, string>
    expect(adc).toEqual({
      strategy: 'ADC TF',
      instrument: 'NIFTY',
      side: 'long',
      previous_side: 'short',
      side_since: '2026-12-15T09:42:00+05:30',
      side_since_price: '24180.55',
      candle_time: '2026-12-15T11:23:00+05:30',
      script_version: '2026-12-14.1',
      secret: '(the secret code)',
    })
    const ema = JSON.parse(sampleMessage(emaBandView({ copies: [] }), 'BANKNIFTY', '2026-12-15')) as Record<string, string>
    expect(ema.candle_time).toBe('2026-12-15T11:05:00+05:30')
    expect(ema.script_version).toBe('2026-12-15.1')
    const hourly = JSON.parse(sampleMessage(strategyView({ candle_minutes: 60 }), 'NIFTY', '2026-12-15')) as Record<string, string>
    expect(hourly.candle_time).toBe('2026-12-15T10:15:00+05:30')
  })
})
