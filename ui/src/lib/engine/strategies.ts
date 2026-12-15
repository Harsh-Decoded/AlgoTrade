// The Strategies screen's data (brief ALG-7 part 7a): one view of every strategy with its alert rows, script copies
// and history, read once the engine runs. It is read again when a strategy changes (the engine's "strategies" event),
// shortly after messages arrive (their rows' last message and counts), every 15 s while the page is open (the on-time
// lights follow the clock) and after a missed event.
import { useQuery, type QueryClient } from '@tanstack/react-query'
import { engine } from './api'
import { useAppState } from './app'

export const STRATEGIES_KEY = ['engine', 'strategies'] as const

/** While the page is open: the rows' on-time lights turn amber as time passes without messages (rule D4). */
const REFRESH_MS = 15_000
/** Messages come in bursts at each candle's end: one read after the burst, not one per message. */
const AFTER_MESSAGES_MS = 400

export function useStrategies() {
  const running = useAppState()?.state === 'running'
  return useQuery({
    queryKey: STRATEGIES_KEY,
    queryFn: () => engine.strategies(),
    enabled: running,
    staleTime: Infinity,
    refetchInterval: REFRESH_MS,
    retry: false,
  })
}

/** After a change to a strategy, its rows or copies, and after a missed event: read again. */
export function reloadStrategies(qc: QueryClient) {
  void qc.invalidateQueries({ queryKey: STRATEGIES_KEY })
}

let pending: ReturnType<typeof setTimeout> | null = null

/** A message arrived: read again once the burst it belongs to is over. Nothing is read while the page is closed. */
export function strategiesAfterMessage(qc: QueryClient) {
  if (pending !== null) return
  pending = setTimeout(() => {
    pending = null
    reloadStrategies(qc)
  }, AFTER_MESSAGES_MS)
}
