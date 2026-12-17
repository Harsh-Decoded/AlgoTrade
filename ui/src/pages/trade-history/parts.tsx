// What Trade history's two tabs share (brief ALG-8b E5, E7; part 9b E3): the date range, by default from the earlier
// of the client account's paper period in use and its first live day, and a decision number that opens its whole chain
// on Logs and alerts (brief ALG-8c C4).
import { Button } from '@/components/ui/button'
import { DayPicker } from '@/components/app/records'

/** The dates the tabs show and how to change them. */
export type Range = {
  from: string
  to: string
  days: string[]
  today: string
  /** the range is the default one, to today: the total lines tie to the paper ledger and the live fills (rule E2; 9b E2) */
  isDefault: boolean
  /** where the default range starts (9b E3): the paper period's first day, or the first live day when that is earlier */
  start: 'period' | 'live'
  onFrom: (day: string) => void
  onTo: (day: string) => void
  onDefault: () => void
}

/** The default range's start in words: "the paper period’s first day", "the first live day". */
export const startWords = (start: Range['start']) => (start === 'period' ? 'the paper period’s first day' : 'the first live day')

/** From and To, then where the default range starts or the way back to it. */
export function RangePickers({ range }: { range: Range }) {
  return (
    <>
      <DayPicker label="From" days={range.days} value={range.from} today={range.today} onChange={range.onFrom} />
      <DayPicker label="To" days={range.days} value={range.to} today={range.today} onChange={range.onTo} />
      {range.isDefault ? (
        <span className="text-[11px] text-muted-foreground">from {startWords(range.start)}</span>
      ) : (
        <Button variant="ghost" size="sm" onClick={range.onDefault}>
          {range.start === 'period' ? 'This paper period' : 'Since going live'}
        </Button>
      )}
    </>
  )
}

/** A decision number on Trade history: opens its whole chain on Logs and alerts (brief ALG-8c C4). */
export type OpenDecision = (decisionId: number) => void
