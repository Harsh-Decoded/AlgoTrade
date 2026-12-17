// The Live log (brief ALG-8c D2, PICK 69; approved preview docs/design/screens/logs-and-alerts, "Live log"): the
// "Live log" button at the left of the status bar opens a drawer over any screen with the app log's newest lines as
// they are written, read every second, new ones tinted for a moment. It has the App log's level filter and search;
// "Open App log" goes to the tab, and Esc or the button closes it. It reads the files, so it keeps working while the
// database is not reachable.
import { useEffect, useState } from 'react'
import { ArrowUpRightIcon, ChevronDownIcon, ChevronUpIcon, SquareTerminalIcon, XIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { ErrorState } from '@/components/app/states'
import { useDebounced } from '@/hooks/use-debounced'
import { useLatest } from '@/hooks/use-latest'
import { useNow } from '@/hooks/use-now'
import { engine } from '@/lib/engine/api'
import { useRuns } from '@/lib/engine/runs'
import type { LevelFilter, LogLine, RunName } from '@/lib/engine/types'
import { fmtClockMs } from '@/lib/format'
import { shell } from '@/lib/shellState'
import { useSidebarMode } from '@/lib/prefs'
import { cn } from '@/lib/utils'
import { workspace } from '@/workspace/controller'
import { LevelSelect, LineIds, LineLevel, LineSearch, lineMessage, runLabelOf } from '@/pages/logs/appLog'
import { chainHref } from '@/components/app/chainLink'

/** How often the drawer looks at the file. */
const LOOK_MS = 1000
/** How long a new line stays tinted. */
const FRESH_MS = 2000
/** The lines the drawer keeps, newest first. */
const KEEP_LINES = 300
const SEARCH_PAUSE_MS = 300

export type LiveRow = { key: string; line: LogLine; came: number }

/** The drawer's lines after a look: the new ones first, none twice, at most `KEEP_LINES`; a new file starts afresh. */
export function mergeLive(old: LiveRow[], fresh: LiveRow[], restart: boolean): LiveRow[] {
  if (restart) return fresh.slice(0, KEEP_LINES)
  const known = new Set(old.map((row) => row.key))
  return [...fresh.filter((row) => !known.has(row.key)), ...old].slice(0, KEEP_LINES)
}

/** The newest lines as they are written, while the drawer is open; a filter change starts again. */
function useLiveLines(level: LevelFilter, search: string) {
  const [rows, setRows] = useState<LiveRow[]>([])
  const [error, setError] = useState<unknown>(null)
  useEffect(() => {
    let stopped = false
    let busy = false
    let first = true
    let day: string | null = null
    let after: number | undefined
    const look = async () => {
      if (busy) return
      busy = true
      try {
        const page = await engine.liveLog({ ...(day ? { day } : {}), ...(after !== undefined ? { after } : {}), level, ...(search ? { search } : {}) })
        if (stopped) return
        const restart = first || page.day !== day
        const came = first ? 0 : Date.now()
        const fresh = page.lines.map((line) => ({ key: `${page.day ?? ''}:${line.offset}`, line, came }))
        day = page.day
        after = page.cursor
        first = false
        setRows((old) => mergeLive(old, fresh, restart))
        setError(null)
      } catch (e) {
        if (!stopped) setError(e)
      } finally {
        busy = false
      }
    }
    void look()
    const id = setInterval(() => void look(), LOOK_MS)
    return () => {
      stopped = true
      clearInterval(id)
    }
  }, [level, search])
  return { rows, error }
}

/** One line on one row: time, level, message, event name and the ids it carries. */
function LiveLine({ row, runLabel, now, onChain }: { row: LiveRow; runLabel: string | null; now: number; onChain: (id: number) => void }) {
  const { line } = row
  return (
    <li className={cn('grid grid-cols-[6rem_4.375rem_minmax(0,1fr)] items-baseline gap-2.5 border-t px-4 py-1 first:border-t-0', row.came > 0 && now - row.came < FRESH_MS && 'bg-success/7')}>
      <span className="font-mono">{fmtClockMs(line.at)}</span>
      <LineLevel line={line} />
      <div className="flex min-w-0 items-baseline gap-2.5 overflow-hidden whitespace-nowrap">
        <span>{lineMessage(line)}</span>
        <span className="truncate text-[11px] text-muted-foreground">
          <LineIds line={line} runLabel={runLabel} onChain={onChain} />
        </span>
      </div>
    </li>
  )
}

export type LiveLogDrawerProps = {
  rows: LiveRow[]
  error: unknown
  level: LevelFilter
  search: string
  runs: RunName[]
  /** the drawer's left edge follows the page panel's */
  besideList: boolean
  now: number
  onLevel: (level: LevelFilter) => void
  onSearch: (text: string) => void
  onAppLog: () => void
  onChain: (decisionId: number) => void
  onClose: () => void
}

/** The drawer as drawn, from plain values (tests). */
export function LiveLogDrawer({ rows, error, level, search, runs, besideList, now, onLevel, onSearch, onAppLog, onChain, onClose }: LiveLogDrawerProps) {
  const label = runLabelOf(runs)
  return (
    <section
      aria-label="Live log"
      className={cn(
        'absolute bottom-(--status-height) z-25 flex h-80 flex-col rounded-t-xl bg-card text-xs shadow-xl ring-1 ring-foreground/10',
        besideList ? 'right-2 left-0' : 'right-2 left-2',
      )}
    >
      <div className="flex flex-wrap items-center gap-2 border-b py-2 pr-3 pl-4">
        <SquareTerminalIcon aria-hidden="true" className="size-3.5" />
        <b className="font-semibold">Live log</b>
        <span className="inline-flex items-center gap-1.5 text-[11px] text-success">
          <i className="size-[7px] rounded-full bg-success" aria-hidden="true" />
          updating every second
        </span>
        <span className="text-muted-foreground">the app log’s newest lines as they are written</span>
        <span className="flex-1" />
        <LevelSelect value={level} onChange={onLevel} />
        <LineSearch value={search} onChange={onSearch} placeholder="Search the lines" className="w-48" />
        <Button size="sm" variant="outline" onClick={onAppLog}>
          <ArrowUpRightIcon data-icon="inline-start" />
          Open App log
        </Button>
        <Button variant="ghost" size="icon-xs" aria-label="Close the Live log (Esc)" title="Close (Esc)" onClick={onClose}>
          <XIcon />
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {error !== null && error !== undefined && rows.length === 0 ? (
          <ErrorState error={error} what="Could not read the app log" className="m-3 w-auto" />
        ) : rows.length === 0 ? (
          <p className="px-4 py-6 text-center text-muted-foreground">{search.trim() ? `No new line with ${search.trim()} yet.` : 'No lines yet: they show here as the app writes them.'}</p>
        ) : (
          <ul aria-label="The newest lines" aria-live="off">
            {rows.map((row) => (
              <LiveLine key={row.key} row={row} runLabel={label(row.line)} now={now} onChain={onChain} />
            ))}
          </ul>
        )}
      </div>
    </section>
  )
}

/** The drawer with its lines: it reads the file only while it is shown. */
export function LiveLog({ onClose }: { onClose: () => void }) {
  const [level, setLevel] = useState<LevelFilter>('info_and_up')
  const [typed, setTyped] = useState('')
  const search = useDebounced(typed.trim(), SEARCH_PAUSE_MS)
  const { rows, error } = useLiveLines(level, search)
  const runs = useRuns((p) => p.runs).data ?? []
  const { shown } = useSidebarMode()
  const now = useNow(FRESH_MS / 2)
  const closeRef = useLatest(onClose)
  // Esc closes the drawer, unless a dialog or a search is open over it (it closes those first).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || shell.get().overlay !== null) return
      closeRef.current()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [closeRef])
  const names: RunName[] = runs.map((run) => ({ run_id: run.run_id, run_number: run.run_number, label: run.label, instrument: run.instrument, stopped: run.status === 'stopped', mode: run.mode }))
  return (
    <LiveLogDrawer
      rows={rows}
      error={error}
      level={level}
      search={typed}
      runs={names}
      besideList={shown}
      now={now}
      onLevel={setLevel}
      onSearch={setTyped}
      onAppLog={() => {
        onClose()
        workspace.openLink('/logs?tab=app')
      }}
      onChain={(decisionId) => workspace.openLink(chainHref(decisionId))}
      onClose={onClose}
    />
  )
}

/** The status bar's button that opens and closes the drawer. */
export function LiveLogButton({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  return (
    <Button
      variant="ghost"
      size="xs"
      aria-expanded={open}
      title="Live log: the app log’s newest lines as they are written"
      onClick={onToggle}
      className={cn('gap-1 px-1.5 font-normal text-sidebar-foreground', open && 'bg-muted')}
    >
      <SquareTerminalIcon aria-hidden="true" />
      Live log
      {open ? <ChevronDownIcon aria-hidden="true" /> : <ChevronUpIcon aria-hidden="true" />}
    </Button>
  )
}
