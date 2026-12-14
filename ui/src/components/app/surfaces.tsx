// Boxes with an app-specific ground or edge, each wrapped over its stock shadcn component (components/ui stays as
// shadcn ships it): the alert callouts and the shell's page panel.
import type { ComponentProps } from 'react'
import { Alert } from '@/components/ui/alert'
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
