// Toasts, through shadcn's Base UI toast (as PrimeRMS ui-new). A toast with `href` gets an action that follows the link
// in-app ("Open", or its own words, such as "Add alert"), `secondary` a second button. Failures are announced assertively, the rest politely; they pause
// while hovered or focused (Base UI).
import { toast as manager } from '@/components/ui/toast'

/** What a toast carries besides its text (read by `components/app/toaster.tsx`): the second button. */
export type ToastData = { secondary?: { label: string; onClick: () => void } }

export type Toast = {
  tone: 'info' | 'warn' | 'bad'
  title: string
  body?: string
  href?: string
  /** the words of the `href` button; "Open" when not given */
  actionLabel?: string
  /** a second button */
  secondary?: { label: string; onClick: () => void }
}

let navigate: ((to: string) => void) | null = null

export const toast = {
  /** The shell registers the router's navigate so toast links stay in the app. */
  setNavigate(fn: ((to: string) => void) | null) {
    navigate = fn
  },
  push(t: Toast, ms = 8000) {
    const href = t.href
    const data: ToastData | undefined = t.secondary ? { secondary: t.secondary } : undefined
    manager.add({
      title: t.title,
      description: t.body,
      type: t.tone === 'bad' ? 'error' : t.tone === 'warn' ? 'warning' : 'info',
      priority: t.tone === 'bad' ? 'high' : 'low',
      timeout: ms,
      actionProps: href
        ? {
            children: t.actionLabel ?? 'Open',
            onClick: () => {
              if (navigate) navigate(href)
              else window.location.assign(href)
            },
          }
        : undefined,
      data,
    })
  },
}
