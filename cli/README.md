# 9router-rs CLI

Rust launcher for the 9router-rs server. Package `router9-rs-cli`, binary
`9router-rs`. Without a subcommand, the launcher finds the Rust server binary
`9router-rs`, forwards `--port`/`--host` and `DATA_DIR`, waits for HTTP to be
ready, then opens the dashboard unless `--no-browser` is given.
The `connect`, `show`, and `xai video` subcommands run without a local server.

## Build & run

Requires Rust. The server binary (`9router-rs` from the repo root) must already
be built and findable by the launcher (on `PATH` or next to the launcher).

```bash
cd cli
cargo build --release
./target/release/9router-rs                 # start server + open browser
./target/release/9router-rs --port 20228    # explicit port (default 20228)
./target/release/9router-rs --no-browser    # don't open a browser
./target/release/9router-rs connect         # wire up a CLI tool, no local server needed
./target/release/9router-rs show            # show connection info
```

Default port **20228**, default data dir **`~/.9router-rs`** — same as the server.
The launcher never reads `~/.9router`; pass `DATA_DIR` to reuse an old DB.

## Contract

- Server: `http://localhost:20228`, OpenAI-compatible API at `/v1`, dashboard at `/`.
- Data: `$DATA_DIR/db/data.sqlite` (SQLite), default `~/.9router-rs`.
- Env forwarded to the server: `PORT`, `HOSTNAME` (from `--host`), `DATA_DIR`,
  plus everything else from your shell environment.

## Notes

`cli/src/`, `cli/hooks/`, and `cli/scripts/` hold the launcher's Rust modules
(1:1 port of the upstream 9Router JS launcher). Don't change the port/env
contract above without checking `cli/src/cli/api/client.rs` and `cli/cli.rs`.
