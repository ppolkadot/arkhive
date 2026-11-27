<img src="assets/icon.svg" width="64" height="64" alt="">

# Arkhive

Arkhive is a local-first internal knowledge platform written in Rust. Its desktop client searches and reads Markdown documents served from a machine your team controls.

## Screenshots

![Arkhive in English with search results and an internal document open](assets/screenshot.png)

![Arkhive in Brazilian Portuguese with search results and a document open](assets/screenshot-pt.png)

## Features

1. Search titles, tags, departments, and document text with accent folding and typo tolerance.
2. Browse recent documents and read Markdown in the desktop app.
3. Give guests access to public documents and staff access to the full collection.
4. Keep documents on disk and switch the client between English and Brazilian Portuguese.

## Architecture

```mermaid
flowchart LR
    UI["Desktop client · egui"] <--> Net["Network thread"]
    Net <-->|TLS 1.3| Server["Axum server"]
    Server --> Auth["Authentication"]
    Auth --> Filter["RBAC filter"]
    Filter --> Index["In-memory document index"]
    Folder["Markdown documents folder"] -->|Load on startup| Index
```

The server loads documents from `data/documents` at startup. Restart it after editing the collection. The client sends API requests on a separate network thread.

## Security model

1. The client and server use TLS 1.3 only. The client verifies the server certificate using the configured local CA.
2. Guest and staff sessions use signed, expiring tokens. Both roles can read public documents. Staff can also read internal documents.
3. The server filters documents by role before searching or listing them. Requests for restricted and missing documents return the same HTTP 404 response.
4. The server verifies passwords with Argon2id and rate limits sign-in and guest session requests by client IP.
5. The server reads its token secret and any extra test users from `.env`. Keep that file and both private keys on the server.

## Requirements

| Use | Requirements |
| --- | --- |
| Windows installer | x64 Windows |
| Build from source | Rust 1.99, Cargo, and a native linker. On Windows, use the MSVC toolchain and Windows SDK. |
| Build the installer | Windows PowerShell and Inno Setup 6.3 or later with the Brazilian Portuguese language file |

## Quick start

Run these commands in PowerShell from the project folder. On a new setup, certgen creates `.env` with a random token secret.

```powershell
Copy-Item config.example.json config.json
cargo run -p certgen -- --out certs --env-file .env
```

For manual setup, copy `.env.example` to `.env` and set `ARKHIVE_TOKEN_SECRET` to at least 32 random bytes encoded as hex or base64. Remove any `ARKHIVE_USERS` entries you do not need. You can add internal test users through `ARKHIVE_USERS` in `.env`. For manual setup, generate certificates with `cargo run -p certgen -- --out certs`.

For a LAN deployment, add `--host` with the address your clients will use. Replace the IP below with your server's LAN IP. Certgen keeps an existing CA and `.env` by default.

```powershell
cargo run -p certgen -- --out certs --env-file .env --host 192.168.1.20
```

Start the server. For local use only, set `server.host` to `127.0.0.1` in `config.json` before starting.

```powershell
cargo run -p server -- --config config.json
```

Open a second PowerShell window in the project folder and run the client.

```powershell
cargo run -p client -- --config config.json
```

### Demo account

| Username | Password | Role |
| --- | --- | --- |
| `demo` | `Arkhive@Demo2026` | Staff |

Select Continue as guest to read public documents without a password. Remove the bundled demo account from `data/users.json` before making your own internal documents available on a network.

## Use the client on another machine

1. Install the client. From a trusted copy of the server's `certs/ca.pem`, place the public CA certificate at `certs/ca.pem` next to the client configuration.
2. Set `client.server_url` in `config.json` to your server's HTTPS address and port. The address must match one supplied to certgen with `--host`. If the client remembers a different URL, update the URL on the sign-in screen too.
3. Keep `client.ca_path` relative to `config.json` or set it to an absolute path. On the server, allow incoming TCP connections on the configured port from your LAN.
4. Sign in and check for the TLS 1.3 verified badge.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Ctrl+K | Focus search |
| Up or Down | Move the selection in the result list |
| Enter | Open the selected document from search or submit the sign-in form |
| Escape | Clear the search query or clear the current selection when the query is already empty |

## Languages

Select EN for English or PT for Brazilian Portuguese in the status bar. Documents appear in the language in which they were written. Searching for `ferias` also finds `férias`.

## Installer

Download `arkhive-setup-1.0.0.exe` from [GitHub Releases](https://github.com/ppolkadot/arkhive/releases). The installer is unsigned, so Windows SmartScreen may warn.

The default installation includes the client, server, and company documents. Clear the server component when setting up a client for an existing server. To run a local installation, open Arkhive Server from the Start menu, then open Arkhive. Setup generates the server certificate and secret for you. After an upgrade, if you use a LAN address, rerun certgen with the same `--host` before starting the server.

To build the installer locally, run the build script from PowerShell.

```powershell
.\installer\build.ps1
```

The installer executable is written to `installer/Output`.

## Running tests

```powershell
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

## Project layout

| Path | Contents |
| --- | --- |
| `crates/client` | Native egui client and network worker |
| `crates/server` | Axum API, authentication, TLS, and document search |
| `crates/shared` | API paths and shared data types |
| `crates/certgen` | Local CA, server certificate, and token secret CLI |
| `data/documents` | Company documents with JSON front matter |
| `data/users.json` | Bundled account records with password hashes |
| `installer` | Windows installer and build script |

## License

Arkhive is available under the [MIT License](LICENSE).
