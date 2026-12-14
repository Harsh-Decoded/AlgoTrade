// The engine's commands, called through the desktop shell (Tauri IPC). A failed command rejects with an EngineError
// carrying the engine's problem and trace id.
import { invoke } from '@tauri-apps/api/core'
import type { AppState, DashboardSnapshot, Problem } from './types'

export class EngineError extends Error {
  readonly problem: Problem
  constructor(problem: Problem) {
    super(problem.detail)
    this.name = 'EngineError'
    this.problem = problem
  }
}

const isProblem = (v: unknown): v is Problem =>
  !!v && typeof v === 'object' && typeof (v as Problem).detail === 'string' && typeof (v as Problem).code === 'string'

async function call<T>(command: string): Promise<T> {
  try {
    return await invoke<T>(command)
  } catch (e) {
    if (isProblem(e)) throw new EngineError(e)
    throw new Error(typeof e === 'string' ? e : 'The desktop shell did not answer.', { cause: e })
  }
}

export const engine = {
  appState: () => call<AppState>('app_state'),
  retryStartup: () => call<AppState>('retry_startup'),
  dashboard: () => call<DashboardSnapshot>('dashboard'),
  checkDatabaseNow: () => call<null>('check_database_now'),
  openLogFolder: () => call<null>('open_log_folder'),
  quit: () => call<null>('quit'),
}
