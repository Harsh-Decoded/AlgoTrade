# Developer commands (standard 19.1). Run "just" to list them; README.md says what to install first.

set dotenv-load
set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# Development keeps its settings and logs in .dev/ (decision 0023, pick 6); installed copies use the user data folder.
export APP_DATA_DIR := justfile_directory() / ".dev"
# Where the Tauri command line finds the desktop crate and the UI.
export TAURI_APP_PATH := justfile_directory() / "src-tauri"
export TAURI_FRONTEND_PATH := justfile_directory() / "ui"

# List the commands
default:
    @just --list --unsorted

# First run after cloning: UI packages, .env with random dev secrets, .dev/settings.toml
setup:
    npm --prefix ui ci
    cargo run -q -p devtool -- setup

# Start the dev database: PostgreSQL 18 from PATH or PG_BIN, in .dev/postgres on 127.0.0.1:54329
db-up:
    cargo run -q -p devtool -- db-up

# Stop the dev database
db-down:
    cargo run -q -p devtool -- db-down

# Run the desktop app; UI changes reload at once
run:
    npm --prefix ui run tauri -- dev

# Post a test message to the running app (DEMO, NIFTY, the candle that just ended): [--strategy NAME] [--instrument CODE]
# [--side S] [--previous S] [--version V] [--candle-minutes N] [--early | --late | --same | --candle TIME]
# [--secret (paste the strategy's secret code) | --wrong-secret]
send-alert *ARGS:
    cargo run -q -p devtool -- send-alert {{ ARGS }}

# Start the pretend XTS Market Data server (made-up list and prices) on 127.0.0.1:18080: [--port N] [--tick-ms N]
fake-xts *ARGS:
    cargo run -q -p fake-xts -- {{ ARGS }}

# Start the pretend certificate authority (made-up certificates only) on 127.0.0.1:14000; its checks connect to the
# alert address's port on this PC. Set acme_directory in .dev/settings.toml to the address it prints:
# [--port N] [--check-port N] [--lifetime-days N] [--ca-file PATH (its own certificate, for curl --cacert)]
fake-acme *ARGS:
    cargo run -q -p fake-acme -- {{ ARGS }}

# Record a short XTS Market Data session for the developer, on your PC in market hours with the app closed (the
# recording stays in .dev/recordings/, with the key, secret and session token removed): --server URL [--minutes 5]
xts-record *ARGS:
    cargo run -q -p devtool -- xts-record {{ ARGS }}

# Unit, property and integration tests (the Rust integration tests need "just db-up"), then the UI tests
test:
    cargo test --workspace --no-fail-fast
    npm --prefix ui test

# End-to-end tests: build the app, the pretend XTS and the pretend certificate authority, start the app through
# tauri-driver, send an alert and see its row, then set up Market Data, a client account, a strategy and the alert
# address against the pretend servers, and run a strategy on paper (its fills in market hours; needs "just db-up")
e2e:
    npm --prefix ui run tauri -- build --debug --no-bundle
    cargo build -q -p fake-xts -p fake-acme
    node --test ui/e2e/app.e2e.mjs

# Every check before a commit, in the order of standard 16.1 (decision 0014); GitHub runs the same after every push (0034)
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    npm --prefix ui run lint
    npm --prefix ui run typecheck
    cargo test --workspace --no-fail-fast
    npm --prefix ui test
    npm --prefix ui run build
    cargo deny check licenses advisories bans sources
    npm --prefix ui run licences
    gitleaks git --redact --no-banner
    gitleaks dir --redact --no-banner .

# Make the app icons again from brand/mark.svg after a brand change
icons:
    cargo run -q -p devtool -- icons
