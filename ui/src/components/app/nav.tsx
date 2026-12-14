// The page list's buttons, over stock shadcn: the page on screen is shown solid in the primary colour (the stock
// active tint is too faint on the shell's grey ground), hover keeps the light tint. Groups show the colour in a pill.
import type { ComponentProps } from 'react'
import type { LucideIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { SidebarMenuButton } from '@/components/ui/sidebar'
import { cn } from '@/lib/utils'
import { CountBadge } from './badges'

/** A page in a list (sidebar, rail group, phone group sheet): stock SidebarMenuButton, solid when it is the page shown. */
export function NavMenuButton({ className, ...props }: ComponentProps<typeof SidebarMenuButton>) {
  return (
    <SidebarMenuButton
      className={cn(
        'data-active:bg-sidebar-primary data-active:text-sidebar-primary-foreground data-active:hover:bg-sidebar-primary data-active:hover:text-sidebar-primary-foreground',
        className,
      )}
      {...props}
    />
  )
}

type GroupButtonProps = Omit<ComponentProps<typeof Button>, 'children'> & {
  icon: LucideIcon
  label: string
  /** the group holds the page shown: a primary pill behind the icon, the name in the primary colour */
  active: boolean
  /** a count shown on the group (none yet) */
  count?: number
}

/**
 * A page group as its icon in a pill with the name under it (sidebar rail, phone bottom bar). Only the pill takes the
 * hover tint and the selected colour, so the rail stays light. Arrow keys reach it (data-nav-item).
 */
export function NavGroupButton({ icon: Icon, label, active, count, className, ...props }: GroupButtonProps) {
  return (
    <Button
      variant="ghost"
      data-nav-item=""
      aria-current={active ? 'true' : undefined}
      className={cn(
        'group/nav h-auto w-full flex-col gap-1 px-0 py-1 whitespace-normal text-sidebar-foreground hover:bg-transparent hover:text-sidebar-foreground aria-expanded:bg-transparent aria-expanded:text-sidebar-foreground dark:hover:bg-transparent',
        'aria-[current=true]:text-sidebar-primary aria-[current=true]:hover:text-sidebar-primary aria-[current=true]:aria-expanded:text-sidebar-primary',
        className,
      )}
      {...props}
    >
      <span className="relative flex h-7 w-12 items-center justify-center rounded-full transition-colors group-hover/nav:bg-sidebar-accent group-aria-expanded/nav:bg-sidebar-accent group-aria-[current=true]/nav:bg-sidebar-primary group-aria-[current=true]/nav:text-sidebar-primary-foreground">
        <Icon className="size-5" />
        {!!count && <CountBadge count={count} tone="destructive" />}
      </span>
      {/* the name a step smaller than the text size picked, so it stays under the pill */}
      <span className="text-[0.85em] leading-tight">{label}</span>
    </Button>
  )
}
