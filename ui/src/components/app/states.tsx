// The three states every data region has besides its data (standard 17.10): failed, empty, loading. Composed from the
// stock shadcn Alert, Empty and Skeleton; colours only through the shadcn variables in globals.css.
import type { ReactNode } from 'react'
import { AlertCircleIcon, InboxIcon, RotateCwIcon } from 'lucide-react'
import { Alert, AlertAction, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'
import { EngineError } from '@/lib/engine/api'
import { cn } from '@/lib/utils'

/** Error state: what failed, why, its code and trace id (standard 9.10), Retry. */
export function ErrorState({ error, onRetry, what = 'Could not load', className }: { error: unknown; onRetry?: () => void; what?: string; className?: string }) {
  if (!error) return null
  const ids = error instanceof EngineError ? ` (${error.problem.code}, trace id ${error.problem.trace_id})` : ''
  return (
    <Alert variant="destructive" className={className}>
      <AlertCircleIcon />
      <AlertTitle>{what}</AlertTitle>
      <AlertDescription>
        {error instanceof Error ? error.message : String(error)}
        {ids}
      </AlertDescription>
      {onRetry && (
        <AlertAction>
          <Button size="sm" variant="outline" onClick={onRetry}>
            <RotateCwIcon data-icon="inline-start" />
            Retry
          </Button>
        </AlertAction>
      )}
    </Alert>
  )
}

/** Empty state: what belongs here and the one action that fills it. */
export function EmptyState({ title, hint, action, className }: { title: string; hint?: ReactNode; action?: ReactNode; className?: string }) {
  return (
    <Empty className={className}>
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <InboxIcon />
        </EmptyMedia>
        <EmptyTitle>{title}</EmptyTitle>
        {hint && <EmptyDescription>{hint}</EmptyDescription>}
      </EmptyHeader>
      {action && <EmptyContent>{action}</EmptyContent>}
    </Empty>
  )
}

/** Loading state: skeleton rows in the shape of what is coming. */
export function LoadingRows({ rows = 8, rowHeight = 24, className }: { rows?: number; rowHeight?: number; className?: string }) {
  return (
    <div className={cn('flex flex-col gap-px p-1', className)} aria-busy="true" aria-label="Loading">
      {Array.from({ length: rows }, (_, i) => (
        <Skeleton key={i} style={{ height: rowHeight - 1 }} />
      ))}
    </div>
  )
}
