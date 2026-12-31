# AlgoTrade

Desktop app that follows TradingView strategy signals and trades synthetic futures on
NSE/BSE F&O through the XTS broker API, with paper trading first.

Status: features are built bottom to top (decision 0026): the walking skeleton (ALG-3), the
trading rules (ALG-4), Market Data with the daily instrument list and trading calendar (ALG-5),
client accounts with the daily broker login (ALG-6), which the app makes by itself for accounts that
log in with their key and secret, unless "Log in by itself" is off (ALG-25), strategies with their alert rows and the alert
address on your domain (ALG-7), and strategy runs on paper (ALG-8 part 8a): each run
follows one strategy's TradingView alerts on one instrument for one client account, and its
orders fill in that account's paper ledger at live prices. Their records (part 8b) are on
Positions, Orders, Trades and Trade history with the roll log; Logs and alerts (part 8c) keeps
every alert, shows each decision's whole chain and reads the app and audit logs. Live trading
(ALG-9 part 9a, decision 0037) sends a run's orders to the broker only after you turn on the
Live switch in the header and start or modify that run as Live, with 1 lot first; the app
matches each account's positions at the broker every minute and stops a run that differs.
Positions, Orders, Trades and Trade history show the live runs beside the paper ones, each with
its mode, and never add their money together (part 9b, decision 0039).
Runbook: `docs/runbooks/LIVE_TRADING.txt`; keep the Live switch off until the broker has said
whether a fixed IP address must be registered for API orders; every live order is a limit order, as NSE
permits no market orders from apps (decision 0048). A development build sends live orders only to the
pretend XTS on this computer. GitHub builds installers for Windows and Ubuntu from a version tag
(ALG-10, decision 0034); an installed copy runs its own PostgreSQL, which it starts when it opens and
stops on Quit.

Project rules and memory: `.agent/README.txt`. Decisions: `docs/decisions/`.

## Install the app

Installers come from the project's GitHub releases (a draft until it is published): the Windows
setup `AlgoTrade_<version>_x64-setup.exe` and the Ubuntu package `AlgoTrade_<version>_amd64.deb`,
with `SHA256SUMS.txt` to check a download. Install and update outside market hours (09:15 to 15:45
IST).

- Windows 10 or 11: run the setup. It is not signed yet, so SmartScreen says "Windows protected
  your PC": More info, then Run anyway. It installs for your Windows user only, without
  administrator rights, in `%LOCALAPPDATA%\AlgoTrade`, with a Start menu shortcut. If PostgreSQL
  needs Microsoft's Visual C++ runtime and the PC lacks it, the setup downloads it from Microsoft.
- Ubuntu 24.04 or Debian 13 and newer: `sudo apt install ./AlgoTrade_<version>_amd64.deb` (apt adds
  the system libraries the window and the tray need). Start it from the app menu or as `AlgoTrade`.

The first start takes 10 to 20 seconds longer: the app writes its settings, creates its own
database and starts it, then opens on the Dashboard, whose checklist leads the setup. Every later
start starts the database again; Quit (in the tray menu) stops it. Closing the window keeps the app
in the tray; opening the app again brings its window back.

- Where your data is: Windows `%APPDATA%\AlgoTrade`, Ubuntu `~/.local/share/AlgoTrade`. It holds
  `settings.toml`, `logs/` (the app log per IST day and the database's own logs in
  `logs/database/`), `instrument-lists/` and `database/` (the app's own PostgreSQL on 127.0.0.1, on
  the port in `settings.toml`, from 54330 up). Its two passwords are only in the computer's key
  store (Windows Credential Manager, or the Linux Secret Service), under "AlgoTrade Database".
- Update: Quit the app from its tray icon, then run the newer installer; your data stays, and the
  next start brings the database's tables up to date. The Windows setup will not go on while the
  app runs; it never closes it for you.
- Roll back: install the older version's installer (on Windows, uninstall first). This works when
  the newer version changed nothing in the database; otherwise the older app refuses to start (its
  Database line says a migration "was previously applied but is missing"), and only a backup would
  help (there is none yet).
- Uninstall: Windows Settings > Apps, or `sudo apt remove algo-trade`. The program goes; the data
  folder and the key store entries stay, and installing again uses them.

What to do when a start-up check fails, and how a release is made: `docs/runbooks/INSTALL_AND_RELEASE.txt`.

## Develop: install once

| Tool | Version (tested) | Used for |
| --- | --- | --- |
| Rust, through rustup | the one in `rust-toolchain.toml` (1.100) | engine and desktop shell |
| Node.js with npm | 26 (`.nvmrc`) | UI |
| just | 1.59 | the commands below |
| PostgreSQL | 18, on PATH or in `PG_BIN` | dev database |
| Tauri system libraries | see [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) | the window: WebKitGTK 4.1 on Linux, WebView2 on Windows |
| cargo-deny, gitleaks | 0.22, 8.30 | `just check` |
| cargo-about | 0.9 | only to build an installer on your PC (`docs/runbooks/INSTALL_AND_RELEASE.txt`) |
| tauri-driver, WebKitWebDriver | 2.2 (`cargo install tauri-driver --locked`), see [WebDriver](https://v2.tauri.app/develop/tests/webdriver/) | `just e2e` only |
| libayatana-appindicator3, libdbus-1 | the system's (Debian and Ubuntu: `libayatana-appindicator3-dev`, `libdbus-1-dev`) | Linux only: the tray icon (LGPL library, loaded at run time) and the check that the desktop shows tray icons |

On Windows, set `PG_BIN` to the PostgreSQL 18 `bin` folder if it is not on PATH. The
end-to-end test on Windows needs Microsoft Edge Driver of the same version as Edge.

## Run

    just setup      # UI packages, .env with random dev secrets, .dev/settings.toml
    just db-up      # dev PostgreSQL 18 in .dev/postgres on 127.0.0.1:54329
    just run        # the desktop app; UI changes reload at once
    just send-alert # in a second terminal: a DEMO NIFTY Long alert for the last minute
    just fake-xts   # a pretend XTS (Market Data, client account login, books and orders) on 127.0.0.1:18080
    just fake-acme  # a pretend certificate authority (made-up certificates) on 127.0.0.1:14000

`just send-alert --same` repeats the last alert (ignored as a duplicate), `--wrong-secret`
is rejected, `--side short|flat` changes the side, `--late` and `--early` send a late or an
unfinished candle. For a strategy added under Trading > Strategies (Ctrl+6),
`just send-alert --strategy "ADC TF" --secret` asks for its secret code (paste it after Copy);
every option is in `docs/alerts/ALERT_MESSAGE.txt`. `just db-down` stops the database.
`just fake-xts` prints the server address, key and secret to enter in the app under
Connections > Market Data, and the keys and made-up users for Connections > Client accounts:
"Log in" logs in at once with "Key and secret", or opens its pretend login page in the login
window with "Broker's login page"; Connections > Interactive API then
shows the account's margin and a made-up order book and positions (`just fake-xts --empty-book`
for none). Like the broker it was measured on, it takes at most 100 instruments in a subscription
request and refuses requests less than 10 seconds apart, so the strikes of an instrument picked just
after connecting all stream about 20 seconds later. On a computer without a key store,
set `key_store = "memory"` under `[market_data]`, `[accounts]`, `[strategies]` and
`[alert_address]` in `.dev/settings.toml` (the keys, codes, certificate keys and the day's
session are then forgotten when the app stops).

Strategy runs trade on paper: set the client account's paper money under Testing > Paper
trading, then start a run under Trading > New strategy run (Ctrl+9) and follow it on Running
strategies (Ctrl+8). A paper run needs Market Data and the account's login for today (the
broker's margin calculator is asked before anything opens; when it gives no figure the trade goes
ahead without the margin check, decision 0047); from 09:15 to 15:30 IST on a trading
day `just send-alert --strategy "ADC TF" --secret` makes it trade on the pretend XTS's prices,
which also answers the margin calculator with made-up figures. What the
runs hold, sent, filled and finished is under Trading > Positions, Orders and Trades, and
Records > Trade history (with the roll log); these screens only read. Records > Logs and alerts
keeps every alert the app raised (the bell in the header counts the ones not seen yet), shows a
day's decisions with each one's whole chain (any decision number in the app opens it), and reads
the app log and the audit log; the Live log button at the left of the status bar shows the app
log's newest lines as they are written. Settings shows how this copy works, with "Try an alert".
Closing the window keeps the app running in the tray; Quit there asks first while a run is not
stopped.

To try a live run in development, run it against `just fake-xts`: turn on live trading with the
PAPER switch in the header (type LIVE), set the client account's algo ID under Connections >
Client accounts (any made-up value, or "not needed"), and choose Mode Live on New strategy run.
Its orders go to the pretend XTS, which fills them at its made-up prices; Connections >
Interactive API shows them in its order book and the Position match card. A development build
sends nothing to any other server (the run's event log says so).

The alert receiver on this PC listens on 127.0.0.1:8442 (`just send-alert` sends there).
TradingView itself sends to the alert address on your own domain, set up under Connections >
TradingView alerts (Ctrl+7): the app gets its HTTPS certificate from Let's Encrypt. To try it
without a domain, run `just fake-acme`, set `acme_directory` under `[alert_address]` in
`.dev/settings.toml` to the address it prints, and use port 8443 on the Setup tab (its checks
come to that port); `--ca-file PATH` writes its certificate for `curl --cacert`.

`just xts-record` records a few minutes of your own XTS Market Data session on your PC (market
hours, app closed, the keys the app saved) into `.dev/recordings/`, with the key, secret and
session token removed; the file stays on your PC. See `docs/xts/XTS_MARKET_DATA_NOTES.txt`.

Development keeps everything in `.dev/` (settings, `logs/app.<IST date>.log`, the database
cluster) and the secrets in `.env`; git ignores both. Installed copies use the user data
folder named in `brand/brand.json` (Linux `~/.local/share/<folder>`, Windows
`%APPDATA%\<folder>`) and their own database (`[database] own_server = true`). Every setting is
described in `config/settings.example.toml`.

## Test and check

    just test       # Rust unit, property and integration tests (needs just db-up), UI tests
    just e2e        # quit the app from its tray icon first: only one copy runs at a time.
                    # Builds the app, starts it through tauri-driver: sends an alert and sees its
                    # row, sets up Market Data against the pretend XTS, opens Instruments,
                    # sees live prices on the Market Data screen and the header, runs Check now,
                    # adds a client account that logs in with its key and secret, then on
                    # the broker's page through the login window, and
                    # shows its margin, order book and positions on Interactive API, adds a
                    # strategy with an alert and sees messages counted on its row, sets
                    # up the alert address with a certificate from the pretend authority, and
                    # starts a paper run that holds both legs after a Long message (in market
                    # hours on a trading day), then stops new orders and squares off everything
    just check      # everything before a commit: format, lint, types, tests, build,
                    # licence and advisory checks, secret scan

Run `just check` before every commit. GitHub runs the same checks after every push, on Ubuntu
24.04 and Windows Server 2025 (`.github/workflows/checks.yml`, decision 0034); the commit shows a
green tick or a red cross. `just e2e` runs on your PC only.

## Make a release

On the owner's word: move the CHANGELOG's Unreleased notes under the new version, set the version
in `Cargo.toml`, commit, then tag and push (`git tag v0.1.0`, `git push origin v0.1.0`). GitHub runs
the checks, builds both installers, installs and starts each on a fresh machine, and makes a draft
release with the installers, `SHA256SUMS.txt` and the notes (`.github/workflows/installers.yml`).
Tags are never moved: a fix gets the next version. Details: `docs/runbooks/INSTALL_AND_RELEASE.txt`.

## Layout

    crates/domain    pure trading rules (no I/O); docs/rules/trading-rules.txt lists them
    crates/engine    settings, logging, database, alert receiver and its message checks,
                     the alert address on your domain (HTTPS listener, Let's Encrypt
                     certificate), strategies and their alert rows, decisions, audit, Market
                     Data, daily instrument list, trading calendar (calendar/<year>.toml),
                     client accounts, the daily broker login and the broker's margin, order
                     book and positions, strategy runs on paper and live (runs/: the runs
                     service, timers, cards, live.rs the live orders, broker.rs the match with
                     the broker; brokers/paper.rs: the paper ledger's fills; brokers/xts/
                     orders.rs: the broker's order calls)
    src-tauri        desktop shell: window, tray, start-up checks, the broker's login window,
                     commands for the UI; tauri.release.conf.json and windows/hooks.nsh make
                     the installers
    ui               Vite + React + shadcn (Base UI) screens, ported from PrimeRMS ui-new
    scripts/devtool  the Rust tool behind the just commands
    scripts/postgresql  the PostgreSQL the installers carry: its pinned version and checksums,
                     the Linux build from source and the Windows download
    scripts/notices  the Rust part of THIRD-PARTY-NOTICES.txt (cargo-about); ui/scripts/notices.mjs
                     puts the file together
    scripts/smoke    the installers' smoke tests (Ubuntu, Windows)
    .github          the Checks and Installers workflows and their two actions
    tests/scenarios  whole trading days replayed through the rules (scenario suite)
    tests/fake-xts   pretend XTS (Market Data, Interactive login and books, the margin calculator,
                     the order calls with faults) for development and tests
    tests/fake-acme  pretend certificate authority (ACME with the TLS-ALPN-01 check) for
                     development and tests
    brand            product name and logo: the only place the visible brand lives
    config           example settings
    docs             decisions, designs, the trading rule list, XTS notes (docs/xts) and the
                     alert message for the script author (docs/alerts)
    .agent           standard, project addendum, project memory, feature briefs

To rename the product, follow `brand/README.txt`.
