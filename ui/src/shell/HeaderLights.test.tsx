// The header's three lights in each engine state, as drawn (decision 0023, pick 7): each light says its state in
// words to a screen reader and on hover, so colour is never the only sign (standard 17.7).
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { Health, MarketDataStatus } from '@/lib/engine/types'
import { databaseLost, healthy } from '@/test/rows'
import { HeaderLights } from './TopBar'

function lights(health: Health | null, data: MarketDataStatus['light'] | null = null) {
  const html = renderToStaticMarkup(<HeaderLights health={health} lastAlertAt={null} data={data} />)
  return [...html.matchAll(/role="img" aria-label="([^"]+)" data-tone="([^"]+)"/g)].map((m) => `${m[2]} ${m[1]}`)
}

describe('HeaderLights', () => {
  it('starting', () => {
    expect(lights(null)).toEqual(['off Market Data: not set up', 'off Broker: no client account yet', 'off TradingView: starting'])
  })
  it('running', () => {
    expect(lights(healthy)[2]).toBe('ok TradingView: listening on 127.0.0.1:8443; last alert none')
  })
  it('Market Data: the engine’s light, red for its error level', () => {
    expect(lights(healthy, { level: 'error', text: 'Market Data: login refused' })[0]).toBe('bad Market Data: login refused')
    expect(lights(healthy, { level: 'ok', text: 'Market Data: connected, market closed today' })[0]).toBe('ok Market Data: connected, market closed today')
  })
  it('database lost', () => {
    expect(lights(databaseLost)[2]).toBe('warn TradingView: refusing alerts, the database is not reachable')
  })
})
