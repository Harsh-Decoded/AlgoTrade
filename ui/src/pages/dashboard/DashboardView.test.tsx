// The Dashboard stub in every state of the approved preview (brief ALG-3 test plan: "UI: Dashboard stub renders all
// light states"), drawn from plain values with React's own server renderer, so no browser is needed.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { EngineError } from '@/lib/engine/api'
import type { DashboardSnapshot, Health, MarketDataStatus } from '@/lib/engine/types'
import { accepted, connected, databaseLost, healthy, marketData, receipt, snapshot } from '@/test/rows'
import { DashboardView } from './DashboardPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }

function draw(health: Health | null, data?: DashboardSnapshot, error: unknown = null, md: MarketDataStatus | null = marketData()) {
  const html = renderToStaticMarkup(
    <DashboardView health={health} data={data} isPending={!data && !error} error={error} onRetry={() => undefined} density="normal" marketData={md} />,
  )
  // the words a person reads (and a screen reader hears), without the markup
  const text = html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)
  return { html, text }
}

describe('Dashboard stub', () => {
  it('shows only a loading skeleton while the engine starts', () => {
    const { html, text } = draw(null)
    expect(html).toContain('aria-busy="true"')
    expect(text).not.toContain('Database')
  })

  it('first start: every signal in words, and an empty alerts card naming where alerts arrive', () => {
    const { text } = draw(healthy, snapshot([]))
    expect(text).toContain('Database Up : PostgreSQL 18.7 on 127.0.0.1:54329')
    expect(text).toContain('Alert receiver Listening : 127.0.0.1:8443/hooks/tradingview')
    expect(text).toContain('Market Data Not set up')
    expect(text).toContain('Interactive API Not set up')
    expect(text).toContain('No alerts yet')
    expect(text).toContain('is listening on 127.0.0.1:8443 .')
  })

  it('Market Data: Starting until its status is read, then the connection in a word with the light’s words', () => {
    expect(draw(healthy, snapshot([]), null, null).text).toContain('Market Data Starting')
    expect(draw(healthy, snapshot([]), null, connected({ prices: { state: 'not_streaming' } })).text).toContain('Market Data Connected : Connected, prices fresh, today’s list in use')
    // with fresh prices: the newest spot update (brief ALG-5 part 5c, approved Dashboard preview v2)
    expect(draw(healthy, snapshot([]), null, connected()).text).toContain('Market Data Fresh : Connected, prices fresh, today’s list in use')
    const html = renderToStaticMarkup(
      <DashboardView health={healthy} data={snapshot([])} isPending={false} error={null} onRetry={() => undefined} density="normal" marketData={connected()} newestPrice="2026-12-14T05:54:31Z" />,
    )
    expect(html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ')).toContain('Market Data Fresh · 11:24:31')
  })

  it('alerts arriving: each row with its result, decision id and handling time, and the day’s counts', () => {
    const rows = [
      accepted({ received_at: '2026-12-14T05:54:05.112Z', decision_id: 1046 }),
      receipt({ outcome: 'ignored', reason: 'duplicate', strategy: 'DEMO', instrument: 'NIFTY', side: 'Long', decision_id: 1046, received_at: '2026-12-14T05:53:09.640Z' }),
      receipt({ outcome: 'rejected', reason: 'wrong_secret', strategy: 'DEMO', instrument: 'NIFTY', side: 'Long', received_at: '2026-12-14T05:49:47.902Z' }),
    ]
    const { text } = draw(healthy, snapshot(rows))
    expect(text).toContain('11:24:05.112 DEMO NIFTY Long 11:23 No action no strategy runs yet D-1046 3 ms')
    expect(text).toContain('Ignored same candle as D-1046 none')
    expect(text).toContain('Rejected wrong secret code none <1 ms')
    expect(text).toContain('1 accepted 1 ignored 1 rejected')
  })

  it('database lost: Down and Refusing alerts in words, rows kept but dimmed under "Not updating since"', () => {
    const { html, text } = draw(databaseLost, snapshot([accepted()]))
    expect(text).toContain('Database Down : Not reachable since 11:24:40 IST: connection refused')
    expect(text).toContain('Alert receiver Refusing alerts')
    expect(text).toContain('Not updating since 11:24:40 IST: the database is not reachable.')
    expect(text).toContain('D-1046')
    expect(html).toContain('[&amp;_tbody]:opacity-60')
  })

  it('a failed read: what failed, its code and trace id, and Retry (standard 9.10)', () => {
    const problem = { type: 'about:blank', title: 'Service Unavailable', status: 503, detail: 'The engine is not running.', code: 'desktop.not_running', trace_id: '93e84bc4c7be4093bedb0ad0a618eb77' }
    const { text } = draw(healthy, undefined, new EngineError(problem))
    expect(text).toContain("Could not read today's alerts")
    expect(text).toContain('desktop.not_running, trace id 93e84bc4c7be4093bedb0ad0a618eb77')
    expect(text).toContain('Retry')
  })
})
