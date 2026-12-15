// A connection light in the header (decision 0023, pick 7): an icon in the state's colour AND its shape, the name in
// words, and the state in words on hover and as its accessible name (never colour alone, standard 17.7). And the same
// light inside a list or table (the Strategies screen's on-time lights): icon and word in the state's colour, the
// detail on hover and read out after the word.
import { CircleCheckIcon, CircleDashedIcon, CircleXIcon, TriangleAlertIcon } from 'lucide-react'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'

export type LightTone = 'ok' | 'warn' | 'bad' | 'off'

const ICON = { ok: CircleCheckIcon, warn: TriangleAlertIcon, bad: CircleXIcon, off: CircleDashedIcon } as const
const COLOUR: Record<LightTone, string> = { ok: 'text-success', warn: 'text-warning', bad: 'text-destructive', off: 'text-muted-foreground' }

export function Light({ tone, label, detail }: { tone: LightTone; label: string; detail: string }) {
  const Icon = ICON[tone]
  return (
    <Tooltip>
      <TooltipTrigger
        render={<span role="img" aria-label={detail} data-tone={tone} />}
        className="inline-flex h-7 items-center gap-1.5 rounded-md px-2 hover:bg-sidebar-accent"
      >
        <Icon aria-hidden="true" className={cn('size-3.5', COLOUR[tone])} />
        <span aria-hidden="true">{label}</span>
      </TooltipTrigger>
      <TooltipContent>{detail}</TooltipContent>
    </Tooltip>
  )
}

/** A light inside a list or table: the state's icon and word in its colour; the detail on hover and read out. */
export function Lamp({ tone, word, title, className }: { tone: LightTone; word: string; title: string; className?: string }) {
  const Icon = ICON[tone]
  return (
    <Tooltip>
      <TooltipTrigger render={<span data-tone={tone} />} className={cn('inline-flex items-center gap-1 whitespace-nowrap', COLOUR[tone], className)}>
        <Icon aria-hidden="true" className="size-3.5" />
        {word}
        <span className="sr-only">: {title}</span>
      </TooltipTrigger>
      <TooltipContent>{title}</TooltipContent>
    </Tooltip>
  )
}
