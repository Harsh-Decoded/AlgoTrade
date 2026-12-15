TRADINGVIEW ALERTS SCREEN AND DASHBOARD SIGNAL: APPROVED PREVIEW
Version 1 | Approved 2026-12-15 by Smit (owner) | Task ALG-7 | Standard 17.0 | Decisions 0029, 0030

FILE
2026-12-15_v1_preview.html: the clickable preview the owner approved, saved unchanged inside a
page wrapper that supplies the light-theme colours the chat gave it (only its title and the
wrapper comment differ from the copy shown). Open it in a browser. Fonts load from a public CDN
and fall back to system fonts offline. Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-7_STRATEGIES_ALERT_MAPPING.txt with its three previews (the
Strategies screen in docs/design/screens/strategies, and this file's two) and PICK 1-26, on
2026-12-15 at 09:23 UTC ("Approve all (7a and 7b)").
The TradingView alerts screen belongs to part 7b; the Dashboard signal ("Alert receiver") is
built in part 7a in its "This PC only" form, and gains the address, certificate and sender
lines in part 7b.
States shown: Setup (Working, Not set up, Ready for the certificate, Getting the certificate,
Certificate failed, Renewal failing, Edit allowed senders); Received (Received, Alert details,
No alerts yet, Database down); Other (Dashboard signal). At 1366 x 768 and 1920 x 1080, dated
Tue 15 Dec 2026. All data in it is fake (address alerts.yourdomain.example, strategies ADC TF,
EMA Band and TREND 15, made-up counts, times and decision numbers). TradingView's four sender
addresses are the real ones TradingView publishes (checked 2026-12-15, decision 0030).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 7a (2026-12-15) built the Dashboard signal in its "This PC only" form; part 7b
(2026-12-15) built the screen and the rest of the signal. Compared at 1366 x 768 and 1920 x 1080
on a throwaway database with the in-memory key store, the pretend XTS and the pretend
certificate authority (tests/fake-acme, so "Issued by: Pretend CA"), the app's clock moved to the
preview's days, messages sent over HTTPS from TradingView's four addresses added to the build
container (screenshots and preview-above-built pairs with the ALG-7b report). States reached the
real way: Not set up; Ready (domain and port saved); Getting the certificate (a local relay held
the authority's check); Certificate failed (the check ran out of time); No message yet; Working;
Edit allowed senders; Received; Alert details; Database down (the database stopped); Renewal
failing (a 20-day certificate, the authority stopped, shown on Thu 31 Dec, as no 2027 holiday
file exists yet); the Dashboard signal (Receiving, Late, Certificate with its days left,
Refusing alerts). They match the preview, with these differences (known issue K-33):
- Text is a little larger than the preview's 13 px, as on every built screen, so some lines
  wrap (step details, the certificate's lines).
- The domain, port and sender inputs use the design system's grey fill; the Allowed senders
  dialog sits in the middle of the window, as every dialog of the app, and its note has a border
  instead of a grey fill.
- The certificate's "Valid" starts an hour before it was got (Let's Encrypt, and the pretend
  authority, backdate a certificate's start by an hour): 15:12 for one got at 16:12.
- Change is greyed while a certificate is being got (it would change what is being checked).
- The failed-check notice has an "Open TradingView alerts" button, as every notice that names a
  page.
- The Received card says "Today since" the day's first message (10:56 in the run), not 09:15.
- One message in full: the page behind is dimmed (the app's side panel); the message is shown
  one field to a line from the stored copy, fields in alphabetical order, the secret code's
  value as "[redacted]" (the mark the app log uses), not in TradingView's order with
  "(removed)"; the script version line shows only for a followed message.
- Decision numbers are not links yet (they open the decision when its screen exists).
- The status bar does not add "(this PC)" to an alert sent from this PC, and keeps the decision
  number after an alert (as since ALG-3).
- The Setup tab's last-message times follow the alert address's status, refreshed every 5 s, so
  they can trail a new message by up to 5 s (the Received tab and the Dashboard show it at once).
- The renewal notice says "This PC could not reach Let's Encrypt since ..." without the product
  name (brand rule, decision 0022); the preview said "AlgoTrade could not reach ...".
- With the database down: as on Strategies, the shell's banner and a "Not updating since ..."
  line, the page dimmed and every change greyed, instead of a red banner inside the page.
- Times, prices, counts and decision numbers are the run's; the LAN address is the container's
  (192.0.2.2); no client account was added, so the Broker light is grey; Market Data's prices
  went stale when the clock jumped.
Fixed after the comparison: the private key's lock stays beside its text when the line wraps;
a failing renewal's reason says only the cause ("could not reach Let's Encrypt from this PC
(connection refused)"), not the request's address and the system's error number; the status
bar keeps "certificate renewal failing" in amber after newer events while it lasts; a message
not followed has no "Script version: none" line.
