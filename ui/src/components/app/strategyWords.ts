// The Strategies screen in words (brief ALG-7 part 7a, approved preview docs/design/screens/strategies): candle
// lengths, sides and missing-signal times, each strategy's light in the list and each alert row's on-time light (rule
// D4), what was not followed today, the history badges and the example message for the script author. Pure,
// unit-tested.
import type { LightTone } from '@/components/app/lights'
import type { Tone } from '@/components/app/badges'
import { reasonWords } from '@/lib/engine/words'
import type { AlertRowView, NotFollowedView, SideName, StrategyHistoryRow, StrategyView } from '@/lib/engine/types'
import { fmtDate, fmtHm, fmtShortDate, fmtTime, istDay, toMs } from '@/lib/format'

/** The candle lengths TradingView's minute charts offer (rule A7). */
export const CANDLE_MINUTES = [1, 2, 3, 5, 10, 15, 30, 60] as const

/** Both missing-signal times can be at most 120 minutes (rule A9). */
export const MAX_WATCH_SECS = 7200

/** The sides in the plan's order and words. */
export const SIDES: readonly { side: SideName; word: string }[] = [
  { side: 'long', word: 'Long' },
  { side: 'short', word: 'Short' },
  { side: 'flat', word: 'Flat' },
]

/** "1 min 30 s", "5 min", "45 s": a missing-signal time in words (as the engine writes it). */
export function durationWords(secs: number): string {
  const minutes = Math.floor(secs / 60)
  const seconds = secs % 60
  if (minutes === 0) return `${seconds} s`
  return seconds === 0 ? `${minutes} min` : `${minutes} min ${seconds} s`
}

/**
 * A missing-signal time as typed: "1 min 30 s", "5 min", "45 s", "1m 30s", "2 minutes"; null for anything else (a bare
 * number says nothing about its unit, so it is not read).
 */
export function parseDuration(text: string): number | null {
  const m = /^\s*(?:(\d{1,3})\s*(?:m|min|mins|minute|minutes))?\s*(?:(\d{1,4})\s*(?:s|sec|secs|second|seconds))?\s*$/i.exec(text)
  if (!m || (m[1] === undefined && m[2] === undefined)) return null
  return Number(m[1] ?? 0) * 60 + Number(m[2] ?? 0)
}

/** "1 minute", "10 minutes". */
export const candleWords = (minutes: number) => (minutes === 1 ? '1 minute' : `${minutes} minutes`)

/** "1-minute candles". */
export const candlesLabel = (minutes: number) => `${minutes}-minute candles`

const SIDE_WORD: Record<SideName, string> = { long: 'Long', short: 'Short', flat: 'Flat' }

/** "Long, Short, Flat"; "Long, Flat"; "Long". */
export const sidesWords = (sides: readonly SideName[]): string => sides.map((s) => SIDE_WORD[s]).join(', ')

/** "Mon 14 Dec 2026 16:31 IST": when a strategy was added or retired. */
export const dayAndMinute = (at: string): string => `${fmtDate(istDay(at))} ${fmtHm(at)} IST`

/** What a strategy that does not send every side rejects: "a Short message is rejected"; null when it sends all three. */
export function missingSidesWords(sides: readonly SideName[]): string | null {
  const missing = SIDES.filter((s) => !sides.includes(s.side)).map((s) => s.word)
  if (missing.length === 0) return null
  if (missing.length === 1) return `a ${missing[0]} message is rejected`
  return `${missing.join(' and ')} messages are rejected`
}

/** Rule C7: "more than 1 minute after its candle ends". */
export const lateWords = (candleMinutes: number) => `more than ${candleWords(candleMinutes)} after its candle ends`

/** Rule A7: "the 15:29 candle ends at 15:30", "the 15:25 candle ends at 15:30, after 5 minutes". */
export function lastCandleWords(s: Pick<StrategyView, 'last_candle' | 'last_candle_minutes' | 'candle_minutes'>): string {
  const shorter = s.last_candle_minutes < s.candle_minutes ? `, after ${candleWords(s.last_candle_minutes)}` : ''
  return `the ${s.last_candle} candle ends at 15:30${shorter}`
}

const MINUTE_MS = 60_000

/** The calendar day after "2026-12-14": "2026-12-15". */
export function dayAfter(day: string): string {
  const [y = 0, m = 1, d = 1] = day.split('-').map(Number)
  return new Date(Date.UTC(y, m - 1, d + 1)).toISOString().slice(0, 10)
}

/**
 * The first message of the next session: the 09:15 candle ends one candle after the open (the open is 09:15). With
 * the IST day of today, the next session is named "today" or "tomorrow" too.
 */
export function firstMessageWords(candleMinutes: number, nextOpen: string, today?: string): string {
  const at = toMs(nextOpen) + candleMinutes * MINUTE_MS
  const day = istDay(nextOpen)
  const date = fmtShortDate(day)
  const when = today && day === today ? `today, ${date}` : today && day === dayAfter(today) ? `tomorrow, ${date}` : `on ${date}`
  return `Messages start with the 09:15 candle ${when}, at ${fmtHm(at)} IST`
}

/** A light in words: its tone (colour and icon, never colour alone), its word and its detail on hover. */
export type Lamp = { tone: LightTone; word: string; title: string }

/** What the lights know besides the strategy: whether the view is current, and the session times. */
export type LampContext = { stale: boolean; asOf: string; marketOpen: boolean; nextOpen: string }

/** The light once the day's last candle has ended: from 15:30, while options still trade until 15:45, and after it. */
const messagesEnded = (s: StrategyView, ctx: LampContext): Lamp => ({
  tone: 'off',
  word: ctx.marketOpen ? 'Messages ended' : 'Market closed',
  title: firstMessageWords(s.candle_minutes, ctx.nextOpen),
})

/** Rule D4: an alert row's on-time light. */
export function rowLamp(s: StrategyView, row: AlertRowView, ctx: LampContext): Lamp {
  if (ctx.stale) return { tone: 'off', word: 'Not updating', title: `As of ${fmtTime(ctx.asOf)} IST: the database is not reachable` }
  const alertTime = `${s.name}’s alert time of ${durationWords(s.alert_after_secs)}`
  switch (row.light.state) {
    case 'retired':
      return { tone: 'off', word: 'Retired', title: 'A retired strategy’s messages are rejected' }
    case 'market_closed':
      return messagesEnded(s, ctx)
    case 'on_time':
      return { tone: 'ok', word: 'On time', title: `Last accepted message at ${fmtTime(row.last?.received_at)} IST, inside ${alertTime}` }
    case 'quiet': {
      const since = row.light.last_today
      return since
        ? { tone: 'warn', word: `Late · none since ${fmtTime(since)}`, title: `No accepted message since ${fmtTime(since)} IST: longer than ${alertTime}` }
        : { tone: 'warn', word: 'Late · none today', title: `No accepted message since the market opened: longer than ${alertTime}` }
    }
  }
}

/** The newest accepted message of any of the strategy's rows. */
function newestMessage(s: StrategyView): string | null {
  let newest: string | null = null
  for (const row of s.rows) if (row.last && (newest === null || toMs(row.last.received_at) > toMs(newest))) newest = row.last.received_at
  return newest
}

/** The strategy's light in the list: what most needs a look first. Null for a retired strategy (its line says so). */
export function listLamp(s: StrategyView, ctx: LampContext): Lamp | null {
  if (s.retired_at) return null
  if (ctx.stale) return { tone: 'off', word: 'Not updating', title: `As of ${fmtTime(ctx.asOf)} IST` }
  if (s.not_mapped.length > 0) {
    const names = s.not_mapped.map((n) => n.instrument).join(', ')
    return { tone: 'warn', word: 'Not mapped', title: `Messages for ${names} are rejected: no alert for ${s.not_mapped.length === 1 ? 'it' : 'them'}` }
  }
  const version = s.development ? null : s.message_version
  if (version && !version.matches_newest_copy) {
    const newest = s.copies[0]
    const copy = newest ? `the newest copy is ${newest.version}` : 'it has no script copy yet'
    return { tone: 'warn', word: 'Version differs', title: `Its messages carry script version ${version.version}; ${copy}` }
  }
  const quiet = s.rows.filter((r) => r.light.state === 'quiet')
  if (quiet.length > 0) {
    const title = quiet
      .map((r) => {
        const since = r.light.state === 'quiet' ? r.light.last_today : null
        return since ? `${r.instrument}: no accepted message since ${fmtTime(since)} IST` : `${r.instrument}: no accepted message since the market opened`
      })
      .join('; ')
    return { tone: 'warn', word: `${quiet.length} late`, title }
  }
  if (s.rows.length === 0) return { tone: 'off', word: 'No alert', title: 'Add an alert for each instrument whose chart runs the script' }
  if (s.rows.every((r) => r.light.state === 'market_closed')) return messagesEnded(s, ctx)
  return { tone: 'ok', word: 'On time', title: s.development ? 'From just send-alert on this PC' : 'Every alert on time' }
}

/** The list's second line: the instruments and the newest accepted message, or when it retired. */
export function listLine(s: StrategyView): string {
  const instruments = s.rows.map((r) => r.instrument).join(', ')
  if (s.retired_at) return [`Retired ${fmtShortDate(istDay(s.retired_at))}`, instruments].filter(Boolean).join(' · ')
  if (!instruments) return 'no alert yet'
  const newest = newestMessage(s)
  return `${instruments} · ${newest ? fmtTime(newest) : 'no message yet'}`
}

/** One message that was not followed: "Ignored, same candle as D-314: the 10:06 candle at 10:07:03". */
export function notFollowedLine(item: NotFollowedView): string {
  const what = `${item.outcome === 'ignored' ? 'Ignored' : 'Rejected'}, ${reasonWords(item)}`
  const candle = item.candle_time ? `the ${fmtHm(item.candle_time)} candle at ` : 'at '
  return `${what}: ${candle}${fmtTime(item.received_at)}`
}

/** The Today cell's detail: why messages were not followed, or that every one was. */
export function todayDetail(row: AlertRowView): string {
  if (row.not_followed_today === 0) return 'Every message today was accepted'
  const lines = row.not_followed.map(notFollowedLine)
  const more = row.not_followed_today - row.not_followed.length
  if (more > 0) lines.push(`and ${more} more`)
  return lines.join('; ')
}

/** A quiet row's hint under the alerts (rule D4): when the last message came and which candle has had none since. */
export function quietHint(s: StrategyView, row: AlertRowView): string | null {
  if (row.light.state !== 'quiet') return null
  const after = 'TradingView’s alert log shows whether that alert fired. The missing-signal watch of each run on it acts on this.'
  const since = row.light.last_today
  if (!since || !row.last) return `${row.instrument}: no accepted message since the market opened. ${after}`
  const next = toMs(row.last.candle_time) + s.candle_minutes * MINUTE_MS
  const nextEnd = next + s.candle_minutes * MINUTE_MS
  return `${row.instrument}: no accepted message since ${fmtTime(since)} IST, and the ${fmtHm(next)} candle ended at ${fmtHm(nextEnd)}. ${after}`
}

/** A history line's badge tone: added in green, made at start-up (development) in amber, the rest plain. */
export function historyTone(row: StrategyHistoryRow): Tone {
  if (row.event !== 'strategy.added') return 'neutral'
  return row.what === 'Made at start-up' ? 'warning' : 'success'
}

/** "6 values: slow view candles 30 minutes, lead factor 1.27, …" for a script copy's row. */
export function valuesLine(values: readonly { name: string; value: string }[]): string {
  if (values.length === 0) return 'No values'
  const count = values.length === 1 ? '1 value' : `${values.length} values`
  return `${count}: ${values.map((v) => `${v.name.toLowerCase()} ${v.value}`).join(', ')}`
}

const OPEN_MINUTES = 9 * 60 + 15
const SAMPLE_MINUTES = 11 * 60 + 24
const p2 = (n: number) => String(n).padStart(2, '0')

/**
 * The example message for the script author (rule B2): the day's candle on the strategy's own candles that ended
 * last before 11:24 IST, with made-up side values. The secret is never shown.
 */
export function sampleMessage(s: Pick<StrategyView, 'name' | 'candle_minutes' | 'copies'>, instrument: string, day: string): string {
  const step = s.candle_minutes
  const start = OPEN_MINUTES + Math.max(0, Math.floor((SAMPLE_MINUTES - OPEN_MINUTES) / step) * step - step)
  const at = (minutes: number) => `${day}T${p2(Math.floor(minutes / 60))}:${p2(minutes % 60)}:00+05:30`
  const message = {
    strategy: s.name,
    instrument,
    side: 'long',
    previous_side: 'short',
    side_since: at(OPEN_MINUTES + 27),
    side_since_price: '24180.55',
    candle_time: at(start),
    script_version: s.copies[0]?.version ?? `${day}.1`,
    secret: '(the secret code)',
  }
  return JSON.stringify(message, null, 2)
}
