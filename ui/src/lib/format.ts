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

/** `14:32`: a column whose head already says IST, to the minute (candle times). */
export function fmtHm(v: Instant): string {
  const x = parts(v)
  return x ? `${p2(x.h)}:${p2(x.mi)}` : '—'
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
