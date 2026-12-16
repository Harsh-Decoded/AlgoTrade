// The header's kill switch (brief ALG-8 F5, F6; approved preview): "Stop new orders" at the far right of every screen,
// red-edged and set apart from the routine buttons. While new orders are stopped it is solid red, "New orders stopped",
// with a menu: Allow new orders…, Change what still runs…, Square off everything…. Each opens its confirmation
// (components/app/runsDialogs.tsx); the tray's Stop new orders opens the same one.
import { ChevronDownIcon, OctagonXIcon, PlayIcon, Settings2Icon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { DANGER_OUTLINE } from '@/components/app/ask'
import { stoppedTooWords } from '@/components/app/newOrdersBanner'
import { useAppState } from '@/lib/engine/app'
import { useRuns } from '@/lib/engine/runs'
import { fmtClock } from '@/lib/format'
import { runsDialog } from '@/lib/runsDialog'
import { cn } from '@/lib/utils'

export function NewOrdersSwitch() {
  const running = useAppState()?.state === 'running'
  const sw = useRuns((p) => p.switch).data
  if (sw?.new_orders === 'stopped')
    return (
      <DropdownMenu>
        <DropdownMenuTrigger
          render={<Button variant="outline" className="border-transparent bg-destructive text-card hover:bg-destructive/85 hover:text-card aria-expanded:bg-destructive/85 aria-expanded:text-card" />}
        >
          <OctagonXIcon data-icon="inline-start" />
          New orders stopped
          <ChevronDownIcon data-icon="inline-end" />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-72">
          <DropdownMenuGroup>
            <DropdownMenuLabel className="font-normal">
              {sw.since ? `Stopped at ${fmtClock(sw.since)}` : 'Stopped'} · {stoppedTooWords(sw)}
            </DropdownMenuLabel>
            <DropdownMenuItem onClick={runsDialog.allowNewOrders}>
              <PlayIcon />
              Allow new orders…
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => runsDialog.stopNewOrders(true)}>
              <Settings2Icon />
              Change what still runs…
            </DropdownMenuItem>
          </DropdownMenuGroup>
          <DropdownMenuSeparator />
          <DropdownMenuGroup>
            <DropdownMenuItem variant="destructive" onClick={runsDialog.squareOffEverything}>
              <OctagonXIcon />
              Square off everything…
            </DropdownMenuItem>
          </DropdownMenuGroup>
        </DropdownMenuContent>
      </DropdownMenu>
    )
  return (
    <Tooltip>
      <TooltipTrigger render={<Button variant="outline" className={cn(DANGER_OUTLINE, 'border-[1.5px]')} disabled={!running || !sw} onClick={() => runsDialog.stopNewOrders()} />}>
        <OctagonXIcon data-icon="inline-start" />
        Stop new orders
      </TooltipTrigger>
      <TooltipContent>Stop new orders on every run (kill switch)</TooltipContent>
    </Tooltip>
  )
}
