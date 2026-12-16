// A list of steps, each done (a green check) or still to do (a dashed circle, or a red cross where it stops something),
// with a button on the right where one helps: the setup checklist, what the first run needs, and what a new run waits
// for (approved previews of ALG-8). The words say the state too, never the colour alone (standard 17.7).
import type { ReactNode } from 'react'
import { CircleCheckIcon, CircleDashedIcon, CircleXIcon } from 'lucide-react'
import { cn } from '@/lib/utils'

export type CheckRow = { key: string; done: boolean; words: string; action?: ReactNode; blocks?: boolean }

export function CheckList({ rows, className }: { rows: CheckRow[]; className?: string }) {
  return (
    <ul className={cn('flex flex-col', className)}>
      {rows.map((r) => {
        const Icon = r.done ? CircleCheckIcon : r.blocks ? CircleXIcon : CircleDashedIcon
        return (
          <li key={r.key} className="grid min-h-9 grid-cols-[1.25rem_minmax(0,1fr)_auto] items-center gap-2 border-t py-1 first:border-t-0">
            <Icon aria-hidden="true" className={cn('size-4', r.done ? 'text-success' : r.blocks ? 'text-destructive' : 'text-muted-foreground')} />
            <span>
              {r.words}
              <span className="sr-only">{r.done ? ': done' : ': to do'}</span>
            </span>
            <span>{r.action}</span>
          </li>
        )
      })}
    </ul>
  )
}
