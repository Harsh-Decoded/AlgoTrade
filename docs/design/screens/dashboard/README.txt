DASHBOARD (ALG-8 CHANGES): APPROVED PREVIEW
Version 1 | Approved 2026-12-15 by Smit (owner) | Task ALG-8 | Standard 17.0 | Decision 0031

FILE
2026-12-15_v1_preview.html: the clickable preview the owner approved, saved unchanged inside a
page wrapper that supplies the light-theme colours the chat gave it (only its title and the
wrapper comment differ from the copy attached in the chat). In the chat it was shown as a widget:
the same page with the styles, icons and helpers it does not use left out and its comment lines
dropped; both render the same. Open it in a browser. Fonts load from a public CDN and fall back
to system fonts offline. Throwaway mockup code: the app does not reuse it.
The Dashboard's first preview (walking skeleton, ALG-3) is in
docs/design/screens/app-shell-dashboard-stub; its signal row and the alerts and decisions card
stay as approved there and in ALG-5 to ALG-7.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-8_STRATEGY_RUNS_PAPER_TRADING.txt with its four previews (this one,
Running strategies in docs/design/screens/running-strategies, New strategy run and Paper trading
in docs/design/screens/new-strategy-run) and PICK 1-40, on 2026-12-15 at 17:26 UTC ("Approve all
(8a)"). It belongs to part 8a.
States shown: Market hours (the strategy runs card, today's P&L, today's schedule, the alerts and
decisions naming the runs), Setup checklist (four of six steps done, PICK 35), Before the open
(the account's runs wait for its login), New orders stopped (with Allow new orders and Square off
everything), Loading. At 1366 x 768 and 1920 x 1080, dated Tue 15 Dec 2026. All data in it is
fake; its figures match the Running strategies and Paper trading previews.

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 8a (2026-12-15) built the Dashboard's new cards (Strategy runs, Today's P&L, Today's schedule, the setup checklist, New orders stopped) and the alerts and decisions naming the runs. Compared at 1366 x 768 and 1920 x 1080 with a debug build
of the app on a throwaway database, the in-memory key store and the pretend XTS, the app's clock
moved to Tue 15 Dec 2026 from 11:10 IST (an expiry day), client account CLIENT-04 on paper, the
strategies' messages sent to the app's own receiver (screenshots and 6 preview-above-built
pairs with the ALG-8a report). The figures, times and decision numbers are the pretend XTS's and
the screenshot run's; every message of that run carries the same "since" price (24,180.55), so
the Signal card shows it for each run.
Shot: Market hours, Setup checklist, New orders stopped. Not shot, and checked by UI tests
instead (DashboardView.test.tsx, dashboardWords.test.ts, setupWords.test.ts): Before the open
(the account's runs wait for its login) and Loading. They match the preview, with these
differences:
- In market hours the setup checklist still shows ("5 of 6 done"): its step "TradingView alerts
  arrive at the alert address" cannot be done in the container (the alert address needs the
  owner's domain, K-32), so the card stays above the strategy runs.
- The Interactive API signal says "Logged in · 1 account", as approved with the Interactive API
  screen (ALG-6 part 6b); this preview wrote "Logged in · CLIENT-04".
- Text is a little larger than the preview's 13 px (K-31), so a few lines wrap.
- The header's TradingView light and the Alert receiver signal are grey ("This PC only").
