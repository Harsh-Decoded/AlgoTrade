// The dialog that asks before an action and says what will happen (standard 17.12; addendum F.4): the strategy runs'
// confirmations (Pause signals, Stop & square off, Start run, Stop new orders, Allow new orders, Square off everything,
// Quit). The button names the action, in red when it trades or stops something. A refusal stays in the dialog with its
// trace id. Also the red outline of the buttons that stop or square off, set apart from routine buttons.
import { useState, type ReactNode } from 'react'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Spinner } from '@/components/ui/spinner'
import { RefusalAlert, refusalOf, type Refusal } from '@/components/app/refusal'
import { cn } from '@/lib/utils'

/** A button that stops or squares off: red words and edge, apart from the routine buttons (addendum F.4). */
export const DANGER_OUTLINE = 'border-destructive/45 text-destructive hover:bg-destructive/8 hover:text-destructive aria-expanded:bg-destructive/8 aria-expanded:text-destructive'

export function AskDialog({
  title,
  lead,
  children,
  confirm,
  icon,
  tone = 'destructive',
  wide = false,
  cancel = 'Cancel',
  disabled = false,
  onConfirm,
  onCancel,
}: {
  title: string
  /** the first line, under the title */
  lead?: ReactNode
  children?: ReactNode
  confirm: string
  icon?: ReactNode
  /** red for an action that trades or stops; the primary colour for one that only starts following again */
  tone?: 'primary' | 'destructive'
  wide?: boolean
  cancel?: string
  /** the action cannot be taken now (the body says why) */
  disabled?: boolean
  onConfirm: () => Promise<void>
  onCancel: () => void
}) {
  const [busy, setBusy] = useState(false)
  const [refusal, setRefusal] = useState<Refusal | null>(null)
  const run = async () => {
    setBusy(true)
    setRefusal(null)
    try {
      await onConfirm()
    } catch (error) {
      setRefusal(refusalOf(error))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onCancel()}>
      <DialogContent className={cn('max-h-[calc(100dvh-2rem)] overflow-y-auto', wide ? 'sm:max-w-xl' : 'sm:max-w-md')} showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          {lead ? <DialogDescription className="text-foreground">{lead}</DialogDescription> : <DialogDescription className="sr-only">{title}</DialogDescription>}
        </DialogHeader>
        {children && <div className="flex flex-col gap-3 text-muted-foreground">{children}</div>}
        {refusal && <RefusalAlert refusal={refusal} />}
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onCancel}>
            {cancel}
          </Button>
          <Button
            variant={tone === 'destructive' ? 'outline' : 'default'}
            className={cn(tone === 'destructive' && 'border-transparent bg-destructive text-card hover:bg-destructive/85 hover:text-card')}
            disabled={busy || disabled}
            onClick={() => void run()}
          >
            {busy ? <Spinner data-icon="inline-start" /> : icon}
            {confirm}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
