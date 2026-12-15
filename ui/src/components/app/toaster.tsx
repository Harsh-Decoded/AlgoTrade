// The app's toaster, composed from the stock shadcn Base UI toast parts (components/ui/toast stays as shadcn ships it).
// It adds what the stock list does not have: an optional second action passed in the toast's data (rule pop-ups:
// Open and Snooze 15 min). Drawn as in the approved Strategies preview (2026-12-15): a warning or failure has an edge
// and icon in its colour, and the buttons sit under the words, so a longer button ("Add alert") leaves them their
// width. Failures are announced assertively, the rest politely; toasts pause while hovered or focused.
import type { ReactNode } from 'react'
import { CircleCheckIcon, InfoIcon, OctagonXIcon, TriangleAlertIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import {
  Toast,
  ToastAction,
  ToastClose,
  ToastContent,
  ToastDescription,
  ToastPortal,
  ToastProvider,
  ToastTitle,
  ToastViewport,
  toast,
  useToastManager,
} from '@/components/ui/toast'
import type { ToastData } from '@/lib/toast'
import { cn } from '@/lib/utils'

type ToastType = 'success' | 'info' | 'warning' | 'error'

const ICON = { success: CircleCheckIcon, info: InfoIcon, warning: TriangleAlertIcon, error: OctagonXIcon } as const
/** The icon's colour, and the edge of a toast that needs attention. */
const TONE: Record<ToastType, { icon: string; edge?: string }> = {
  success: { icon: 'text-success' },
  info: { icon: 'text-muted-foreground' },
  warning: { icon: 'text-warning', edge: 'border-l-4 border-l-warning' },
  error: { icon: 'text-destructive', edge: 'border-l-4 border-l-destructive' },
}

function AppToastList() {
  const { toasts } = useToastManager()
  return toasts.map((t) => {
    const type: ToastType = t.type !== undefined && t.type in ICON ? (t.type as ToastType) : 'info'
    const Icon = ICON[type]
    const secondary = (t.data as ToastData | undefined)?.secondary
    return (
      <Toast key={t.id} toast={t} className={TONE[type].edge}>
        <ToastContent className="items-start">
          <Icon aria-hidden="true" className={cn('mt-0.5 size-4 shrink-0', TONE[type].icon)} />
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <ToastTitle />
            <ToastDescription />
            {(t.actionProps || secondary) && (
              <div className="mt-1.5 flex flex-wrap gap-2">
                <ToastAction />
                {secondary && (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      secondary.onClick()
                      toast.close(t.id)
                    }}
                  >
                    {secondary.label}
                  </Button>
                )}
              </div>
            )}
          </div>
          <ToastClose />
        </ToastContent>
      </Toast>
    )
  })
}

export function AppToaster({ children }: { children: ReactNode }) {
  return (
    <ToastProvider toastManager={toast}>
      {children}
      <ToastPortal>
        <ToastViewport>
          <AppToastList />
        </ToastViewport>
      </ToastPortal>
    </ToastProvider>
  )
}
