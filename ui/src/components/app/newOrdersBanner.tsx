// "New orders stopped since 11:26:40" over Running strategies and the Dashboard while the kill switch is on (brief
// ALG-8 F5, F6; approved previews' "New orders stopped" states). The Dashboard's carries both ways out: Allow new
// orders… and Square off everything….
import { OctagonXIcon, PlayIcon } from 'lucide-react'
import { AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import type { SwitchView } from '@/lib/engine/types'
import { fmtTime } from '@/lib/format'
import { runsDialog } from '@/lib/runsDialog'
import { DANGER_OUTLINE } from './ask'
import { DangerAlert } from './surfaces'

/** What still runs, for the header's menu: "hedge buys and rolls stopped too". */
export function stoppedTooWords(sw: Pick<SwitchView, 'hedge_buys_run' | 'rolls_run'>): string {
  if (!sw.hedge_buys_run && !sw.rolls_run) return 'hedge buys and rolls stopped too'
  if (!sw.hedge_buys_run) return 'hedge buys stopped too; rolls still run'
  if (!sw.rolls_run) return 'rolls stopped too; hedge buys still run'
  return 'hedge buys and rolls still run'
}

/** What still runs, in the banner's words: "Hedge buys and rolls are stopped too." */
export function stoppedTooSentence(sw: Pick<SwitchView, 'hedge_buys_run' | 'rolls_run'>): string {
  if (!sw.hedge_buys_run && !sw.rolls_run) return 'Hedge buys and rolls are stopped too.'
  if (!sw.hedge_buys_run) return 'Hedge buys are stopped too; rolls still run.'
  if (!sw.rolls_run) return 'Rolls are stopped too; hedge buys still run.'
  return 'Hedge buys and rolls still run.'
}

export function NewOrdersStoppedBanner({ sw, withActions = false }: { sw: SwitchView; withActions?: boolean }) {
  return (
    <DangerAlert role="status" className={withActions ? 'sm:pr-96' : undefined}>
      <OctagonXIcon />
      <AlertTitle>New orders stopped{sw.since ? ` since ${fmtTime(sw.since)}` : ''}</AlertTitle>
      <AlertDescription>Nothing new opens on any run. {stoppedTooSentence(sw)} Closing still happens.</AlertDescription>
      {withActions && (
        <AlertAction className="flex gap-1.5">
          <Button size="sm" variant="outline" onClick={runsDialog.allowNewOrders}>
            <PlayIcon data-icon="inline-start" />
            Allow new orders…
          </Button>
          <Button size="sm" variant="outline" className={DANGER_OUTLINE} onClick={runsDialog.squareOffEverything}>
            <OctagonXIcon data-icon="inline-start" />
            Square off everything…
          </Button>
        </AlertAction>
      )}
    </DangerAlert>
  )
}
