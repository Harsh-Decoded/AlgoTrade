LOGS AND ALERTS SCREEN, THE BELL AND THE LIVE LOG: APPROVED PREVIEWS
Version 1 | Approved 2026-12-16 by Smit (owner) | Task ALG-8 part 8c | Standard 17.0 | Decision 0033

FILES
2026-12-16_v1_preview.html: Alerts and the header's bell, and the Event log (the whole chain by
decision number).
2026-12-16_v1_preview_app-log-and-audit.html: the App log, the Audit log and the Live log drawer.
Both are the clickable previews the owner approved, saved inside a page wrapper that supplies the
light-theme colours the chat gave them (only their titles and the wrapper comment were changed).
In the chat they were shown as widgets: the same pages with the styles, icons and helpers they do
not use left out and their comment lines dropped; both render the same. Open them in a browser.
Fonts load from a public CDN and fall back to system fonts offline. Throwaway mockup code: the
app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-8c_LOGS_ALERTS_SETTINGS.txt with its three previews (these two and
Settings in docs/design/screens/settings) and PICK 60-73, on 2026-12-16 at 08:02 UTC ("Approve all
(8c)"). It belongs to part 8c.
States shown: the bell opened (the newest alerts, one unseen and urgent); the Alerts tab (every
kept alert by day, level chips); no alerts yet (Mon 7 Dec 2026); the Event log with D-5092, a
reverse at the 09:15 open on a message kept from Monday (the kept message, the decision at the
open, the order plan with its strike table, the margin check, the eight orders and their fills,
the run's state changes, the audit note); D-5196, a margin short that sent nothing (the message as
received with its secret removed, the plan, the margin check, the run paused, two audit entries);
every decision of the day shown; loading; database down. The App log today (Info and up), its
warnings, a search for 5092 with a line opened; the Audit log today and your own actions on all
days; the Live log drawer open over a screen. At 1366 x 768 and 1920 x 1080, dated Tue 15 Dec
2026, client account CLIENT-04 on paper. All data in them is fake (the runs and story of the
approved 8a and 8b previews); the App log lines use the app's real messages, event names and
fields as of commit 466e6f7.

AS BUILT (2026-12-16, part 8c)
The owner asked for no screenshots next to the previews for 8c (2026-12-16 08:04 UTC: "Not
needed"); the screen tests draw every state above from the same story (LogsView.test.tsx,
Bell.test.tsx, LiveLog.test.tsx) and the end-to-end test opens the tabs on a real paper run. The
built screen follows the preview, with these differences in words (K-43):
- An order plan counts the strikes looked at and those with a call and a put traded in the last
  60 s (preview: "39 strikes within 4% of ATM"), and says "the old expiry ends today, so a new
  position uses the next one" (preview: "15 Dec expires today, so a new position uses the next
  expiry").
- The strike table's note: "N more strikes, each further from the chosen one", without their
  range; the button "All N strikes" shows them.
- The margin check: "the legs it closes free" (preview: "the Long frees"), without the margin
  calculator's answer time.
- An orders step keeps the engine's words for what it was for ("Reverse to Short: close the
  Long"; preview: "Close the Long").
- The decision at the open leaves out "Nothing new is sent until prices are fresh (up to 10
  seconds)"; the hidden note leaves out each strategy's cadence.
