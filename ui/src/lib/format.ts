// One clock: IST. Every timestamp the UI shows goes through these formatters; the computer's own time zone is never
// shown. IST is UTC+05:30 all year, so the zone is fixed (addendum C.8, F.6).
export const IST = 'Asia/Kolkata'

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
const DAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']
const IST_OFFSET_MS = 330 * 60_000
const p2 = (n: number) => String(n).padStart(2, '0')
const p3 = (n: number) => String(n).padStart(3, '0')

/**
 * Milliseconds since 1970 of an RFC 3339 instant. The engine writes up to nine fraction digits (PostgreSQL keeps
 * microseconds); they are cut to three first, since not every webview's Date reads more.
 */
export function toMs(iso: string): number {
  const m = /^(.+T\d{2}:\d{2}:\d{2})(?:\.(\d+))?(Z|[+-]\d{2}:\d{2})$/i.exec(iso)
  if (!m) return Date.parse(iso)
  const fraction = (m[2] ?? '').slice(0, 3).padEnd(3, '0')
  return Date.parse(`${m[1]}.${fraction}${m[3]}`)
}

const toDate = (v: string | number | Date) => (v instanceof Date ? v : new Date(typeof v === 'string' ? toMs(v) : v))

/** Calendar parts of an instant in IST. */
export function istParts(d: Date) {
  const t = new Date(d.getTime() + IST_OFFSET_MS)
  return {
    y: t.getUTCFullYear(),
    mo: t.getUTCMonth(),
    d: t.getUTCDate(),
    wd: t.getUTCDay(),
    h: t.getUTCHours(),
    mi: t.getUTCMinutes(),
    s: t.getUTCSeconds(),
    ms: t.getUTCMilliseconds(),
  }
}

type Instant = string | number | Date | null | undefined

function parts(v: Instant) {
  if (v === null || v === undefined || v === '') return null
  const d = toDate(v)
  return Number.isNaN(d.getTime()) ? null : istParts(d)
}

/** `14:32:07 IST` (clocks, same-day events). */
export function fmtClock(v: Instant): string {
  const x = parts(v)
  return x ? `${p2(x.h)}:${p2(x.mi)}:${p2(x.s)} IST` : '—'
}

/** `14:32:07.094`: a column whose head already says IST, to the millisecond (alert arrival). */
export function fmtClockMs(v: Instant): string {
  const x = parts(v)
  return x ? `${p2(x.h)}:${p2(x.mi)}:${p2(x.s)}.${p3(x.ms)}` : '—'
}

/** `14:32:07`: a time next to words that already say IST, or in a column headed IST. */
export function fmtTime(v: Instant): string {
  const x = parts(v)
  return x ? `${p2(x.h)}:${p2(x.mi)}:${p2(x.s)}` : '—'
}

/** `Tue 15 Dec, 08:25 IST` (a moment within the next days: session ends, next login). */
export function fmtDayTime(v: Instant): string {
  const x = parts(v)
  return x ? `${DAYS[x.wd]} ${x.d} ${MONTHS[x.mo]}, ${p2(x.h)}:${p2(x.mi)} IST` : '—'
}

/** `14:32`: a column whose head already says IST, to the minute (candle times). */
export function fmtHm(v: Instant): string {
  const x = parts(v)
  return x ? `${p2(x.h)}:${p2(x.mi)}` : '—'
}

/** The IST calendar day of an instant, written "2026-12-14" (to compare with the engine's days). */
export function istDay(v: Instant): string | null {
  const x = parts(v)
  return x ? `${x.y}-${p2(x.mo + 1)}-${p2(x.d)}` : null
}

/** `Mon 14 Dec 2026` (the status bar's date). */
export function fmtDay(v: Instant): string {
  const x = parts(v)
  return x ? `${DAYS[x.wd]} ${x.d} ${MONTHS[x.mo]} ${x.y}` : '—'
}

/** `14 Dec 2026, 12:10 IST` (build time in About). */
export function fmtDateTime(v: Instant): string {
  const x = parts(v)
  return x ? `${x.d} ${MONTHS[x.mo]} ${x.y}, ${p2(x.h)}:${p2(x.mi)} IST` : '—'
}

/** A duration measured in microseconds, in whole milliseconds: `<1 ms`, `4 ms`, `1,204 ms`. */
export function fmtMicros(us: number): string {
  if (us < 1000) return '<1 ms'
  return `${nf.format(Math.round(us / 1000))} ms`
}

const nf = new Intl.NumberFormat('en-IN')

/** Indian digit grouping for counts (1234567 → 12,34,567; addendum F.5). */
export function fmtInt(n: number | null | undefined): string {
  return n === null || n === undefined ? '—' : nf.format(n)
}

const DAY_RE = /^(\d{4})-(\d{2})-(\d{2})$/

/** The weekday and parts of a calendar day written "2026-12-14" (no time zone: it is already an IST day). */
function dayParts(day: string | null | undefined) {
  const m = day ? DAY_RE.exec(day) : null
  if (!m) return null
  const [y, mo, d] = [Number(m[1]), Number(m[2]) - 1, Number(m[3])]
  return { y, mo, d, wd: new Date(Date.UTC(y, mo, d)).getUTCDay() }
}

/** `Mon 14 Dec 2026` from the calendar day "2026-12-14" (expiries, holidays, list days). */
export function fmtDate(day: string | null | undefined): string {
  const x = dayParts(day)
  return x ? `${DAYS[x.wd]} ${x.d} ${MONTHS[x.mo]} ${x.y}` : '—'
}

/** `Tue 15 Dec` from "2026-12-15": a day within the coming weeks, in a table. */
export function fmtShortDate(day: string | null | undefined): string {
  const x = dayParts(day)
  return x ? `${DAYS[x.wd]} ${x.d} ${MONTHS[x.mo]}` : '—'
}

/** `29 Sep 2027` from "2027-09-29" (an end date). */
export function fmtLongDate(day: string | null | undefined): string {
  const x = dayParts(day)
  return x ? `${x.d} ${MONTHS[x.mo]} ${x.y}` : '—'
}

/** Indian grouping of the whole part of a decimal written as text: "2423865" → "24,23,865". */
function groupIndian(whole: string): string {
  if (whole.length <= 3) return whole
  const last3 = whole.slice(-3)
  const rest = whole.slice(0, -3).replace(/\B(?=(\d{2})+(?!\d))/g, ',')
  return `${rest},${last3}`
}

/**
 * A price from the engine's decimal text, with Indian grouping and two decimals: "24238.65" → "24,238.65",
 * "1412.3" → "1,412.30" (addendum F.5). Worked on the text, never through a binary float (standard 5.14); digits
 * past the second decimal are cut, not rounded (prices tick at 0.05, so the engine never sends more).
 */
export function fmtPrice(value: string | null | undefined): string {
  if (value === null || value === undefined || !/^-?\d+(\.\d+)?$/.test(value)) return '—'
  const negative = value.startsWith('-')
  const [whole = '0', fraction = ''] = (negative ? value.slice(1) : value).split('.')
  const two = (fraction + '00').slice(0, 2)
  return `${negative ? '−' : ''}${groupIndian(whole)}.${two}`
}

/** A decimal without trailing zeros, grouped: "50.00" → "50", "2.50" → "2.5", "0.05" → "0.05". */
export function fmtDecimal(value: string | null | undefined): string {
  if (value === null || value === undefined || !/^-?\d+(\.\d+)?$/.test(value)) return '—'
  const negative = value.startsWith('-')
  const [whole = '0', fraction = ''] = (negative ? value.slice(1) : value).split('.')
  const kept = fraction.replace(/0+$/, '')
  return `${negative ? '−' : ''}${groupIndian(whole)}${kept ? `.${kept}` : ''}`
}

/** A strike as traders write it, without grouping or trailing zeros: "24250.00" → "24250", "1262.50" → "1262.5". */
export function fmtStrike(value: string | null | undefined): string {
  if (value === null || value === undefined || !/^\d+(\.\d+)?$/.test(value)) return '—'
  const [whole = '0', fraction = ''] = value.split('.')
  const kept = fraction.replace(/0+$/, '')
  return kept ? `${whole}.${kept}` : whole
}

/** A file size: `3.1 MB`, `820 KB`, `512 B`. */
export function fmtBytes(bytes: number): string {
  if (bytes >= 1_000_000) return `${(bytes / 1_000_000).toFixed(1)} MB`
  if (bytes >= 1_000) return `${Math.round(bytes / 1_000)} KB`
  return `${bytes} B`
}
