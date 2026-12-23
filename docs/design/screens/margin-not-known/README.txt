THE MARGIN NOT KNOWN: APPROVED PREVIEW
Version 1 | Approved 2026-12-23 by Smit (owner) | Task ALG-19 | Standard 17.0 | Decision 0047

FILE
2026-12-23_v1_preview.html: the preview the owner approved on 2026-12-23 at 06:39 UTC ("Approve
both") with the brief .agent/briefs/ALG-19-20_NO_MARGIN_FIGURE_LIVE_UNITS.txt, saved unchanged but for
the page around it, which sets the colours the chat gave the widget. Throwaway mockup code: the app
does not reuse it. All data in it is fake.

WHAT WAS APPROVED
What the screens say when the broker's margin calculator gives no figure and the trade goes ahead
without the check. Only words and one tile change; every layout stays as in its own approved preview
(docs/design/screens/new-strategy-run, running-strategies, live-trading, logs-and-alerts,
interactive-api):
- New strategy run: the Margin line before a start, for a paper and for a live run.
- Running strategies: the event log line of the opening ("Entering Long · margin not known, ..."), and
  what a live run's log says when the broker refuses the Sell leg (nothing new there).
- Paper trading: Margin blocked "Not known · 1 open position", Available "no margin taken off".
- Logs and alerts: the chain's margin step, "Margin not known: sent without it" with the reason.
- Interactive API: the sentence under the margin.

AS BUILT (2026-12-23, ALG-19)
The built screens say the preview's words, proven by tests (RunningView, PaperView, LogsView,
InteractiveView, logWords, recordWords, historyWords; the engine's words in
crates/engine/tests/no_margin_figure.rs); no screenshot was made, as only words change. From the brief,
beyond the preview:
- Paper trading with one position known and one not: the known amount with "3 open positions, 2 not
  known", Available "balance − the known margin"; the runs' table says "Not known", or the known amount
  "+ not known".
- Orders and Trade history say "margin not known" where they show the amount.
- A live reverse or roll with a figure but without what its closing legs free (rules list Y7) has the
  same amber chain step, with both amounts in the reason.
- Paper trading's runs table lists the account's paper runs only; live runs were in it by mistake
  (brief ALG-9 B7).
