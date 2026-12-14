// Small pieces of text with one look each: a muted note, keycaps, text that wraps. Colours only through the shadcn
// variables in globals.css.
import type { ReactNode } from 'react'
import { Kbd, KbdGroup } from '@/components/ui/kbd'
import { cn } from '@/lib/utils'

/** A line of secondary text under a heading or inside a card's header. */
export function Note({ children, className }: { children: ReactNode; className?: string }) {
  return <p className={cn('text-muted-foreground', className)}>{children}</p>
}

/** Keycaps for a shortcut written "Ctrl Shift L". */
export function Keys({ keys }: { keys: string }) {
  return (
    <KbdGroup>
      {keys.split(' ').map((k, i) => (
        <Kbd key={i}>{k}</Kbd>
      ))}
    </KbdGroup>
  )
}

/** Long unbroken text (file paths, ids) wraps inside its box. */
export function Wrap({ children }: { children: ReactNode }) {
  return <span className="wrap-anywhere">{children}</span>
}
