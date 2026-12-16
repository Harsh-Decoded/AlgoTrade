// Strategy runs' data (brief ALG-8 part 8a): every run's card, the paper ledgers, the day's schedule and the Stop new
// orders switch, read once the engine runs and then kept current by the engine's "runs" event, which carries all of it
// with every change. The picked run's event log and an account's simulated fills are read again shortly after a
// change (once per burst, and only while a page shows them).
import { useQuery, type QueryClient } from '@tanstack/react-query'
import { toMs } from '../format'
import { engine } from './api'
import { useAppState } from './app'
import type { RunsPublished } from './types'

export const RUNS_KEY = ['engine', 'runs'] as const
export const RUN_DETAIL_KEY = ['engine', 'run-detail'] as const
export const PAPER_FILLS_KEY = ['engine', 'paper-fills'] as const

/** Changes come in bursts (a message reaches several runs, each order fills): one read after the burst. */
const AFTER_CHANGE_MS = 300

const useRunning = () => useAppState()?.state === 'running'

/** Everything about the runs (or a part of it); undefined until it has loaded. */
export function useRuns<T = RunsPublished>(select?: (p: RunsPublished) => T) {
  return useQuery({
    queryKey: RUNS_KEY,
    queryFn: async ({ client }) => newerRuns(client.getQueryData<RunsPublished>(RUNS_KEY), await engine.runs()),
    enabled: useRunning(),
    staleTime: Infinity,
    retry: false,
    select,
  })
}

/** One run with its event log, while a page shows it (the card itself comes with every change, in useRuns). */
export function useRunDetail(runId: string | null) {
  return useQuery({
    queryKey: [...RUN_DETAIL_KEY, runId],
    queryFn: () => engine.runDetail(runId!),
    enabled: useRunning() && runId !== null,
    staleTime: Infinity,
    retry: false,
  })
}

/** An account's simulated fills of its paper period in use, newest first. */
export function usePaperFills(accountId: string | null) {
  return useQuery({
    queryKey: [...PAPER_FILLS_KEY, accountId],
    queryFn: () => engine.paperFills(accountId!),
    enabled: useRunning() && accountId !== null,
    staleTime: Infinity,
    retry: false,
  })
}

/** The newer of what is on screen and what just arrived: the one worked out later wins. */
export function newerRuns(shown: RunsPublished | undefined, arrived: RunsPublished): RunsPublished {
  if (!shown || shown.at === null) return arrived
  if (arrived.at === null) return shown
  return toMs(shown.at) > toMs(arrived.at) ? shown : arrived
}

let pending: ReturnType<typeof setTimeout> | null = null

/** What the engine published: shown when newer; the event log and the fills are read again after the burst. */
export function acceptRuns(qc: QueryClient, published: RunsPublished) {
  const shown = qc.getQueryData<RunsPublished>(RUNS_KEY)
  if (newerRuns(shown, published) === shown) return
  qc.setQueryData(RUNS_KEY, published)
  if (pending !== null) return
  pending = setTimeout(() => {
    pending = null
    void qc.invalidateQueries({ queryKey: RUN_DETAIL_KEY })
    void qc.invalidateQueries({ queryKey: PAPER_FILLS_KEY })
  }, AFTER_CHANGE_MS)
}

/** After a missed event or the database's return: everything about the runs is read again. */
export function reloadRuns(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: RUNS_KEY })
  void qc.invalidateQueries({ queryKey: RUN_DETAIL_KEY })
  void qc.invalidateQueries({ queryKey: PAPER_FILLS_KEY })
}
