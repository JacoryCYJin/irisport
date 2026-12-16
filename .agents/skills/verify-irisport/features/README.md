# Irisport verification map

This directory is the maintained source for verifying the user-facing behavior of Irisport. Read this index before driving the app, then use the matching feature file as the recipe.

## Baseline preconditions

- Run `bash .agents/skills/verify-irisport/scripts/verify-irisport.sh doctor` and confirm `hook_bin=ok`, `cargo`, and `node`/`npm` are present.
- Isolate CLI runs with `IRISPORT_HOME=/tmp/irisport-verify-<run-id>` (handled automatically by `verify-irisport.sh drive-hook`).
- Respect single-instance & port `1438` isolation: never kill or double-launch the Tauri desktop app if `scripts/dev.sh status` shows a running instance.

## Driving conventions

- Treat every command as literal and keep JSON payload quotes intact.
- Drive hook binaries through `verify-irisport.sh drive-hook <source> <payload-json> <run-id>`.
- Drive store/state/installer suites through `cargo test --manifest-path src-tauri/Cargo.toml` and `cargo test --manifest-path hook/Cargo.toml`.
- Keep all proof artifacts under `/tmp/irisport-proof-<run-id>/`; never remove proofs during `cleanup`.

## Proof and skip reporting

- Capture both the action (command + stdin payload) and the resulting side effects (stdout, exit code, inbox `.json` event record, or test/build output).
- If a GUI-only journey (menu bar click, live OS notification banner) cannot be driven headless without touching the user's live desktop session, report it explicitly as unverified UI rather than marking it passed via CLI tests.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the user-visible behavior, followed by four H2 sections in order:

1. `Sub-features`
2. `How to get to it (user POV)`
3. `Driving it with verify-irisport.sh`
4. `Gotchas`

## Features

- [Hook Lifecycle](./hook-lifecycle.md) covers all 12 source hook protocols, stdout contracts, and isolated inbox JSON writes.
- [Task Inbox and Read Sync](./task-inbox-and-read-sync.md) covers running, waiting, completed, failed, interrupted states, per-source read sync, and manual dismiss.
- [Quota Rings and Hover](./quota-rings-and-hover.md) covers 4-column ring/badge rendering, low-quota warning colors, and in-ring number hover vs detail popover.
- [Settings and Source Setup](./settings-and-source-setup.md) covers 3-language/theme switching, Beta badges, batch connect, and test notification triggers.
