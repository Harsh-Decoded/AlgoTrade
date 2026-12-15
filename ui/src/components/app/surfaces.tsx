// Boxes with an app-specific ground or edge, each wrapped over its stock shadcn component (components/ui stays as
// shadcn ships it): the alert callouts, the shell's page panel and the dialog box that scrolls when it is taller than
// the window.
import type { ComponentProps } from 'react'
import { Alert } from '@/components/ui/alert'
import { DialogContent } from '@/components/ui/dialog'
import { SidebarInset } from '@/components/ui/sidebar'
import { cn } from '@/lib/utils'

/** The warning callout: Alert in the warning tone. */
export function WarningAlert({ className, ...props }: ComponentProps<typeof Alert>) {
  return <Alert className={cn('text-warning *:data-[slot=alert-description]:text-warning/90', className)} {...props} />
}

/** The failure callout over the page (database lost): stock destructive Alert with an edge in its colour. */
export function DangerAlert({ className, ...props }: ComponentProps<typeof Alert>) {
  return <Alert variant="destructive" className={cn('border-destructive/35', className)} {...props} />
}

/**
 * The page area of the shell: stock SidebarInset (the page ground) as a rounded panel standing on the darker shell
 * ground, so the page parts from the sidebar and top bar by tone, with no lines.
 */
export function PagePanel({ className, ...props }: ComponentProps<typeof SidebarInset>) {
  return <SidebarInset className={cn('overflow-clip rounded-xl', className)} {...props} />
}

/** A dialog box that scrolls inside the window when it is taller than the window (a long form on a 1366 x 768 screen,
 *  less the taskbar), so its heading and buttons stay reachable. The stock box is centred and would be cut at both ends. */
export function TallDialogContent({ className, ...props }: ComponentProps<typeof DialogContent>) {
  return <DialogContent className={cn('max-h-[calc(100dvh-2rem)] overflow-y-auto', className)} {...props} />
}
