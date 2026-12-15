// What a refused action says next to the form or dialog that asked for it: the engine's words and its trace id
// (standard 9.10). Composed from the app's red alert surface; colours only through the shadcn variables in globals.css.
import { CircleXIcon } from 'lucide-react'
import { AlertDescription } from '@/components/ui/alert'
import { DangerAlert } from '@/components/app/surfaces'
import { EngineError } from '@/lib/engine/api'

/** A refused action: the engine's words and the trace id that finds it in the log. */
export type Refusal = { detail: string; traceId: string | null }

export const refusalOf = (error: unknown): Refusal =>
  error instanceof EngineError
    ? { detail: error.problem.detail, traceId: error.problem.trace_id }
    : { detail: error instanceof Error ? error.message : String(error), traceId: null }

export function RefusalAlert({ refusal, className }: { refusal: Refusal; className?: string }) {
  return (
    <DangerAlert role="alert" className={className}>
      <CircleXIcon />
      <AlertDescription>
        <span>
          {refusal.detail}
          {refusal.traceId && (
            <span className="text-muted-foreground">
              {' '}
              Trace id <span className="font-mono">{refusal.traceId}</span>
            </span>
          )}
        </span>
      </AlertDescription>
    </DangerAlert>
  )
}
