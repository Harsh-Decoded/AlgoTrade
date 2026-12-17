// Positions, Orders, Trades and Trade history show paper runs only until part 9b of live trading, and say so while live
// trading is on or a run is live (brief ALG-9 G4).
import { ArrowRightIcon, InfoIcon } from 'lucide-react'
import { Alert, AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import type { RunsPublished } from '@/lib/engine/types'

/** Whether the records screens say that they show paper only: live trading is on, or a run is live. */
export const livePresent = (published: Pick<RunsPublished, 'runs' | 'live_switch'> | undefined) =>
  !!published && (published.live_switch.on || published.runs.some((r) => r.mode === 'live'))

export function PaperOnlyNote({ onInteractive }: { onInteractive?: () => void }) {
  return (
    <Alert role="note">
      <InfoIcon />
      <AlertTitle>Paper runs only</AlertTitle>
      <AlertDescription>Live orders and fills come here with part 9b; the broker’s own view is on Interactive API.</AlertDescription>
      {onInteractive && (
        <AlertAction>
          <Button size="sm" variant="outline" onClick={onInteractive}>
            Interactive API
            <ArrowRightIcon data-icon="inline-end" />
          </Button>
        </AlertAction>
      )}
    </Alert>
  )
}
