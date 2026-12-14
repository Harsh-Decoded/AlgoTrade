// What the window shows for the desktop shell's state: the shell while the engine starts or runs, the start-up check
// screen when a check failed (kept up, with Retry busy, while a retry runs).
import { useState } from 'react'
import { useAppState } from '@/lib/engine/app'
import type { StartupReport } from '@/lib/engine/types'
import { Shell } from './Shell'
import { StartupScreen } from './StartupScreen'

export function AppGate() {
  const state = useAppState()
  const [lastReport, setLastReport] = useState<StartupReport | null>(null)
  // remembered while rendering (not in an effect) so a retry keeps the check screen with no flash of the shell
  if (state?.state === 'failed' && state.report !== lastReport) setLastReport(state.report)
  if (state?.state === 'running' && lastReport) setLastReport(null)
  if (!state) return <div className="h-svh bg-sidebar" />
  if (state.state === 'failed') return <StartupScreen report={state.report} retrying={false} />
  if (state.state === 'starting' && lastReport) return <StartupScreen report={lastReport} retrying />
  return <Shell />
}
