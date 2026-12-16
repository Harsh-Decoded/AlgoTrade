// What Trade history's two tabs share (brief ALG-8b E5, E7): the date range, by default the client account's paper
// period in use, and a decision number that opens Orders with only that decision's orders (rule A6).
import { Button } from '@/components/ui/button'
import { DayPicker } from '@/components/app/records'

/** The dates the tabs show and how to change them. */
export type Range = {
  from: string
  to: string
  days: string[]
  today: string
  /** the range is the paper period in use: the total line ties to the paper ledger (rule E2) */
  isPeriod: boolean
  onFrom: (day: string) => void
  onTo: (day: string) => void
  onPeriod: () => void
}

/** From and To, then "this paper period" or the way back to it. */
export function RangePickers({ range }: { range: Range }) {
  return (
    <>
      <DayPicker label="From" days={range.days} value={range.from} today={range.today} onChange={range.onFrom} />
      <DayPicker label="To" days={range.days} value={range.to} today={range.today} onChange={range.onTo} />
      {range.isPeriod ? (
        <span className="text-[11px] text-muted-foreground">this paper period</span>
      ) : (
        <Button variant="ghost" size="sm" onClick={range.onPeriod}>
          This paper period
        </Button>
      )}
    </>
  )
}

/** A decision number on Trade history: opens Orders with only that decision's orders on its day. */
export type OpenDecision = (decisionId: number, at: string, runId: string) => void
