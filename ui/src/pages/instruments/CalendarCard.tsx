// The Instruments page's lower cards (approved Instruments preview): the trading calendar (rules C1-C5: today, the
// next trading day, the next holiday, special sessions, each year's file and a missing year) and the changes between
// the last list and today's (rule L5).
import { useState } from 'react'
import { CircleXIcon, PinIcon, TriangleAlertIcon } from 'lucide-react'
import { AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { KeyValues, type KeyValue } from '@/components/app/data'
import { DangerAlert, WarningAlert } from '@/components/app/surfaces'
import { changeWhat } from '@/components/app/marketWords'
import type { CalendarView, ChangeRow, HolidayView, InstrumentsView } from '@/lib/engine/types'
import { fmtDate, fmtDecimal, fmtInt, fmtLongDate, fmtShortDate, fmtTime } from '@/lib/format'
import { cn } from '@/lib/utils'

/** Holidays listed before "Show all". */
const NEXT_HOLIDAYS = 3

const yearOf = (day: string) => Number(day.slice(0, 4))

/** "NIFTY", "NIFTY and SENSEX", "NIFTY, SENSEX and BANKEX". */
function names(list: string[]): string {
  return list.length <= 1 ? (list[0] ?? '') : `${list.slice(0, -1).join(', ')} and ${list[list.length - 1]}`
}

/** "Mon 14 Dec 2026, trading day" (rule C2). */
export function todayWords(c: CalendarView): string {
  switch (c.today_kind) {
    case 'trading':
      return `${fmtDate(c.today)}, trading day`
    case 'weekend':
      return `${fmtDate(c.today)}, weekend`
    case 'holiday':
      return `${fmtDate(c.today)}, holiday${c.today_holiday ? ` (${c.today_holiday})` : ''}`
    case 'unknown':
      return `${fmtDate(c.today)}, not in the calendar`
  }
}

/** The note after the next trading day when picked instruments expire on it (rule E2). */
export function nextDayNote(c: CalendarView): string | null {
  const list = c.expiring_next_trading_day
  if (list.length === 0) return null
  return list.length === 1
    ? `(${list[0]} expiry: today is the trading day before it)`
    : `(${names(list)} expiries: today is the trading day before them)`
}

/** The warnings on top of the card: a missing year's file, or today missing from the calendar (rule C4). */
function Warnings({ c }: { c: CalendarView }) {
  const unknownToday = c.warnings.some((w) => w.kind === 'day_unknown')
  return (
    <>
      {unknownToday && (
        <DangerAlert className="mx-4 w-auto">
          <CircleXIcon />
          <AlertDescription>
            <b className="font-medium">Today is not in the calendar.</b> The {yearOf(c.today)} holiday file is missing, so nothing new opens until it is added.
          </AlertDescription>
        </DangerAlert>
      )}
      {c.warnings.map((w) =>
        w.kind === 'year_missing' && w.year > yearOf(c.today) ? (
          <WarningAlert key={w.year} className="mx-4 w-auto">
            <TriangleAlertIcon />
            <AlertDescription>
              <b className="font-medium">The {w.year} holiday list is not in the calendar yet.</b> Its file must be added before 1 Jan {w.year}; until then {w.year}{' '}
              days count as unknown and nothing new opens on them.
            </AlertDescription>
          </WarningAlert>
        ) : null,
      )}
    </>
  )
}

/** A year's file: its holidays, where they come from (the sources on hover) and its approval (rule C1). */
function YearFile({ y }: { y: CalendarView['years'][number] }) {
  const notices = y.sources.length === 1 ? '1 exchange notice' : `${y.sources.length} exchange notices`
  return (
    <span title={y.sources.join('\n')}>
      {y.holidays.length} holidays · {notices}, approved {fmtLongDate(y.approved_on)} (decision {y.decision})
    </span>
  )
}

function HolidayLine({ h, last, past }: { h: HolidayView; last: boolean; past: boolean }) {
  return (
    <li className={cn('grid grid-cols-[96px_minmax(0,1fr)] gap-2.5', past && 'text-muted-foreground')}>
      <span className="font-mono">{fmtShortDate(h.date)}</span>
      <span>
        {h.name}
        {last && <span className="text-muted-foreground"> (the last {yearOf(h.date)} holiday)</span>}
      </span>
    </li>
  )
}

export function CalendarCard({ calendar: c }: { calendar: CalendarView }) {
  const [showAll, setShowAll] = useState(false)
  const all = c.years.flatMap((y) => y.holidays)
  const lastOfYear = new Set(c.years.map((y) => y.holidays[y.holidays.length - 1]?.date))
  const coming = all.filter((h) => h.date >= c.today)
  const shown = showAll ? all : coming.slice(0, NEXT_HOLIDAYS)
  const note = nextDayNote(c)
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-sm">Trading calendar</CardTitle>
        <CardDescription>NSE and BSE F&amp;O, 09:15 to 15:45 IST; contracts expiring that day until 15:30. Weekends and the listed holidays are closed.</CardDescription>
      </CardHeader>
      <Warnings c={c} />
      <KeyValues
        rows={[
          { name: 'Today', value: todayWords(c) },
          {
            name: 'Next trading day',
            value: (
              <>
                {fmtDate(c.next_trading_day)}
                {note && <span className="text-muted-foreground">{note}</span>}
              </>
            ),
          },
          { name: 'Next holiday', value: c.next_holiday ? `${fmtDate(c.next_holiday.date)}, ${c.next_holiday.name}` : 'none in the calendar' },
          {
            name: 'Special sessions',
            value: (
              <>
                treated as closed <span className="text-muted-foreground">(your answer to Q-11)</span>
              </>
            ),
          },
          ...c.years.map((y): KeyValue => ({ name: `${y.year} file`, value: <YearFile y={y} /> })),
        ]}
      />
      <ul aria-label="Holidays" className="flex flex-col gap-1 px-4 pb-3">
        {shown.length === 0 && <li className="text-muted-foreground">No more holidays in the calendar.</li>}
        {shown.map((h) => (
          <HolidayLine key={h.date} h={h} last={lastOfYear.has(h.date)} past={h.date < c.today} />
        ))}
        {all.length > shown.length || showAll ? (
          <li className="grid grid-cols-[96px_minmax(0,1fr)] gap-2.5">
            <Button variant="link" size="xs" className="h-auto justify-self-start px-0 text-xs/relaxed" onClick={() => setShowAll((v) => !v)}>
              {showAll ? 'Show the next ones' : `Show all ${all.length}`}
            </Button>
          </li>
        ) : null}
      </ul>
    </Card>
  )
}

/** A change's before or after value, in the table's number style; empty where the change has none. */
function value(row: ChangeRow, v: string | null): string {
  if (v === null) return ''
  return row.change === 'strike_gap' ? fmtDecimal(v) : fmtInt(Number(v))
}

/** Picked instruments' changes first, then the engine's order. */
export function orderedChanges(rows: ChangeRow[]): ChangeRow[] {
  return [...rows.filter((r) => r.picked), ...rows.filter((r) => !r.picked)]
}

export function ChangesCard({ view }: { view: InstrumentsView }) {
  const { previous_day, rows } = view.changes
  const description = !view.list
    ? 'Shown once today’s list is downloaded.'
    : previous_day
      ? `${fmtDate(previous_day)} to today’s list (${fmtTime(view.list.downloaded_at)} IST).`
      : 'Today’s list is the first one, so there is nothing to compare with.'
  return (
    <Card className="gap-3 pb-1">
      <CardHeader>
        <CardTitle className="text-sm">Changes since the last list</CardTitle>
        <CardDescription>{description}</CardDescription>
      </CardHeader>
      {view.list && previous_day && rows.length === 0 && <p className="px-4 pb-2.5 text-muted-foreground">No changes.</p>}
      {rows.length > 0 && (
        <>
          <CardContent className="max-h-[280px] overflow-auto px-0">
            <Table aria-label="Changes since the last list">
              <TableHeader className="sticky top-0 z-10 bg-card">
                <TableRow className="hover:bg-transparent">
                  <TableHead className="pl-4 text-muted-foreground">Instrument</TableHead>
                  <TableHead className="text-muted-foreground">What changed</TableHead>
                  <TableHead className="text-right text-muted-foreground">Before</TableHead>
                  <TableHead className="pr-4 text-right text-muted-foreground">Now</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {orderedChanges(rows).map((r, i) => (
                  <TableRow key={i} className={cn('h-7', r.picked && 'bg-primary/9 hover:bg-primary/12')}>
                    <TableCell className="py-0 pl-4">
                      <span className="flex items-center gap-1">
                        {r.name}
                        {r.picked && <PinIcon className="size-3 text-primary" aria-label="Picked" />}
                      </span>
                    </TableCell>
                    <TableCell className="py-0 whitespace-normal">{changeWhat(r)}</TableCell>
                    <TableCell className="py-0 text-right font-mono">{value(r, r.before)}</TableCell>
                    <TableCell className="py-0 pr-4 text-right font-mono">{value(r, r.after)}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
          <p className="px-4 pt-0.5 pb-2.5 text-muted-foreground">
            {rows.length === 1 ? '1 change' : `${fmtInt(rows.length)} changes`}
            {rows.some((r) => r.picked) ? '; picked instruments first.' : '.'}
          </p>
        </>
      )}
    </Card>
  )
}
