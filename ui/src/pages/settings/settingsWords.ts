// Words of Settings (brief ALG-8c F1 to F5; approved preview docs/design/screens/settings). Pure, unit-tested.
import { durationWords } from '@/components/app/strategyWords'
import { brand } from '@/lib/brand'
import type { StrategyView } from '@/lib/engine/types'
import { fmtTime } from '@/lib/format'

/** The missing-signal times new runs follow (rule F2): each strategy's own, set on Strategies. */
export function missingSignalWords(strategies: StrategyView[] | undefined): string {
  const head = 'Each strategy’s own times, on Strategies'
  const own = (strategies ?? [])
    .filter((s) => s.retired_at === null && !s.development)
    .map((s) => `${s.name}: alert after ${durationWords(s.alert_after_secs)}, square off after ${durationWords(s.square_off_after_secs)}`)
  return own.length ? `${head} (${own.join('; ')})` : head
}

/** Try an alert (rule F3): idle, waiting for it (seconds left), came (when), or not come in time. */
export type TestAlertState = { kind: 'idle' } | { kind: 'waiting'; seconds: number } | { kind: 'came'; at: string } | { kind: 'late' }

/** The button's words while the test alert is on its way: "Test alert in 4 s". */
export const waitingWords = (seconds: number) => `Test alert in ${seconds} s`

/** The note next to the button. */
export function testNote(state: TestAlertState): string {
  switch (state.kind) {
    case 'came':
      return `The test alert came at ${fmtTime(state.at)}: here as a pop-up and in the bell. If it did not reach the desktop while another window was in front, allow notifications for ${brand.product} in this computer’s settings.`
    case 'late':
      return 'The test alert has not come: the App log in Logs and alerts says why. Try again.'
    default:
      return 'A test alert comes 5 seconds after you press it: time to put another window in front. It is kept, marked Test.'
  }
}

/** How long past its time a test alert may come before the button is offered again. */
export const TEST_LATE_MS = 10_000

/** The state of a test alert asked for at `comesAt`, given the time now and the test alert kept since, if any. */
export function testAlertState(asked: { comesAt: string } | null, cameAt: string | null, nowMs: number): TestAlertState {
  if (asked === null) return { kind: 'idle' }
  if (cameAt !== null) return { kind: 'came', at: cameAt }
  const left = Date.parse(asked.comesAt) - nowMs
  if (Number.isNaN(left)) return { kind: 'idle' }
  if (left < -TEST_LATE_MS) return { kind: 'late' }
  return { kind: 'waiting', seconds: Math.max(1, Math.ceil(left / 1000)) }
}
