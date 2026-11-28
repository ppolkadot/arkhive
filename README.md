<img src="assets/icon.svg" width="64" height="64" alt="">

# Arkhive

Arkhive is a local-first internal knowledge platform written in Rust. Its desktop client searches and reads Markdown documents from a server your team controls.

## Início rápido

No PowerShell, abra a pasta do projeto e execute os comandos abaixo. O servidor escuta em `127.0.0.1` por padrão. O certgen cria os certificados e grava o segredo em `.env`.

```powershell
Copy-Item config.example.json config.json
cargo run -p certgen -- --out certs --env-file .env
cargo run -p server -- --config config.json
```

Abra outro PowerShell na mesma pasta e inicie o cliente.

```powershell
cargo run -p client -- --config config.json
```

Selecione PT na barra inferior. A conta `staff`, com a senha `Arkhive@Staff2026`, acessa a coleção inteira. A conta `visitor`, com a senha `Arkhive@Visitor2026`, acessa apenas documentos públicos. O botão Continuar como visitante abre uma sessão pública sem senha.

Troque as senhas fornecidas antes de usar o sistema com documentos privados.

## Screenshots

![Arkhive em português com resultados de busca e um documento aberto](assets/screenshot-pt.png)

![Arkhive in English with search results and a document open](assets/screenshot.png)

## Features

1. Search titles, tags, departments and document text with accent folding and typo tolerance.
2. Browse recent documents and read Markdown in the desktop app.
3. Give visitors access to public documents and staff access to the full collection.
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

## Requirements

The installer supports x64 Windows. Building from source requires Rust 1.99, Cargo and a native linker. Use the MSVC toolchain and Windows SDK on Windows. Building the installer also requires PowerShell and Inno Setup 6.3 or later with the Brazilian Portuguese language file.

## Quick start

In PowerShell, open the project folder. Copy the configuration, generate the certificates and token secret, then start the server.

```powershell
Copy-Item config.example.json config.json
cargo run -p certgen -- --out certs --env-file .env
cargo run -p server -- --config config.json
```

Open a second PowerShell window in the same folder and start the client.

```powershell
cargo run -p client -- --config config.json
```

| Username | Password | Access |
| --- | --- | --- |
| `staff` | `Arkhive@Staff2026` | All documents |
| `visitor` | `Arkhive@Visitor2026` | Public documents |

Select Continue as guest to open a public session without a password. Set `client.allow_guest_button` to `false` to hide that button. The server still offers guest sessions for public documents. Set `client.locale` to `"pt-BR"` or `"en-US"` to choose the starting language.

## Private documents and accounts

Create `private-data/` and set `server.documents_dir` to that directory. Add accounts to `ARKHIVE_USERS` in `.env` as `username:password:role:Display Name`, wrapped in single quotes. To drop the bundled logins, set `server.users_path` to `users.local.json` containing `[]`. Git ignores both paths and `.env`.

Replace the bundled passwords before real use. The server resolves relative paths against the config file's directory. It looks for `.env` beside the config file first and uses the working directory if that file is missing. Keep `.env` and private keys on the server.

## Use the client on another machine

1. Set `server.host` in the server configuration to its LAN IP. Allow incoming TCP connections on the configured port from your LAN.
2. Run certgen with `--host` set to the address your clients use. Replace the IP below with the server's LAN IP.

```powershell
cargo run -p certgen -- --out certs --env-file .env --host 192.168.1.20
```

3. Restart the server. Copy the public certificate `certs/ca.pem` to the client over a trusted channel and point `client.ca_path` to it. Relative paths are resolved from the client configuration.
4. Set `client.server_url` to the server's HTTPS address and port. Use the address supplied to certgen with `--host`.
5. Sign in and check for the TLS 1.3 verified badge.

## Security

The client verifies the server certificate using the configured local CA and connects over TLS 1.3. Session tokens are signed and expire. The server filters documents by role before listing or searching them. Requests for restricted and missing documents return the same HTTP 404 response. The server verifies passwords with Argon2id and rate limits sign-in and guest session requests by client IP.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Ctrl+K | Focus search |
| Up or Down | Move the selection in the results |
| Enter | Open the selected document or submit the sign-in form |
| Escape | Clear the query or, if it is already empty, clear the selection |

Documents appear in the language in which they were written. Searching for `ferias` also finds `férias`.

## Installer

The default installation includes the client, server and documents. Choose Client only if a server is already available. For local use, open Arkhive Server from the Start menu, then open Arkhive. Setup generates the server certificate and secret.

Setup keeps `config.json` and `.env` and replaces the bundled documents and `data/users.json`. After upgrading from 1.0.0, set `server.host` to `127.0.0.1` for local use. For LAN access, rerun certgen with the same `--host`.

Build the installer in PowerShell.

```powershell
.\installer\build.ps1
```

The build writes `arkhive-setup-1.1.0.exe` to `installer/Output`. The executable is unsigned, so Windows SmartScreen may warn.

## Running tests

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

Arkhive is available under the [MIT License](LICENSE).
