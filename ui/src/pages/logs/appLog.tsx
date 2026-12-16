// The App log tab (brief ALG-8c D1, D3; approved preview docs/design/screens/logs-and-alerts, App log): one IST day's
// file, newest first, 100 lines a page with Older; a level filter and a search over the whole line. Each line: its time
// to the millisecond, its level in a word and colour, its message, and under it the event name, the ids it carries and
// its other fields on one line; an opened line shows every field as written, with Copy line and the decision's whole
// chain. It reads the files, so it keeps working while the database is not reachable. The Live log drawer
// (shell/LiveLog.tsx) draws its lines with the same row.
import { useState } from 'react'
import { CheckIcon, ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon, CopyIcon, ListFilterIcon, ListTreeIcon, OctagonXIcon, SearchIcon, TriangleAlertIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select'
import { DayPicker } from '@/components/app/records'
import { ErrorState } from '@/components/app/states'
import { copyText } from '@/lib/clipboard'
import type { LevelFilter, LogLine, LogPage, RunName } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtBytes, fmtClockMs } from '@/lib/format'
import { cn } from '@/lib/utils'
import { LEVEL_FILTERS, lineLevel, logPagerWords, otherFields, warningsNote } from './logWords'

/** A line's level: a word, with an icon for a warning or an error (never the colour alone). */
export function LineLevel({ line }: { line: Pick<LogLine, 'level' | 'unreadable'> }) {
  const { word, tone } = lineLevel(line)
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1 font-medium whitespace-nowrap',
        tone === 'bad' ? 'text-destructive' : tone === 'warn' ? 'text-warning' : tone === 'info' ? 'text-muted-foreground' : 'text-muted-foreground/80',
      )}
    >
      {tone === 'bad' && <OctagonXIcon aria-hidden="true" className="size-3.5" />}
      {tone === 'warn' && <TriangleAlertIcon aria-hidden="true" className="size-3.5" />}
      {word}
    </span>
  )
}

/** The level filter, as the App log and the Live log share it. */
export function LevelSelect({ value, onChange, className }: { value: LevelFilter; onChange: (level: LevelFilter) => void; className?: string }) {
  return (
    <span className={cn('inline-flex items-center gap-1.5', className)}>
      <ListFilterIcon aria-hidden="true" className="size-3.5 text-muted-foreground" />
      <NativeSelect aria-label="Level" value={value} onChange={(e) => onChange(e.target.value as LevelFilter)}>
        {LEVEL_FILTERS.map((f) => (
          <NativeSelectOption key={f.value} value={f.value}>
            {f.label}
          </NativeSelectOption>
        ))}
      </NativeSelect>
    </span>
  )
}

/** The search over the whole line. */
export function LineSearch({ value, onChange, placeholder, className }: { value: string; onChange: (text: string) => void; placeholder: string; className?: string }) {
  return (
    <InputGroup className={cn('h-7.5', className)}>
      <InputGroupAddon>
        <SearchIcon />
      </InputGroupAddon>
      <InputGroupInput aria-label="Search the lines" placeholder={placeholder} value={value} className={cn(value && 'font-mono')} onChange={(e) => onChange(e.target.value)} />
    </InputGroup>
  )
}

/** The ids a line carries and its other fields, on one line: "decision.recorded · D-5252 · NIFTY ADC TF #1 · action no_action". */
export function LineIds({ line, runLabel, onChain }: { line: LogLine; runLabel: string | null; onChain: (id: number) => void }) {
  const others = otherFields(line)
  return (
    <>
      {line.event && <span className="font-mono text-[10.5px]">{line.event}</span>}
      {line.decision_id !== null && (
        <>
          {line.event && ' · '}
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation()
              onChain(line.decision_id!)
            }}
            title={`Open the whole chain of ${decisionRef(line.decision_id)}`}
            className="rounded-sm font-mono text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring/30"
          >
            {decisionRef(line.decision_id)}
          </button>
        </>
      )}
      {runLabel && ` · ${runLabel}`}
      {others && <span className="font-mono text-[10.5px]"> · {others}</span>}
    </>
  )
}

/** An opened line: every field as written (times in the file are UTC), Copy line and the whole chain. */
function OpenedLine({ line, onChain }: { line: LogLine; onChain: (id: number) => void }) {
  const [copied, setCopied] = useState(false)
  return (
    <div className="mt-2 flex flex-col gap-2">
      {line.unreadable ? (
        <pre className="overflow-x-auto rounded-lg bg-foreground/5 px-2.5 py-2 font-mono text-[11px] whitespace-pre-wrap">{line.text}</pre>
      ) : (
        <dl className="grid grid-cols-[minmax(5.5rem,auto)_minmax(0,1fr)] gap-x-3 gap-y-px rounded-lg bg-foreground/5 px-2.5 py-2 font-mono text-[11px] leading-relaxed lg:grid-cols-[minmax(5.5rem,auto)_minmax(0,1fr)_minmax(5.5rem,auto)_minmax(0,1fr)]">
          {line.fields.map((field) => (
            <div key={field.name} className="contents">
              <dt className="text-muted-foreground">{field.name}</dt>
              <dd className="m-0 [overflow-wrap:anywhere]">{field.value}</dd>
            </div>
          ))}
        </dl>
      )}
      <div className="flex gap-1.5">
        <Button
          size="sm"
          variant="outline"
          onClick={() => {
            if (copyText(line.text)) {
              setCopied(true)
              setTimeout(() => setCopied(false), 2000)
            }
          }}
        >
          {copied ? <CheckIcon data-icon="inline-start" /> : <CopyIcon data-icon="inline-start" />}
          {copied ? 'Copied' : 'Copy line'}
        </Button>
        {line.decision_id !== null && (
          <Button size="sm" variant="outline" onClick={() => onChain(line.decision_id!)}>
            <ListTreeIcon data-icon="inline-start" />
            Whole chain of {decisionRef(line.decision_id)}
          </Button>
        )}
      </div>
    </div>
  )
}

/** The message a line shows: its own, or what a cut line is. */
export const lineMessage = (line: LogLine) => (line.unreadable ? 'A line cut short: the app stopped while writing it' : (line.message ?? line.event ?? 'A line with no message'))

/** One line of the App log; a click opens it. */
export function LogLineRow({ line, runLabel, open, fresh, onToggle, onChain }: { line: LogLine; runLabel: string | null; open: boolean; fresh?: boolean; onToggle: () => void; onChain: (id: number) => void }) {
  return (
    <li className={cn('border-t', open && 'bg-primary/6', fresh && 'bg-success/7')}>
      <div className="grid grid-cols-[6rem_4.875rem_minmax(0,1fr)_1rem] items-start gap-2.5 px-4 py-1.5">
        <span className="font-mono">{fmtClockMs(line.at)}</span>
        <LineLevel line={line} />
        <div className="min-w-0">
          <button type="button" aria-expanded={open} onClick={onToggle} className="w-full rounded-sm text-left leading-snug outline-none focus-visible:ring-2 focus-visible:ring-ring/30">
            {lineMessage(line)}
          </button>
          <div className="mt-px truncate text-[11px] text-muted-foreground">
            <LineIds line={line} runLabel={runLabel} onChain={onChain} />
          </div>
          {open && <OpenedLine line={line} onChain={onChain} />}
        </div>
        <button type="button" aria-label={open ? 'Close the line' : 'Open the line'} onClick={onToggle} className="mt-0.5 rounded-sm text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring/30">
          {open ? <ChevronDownIcon className="size-3.5" /> : <ChevronRightIcon className="size-3.5" />}
        </button>
      </div>
    </li>
  )
}

/** A run's name for a line's run id, when the run is known. */
export const runLabelOf = (runs: RunName[]) => {
  const labels = new Map(runs.map((run) => [run.run_id, run.label]))
  return (line: LogLine) => (line.run_id ? (labels.get(line.run_id) ?? null) : null)
}

export type AppLogTabProps = {
  page?: LogPage
  error: unknown
  day: string | null
  today: string
  level: LevelFilter
  search: string
  /** the page shown, from 0 (newest) */
  pageIndex: number
  runs: RunName[]
  onDay: (day: string) => void
  onLevel: (level: LevelFilter) => void
  onSearch: (text: string) => void
  onNewer: () => void
  onOlder: (before: number) => void
  onChain: (decisionId: number) => void
  onRetry: () => void
}

export function AppLogTab(props: AppLogTabProps) {
  const { page, error, today, level, search, pageIndex, runs } = props
  const [opened, setOpened] = useState<number | null>(null)
  const label = runLabelOf(runs)
  const day = page?.day ?? props.day ?? today
  const days = page?.days.length ? page.days : [day]
  const first = pageIndex * 100 + 1
  const matched = pageIndex === 0 && page?.whole ? page.whole.matched : null
  return (
    <div className="flex flex-col">
      <div className="flex flex-wrap items-center gap-2 px-4 pb-2.5">
        <DayPicker days={days} value={day} today={today} onChange={props.onDay} />
        <LevelSelect value={level} onChange={props.onLevel} />
        <LineSearch value={search} onChange={props.onSearch} placeholder="Search the lines: a decision number, trace id, event" className="w-[21rem]" />
        {page?.file && (
          <span className="ml-auto text-muted-foreground">
            <span className="font-mono">{page.file}</span> · {fmtBytes(page.size)} · newest first
          </span>
        )}
      </div>
      {!page && !error && (
        <div className="flex flex-col gap-3 border-t px-4 py-3" aria-busy="true" aria-label="Loading">
          {[96, 88, 92, 60, 94, 86].map((w) => (
            <span key={w} className="h-2.5 rounded-full bg-muted" style={{ width: `${w}%` }} />
          ))}
        </div>
      )}
      {!page && error !== null && error !== undefined && <ErrorState error={error} what="Could not read the app log" onRetry={props.onRetry} className="mx-4 mb-4 w-auto" />}
      {page && !page.file && <p className="border-t px-4 py-6 text-center text-muted-foreground">No log file for this day: the app was not running.</p>}
      {page?.file && (
        <>
          <div className="grid grid-cols-[6rem_4.875rem_minmax(0,1fr)_1rem] gap-2.5 border-t px-4 py-1.5 text-[11px] text-muted-foreground">
            <span>Time</span>
            <span>Level</span>
            <span>Message, event name and the ids it carries</span>
            <span />
          </div>
          {page.lines.length === 0 ? (
            <p className="border-t px-4 py-6 text-center text-muted-foreground">{search.trim() ? `No line with ${search.trim()}.` : 'No lines at this level.'}</p>
          ) : (
            <ul aria-label="App log lines">
              {page.lines.map((line) => (
                <LogLineRow
                  key={line.offset}
                  line={line}
                  runLabel={label(line)}
                  open={opened === line.offset}
                  onToggle={() => setOpened(opened === line.offset ? null : line.offset)}
                  onChain={props.onChain}
                />
              ))}
            </ul>
          )}
          {level === 'warnings_and_errors' && page.whole && pageIndex === 0 && !search.trim() && (
            <p className="border-t px-4 py-2.5 text-[11.5px] text-muted-foreground">{warningsNote(page.whole.warnings, page.whole.errors, day === today)}</p>
          )}
          <div className="flex items-center justify-end gap-2 border-t px-4 py-2 text-[11px] text-muted-foreground">
            <span>{logPagerWords(first, page.lines.length, matched, search, page.older !== null)}</span>
            <Button variant="ghost" size="icon-xs" aria-label="Newer lines" disabled={pageIndex === 0} onClick={props.onNewer}>
              <ChevronLeftIcon />
            </Button>
            <Button variant="ghost" size="icon-xs" aria-label="Older lines" disabled={page.older === null} onClick={() => page.older !== null && props.onOlder(page.older)}>
              <ChevronRightIcon />
            </Button>
          </div>
        </>
      )}
    </div>
  )
}
