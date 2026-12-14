// The page area: the page of the current path. A page that fails shows its error with Retry instead of taking the
// shell down; a new path starts clean.
import { Component, Suspense, type ReactNode } from 'react'
import { Skeleton } from '@/components/ui/skeleton'
import { ErrorState } from '@/components/app/states'
import type { PageDef } from './pages'

class PageBoundary extends Component<{ children: ReactNode }, { error: unknown }> {
  state = { error: null as unknown }
  static getDerivedStateFromError(error: unknown) {
    return { error }
  }
  render() {
    if (this.state.error)
      return <ErrorState className="m-3 w-auto" what="This page failed" error={this.state.error} onRetry={() => this.setState({ error: null })} />
    return this.props.children
  }
}

export function Workspace({ page }: { page: PageDef }) {
  const Page = page.component!
  return (
    <main data-region="page" aria-label={page.label} className="flex h-full min-h-0 flex-col bg-background">
      <div className="min-h-0 flex-1 overflow-auto">
        <PageBoundary key={page.path}>
          <Suspense fallback={<Skeleton className="m-3 h-40" />}>
            <Page />
          </Suspense>
        </PageBoundary>
      </div>
    </main>
  )
}
