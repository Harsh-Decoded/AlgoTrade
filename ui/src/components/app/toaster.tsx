// The app's toaster, composed from the stock shadcn Base UI toast parts (components/ui/toast stays as shadcn ships it).
// It adds what the stock list does not have: an optional second action passed in the toast's data (rule pop-ups:
// Open and Snooze 15 min). Failures are announced assertively, the rest politely; toasts pause while hovered or focused.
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

const ICON = { success: CircleCheckIcon, info: InfoIcon, warning: TriangleAlertIcon, error: OctagonXIcon } as const

function AppToastList() {
  const { toasts } = useToastManager()
  return toasts.map((t) => {
    const Icon = ICON[(t.type ?? 'info') as keyof typeof ICON] ?? InfoIcon
    const secondary = (t.data as ToastData | undefined)?.secondary
    return (
      <Toast key={t.id} toast={t}>
        <ToastContent>
          <Icon aria-hidden="true" />
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <ToastTitle />
            <ToastDescription />
          </div>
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
