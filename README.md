<img src="assets/icon.svg" width="64" height="64" alt="">

# Arkhive

Arkhive is a local-first internal knowledge platform written in Rust. Its desktop client searches and reads Markdown documents from a server your team controls.

## Como executar

O Arkhive tem duas partes. O servidor guarda os documentos e o aplicativo faz as buscas. Abra sempre o servidor primeiro e deixe a janela dele aberta enquanto usa o aplicativo.

### Opção 1: instalador para Windows

1. Abra a página [Releases](https://github.com/ppolkadot/arkhive/releases/latest) e baixe o arquivo `arkhive-setup` da versão mais recente.
2. Execute o instalador. O arquivo não tem assinatura digital e o Windows pode exibir um aviso.
3. Escolha Instalação completa e conclua a instalação. Não é preciso ser administrador.
4. No menu Iniciar, abra Arkhive Server. Uma janela preta vai aparecer. Não feche essa janela.
5. No menu Iniciar, abra Arkhive.
6. Entre com uma das contas abaixo.

### Opção 2: pelo código fonte

Instale o Rust 1.99 ou mais recente com as ferramentas de build do Visual Studio (C++ e Windows SDK). Depois abra o PowerShell na pasta do projeto.

1. Prepare a configuração e os certificados. Isso só precisa ser feito uma vez.

```powershell
Copy-Item config.example.json config.json
cargo run -p certgen -- --out certs --env-file .env
```

2. Inicie o servidor e deixe essa janela aberta.

```powershell
cargo run -p server -- --config config.json
```

3. Abra outra janela do PowerShell na mesma pasta e inicie o aplicativo.

```powershell
cargo run -p client -- --config config.json
```

A primeira compilação pode levar alguns minutos.

### Contas de acesso

| Usuário | Senha | Acesso |
| --- | --- | --- |
| `staff` | `Arkhive@Staff2026` | Todos os documentos |
| `visitor` | `Arkhive@Visitor2026` | Apenas documentos públicos |

O botão Continuar como visitante abre uma sessão sem senha com acesso aos documentos públicos. Para bloquear novas sessões sem senha e invalidar as sessões desse tipo em andamento, defina `server.allow_guest` como `false` e reinicie o servidor. Para apenas ocultar o botão no aplicativo, use `client.allow_guest_button`.

Abra o menu de idioma na barra inferior para escolher Português, Inglês ou Reduzir movimento. A opção Reduzir movimento é salva neste computador.

### Como usar

Digite um termo na barra de busca, como `caixa` ou `ferias`. A busca aceita palavras sem acento e pequenos erros de digitação. Use as setas para escolher um resultado e Enter para abrir. Ctrl+K volta para a busca. O selo TLS 1.3 verificado na barra inferior indica que a conexão com o servidor está protegida.

Para ver a diferença entre as contas, busque `salarios`. A conta `staff` encontra o documento interno de faixas salariais. A conta `visitor` só encontra documentos públicos.

Use Todos ou um departamento para filtrar os resultados. Clique na estrela ao lado de um resultado ou no documento aberto para fixá-lo. Os documentos fixados aparecem primeiro na lista de recentes para a mesma conta e o mesmo servidor.

A equipe pode clicar em Novo documento ou em Editar documento. Informe título, departamento, marcadores, acesso e texto em Markdown. Alterne entre Escrever e Visualizar e clique em Salvar. Se outra pessoa salvar antes de você, recarregue o documento para abrir a versão atual. Copie as alterações que quiser reaproveitar antes de descartar o rascunho. Depois de alterar arquivos diretamente na pasta, clique em Recarregar. Se um arquivo for inválido, o servidor mantém o índice anterior.

### Administração e perfil

Para criar o primeiro administrador, configure `ARKHIVE_USERS` no `.env` do servidor. Use o formato `username:password:admin:Nome de exibição` entre aspas simples, com um usuário e uma senha privados. Reinicie o servidor e entre com essa conta. O papel `admin` inclui o acesso da equipe. As contas `staff` e `visitor` incluídas não têm permissão administrativa.

Abra Admin na barra inferior para criar contas, alterar nome, papel e permissões, desativar ou reativar contas e redefinir senhas. As contas do `.env` são gerenciadas nesse arquivo. Contas gerenciadas pelo aplicativo podem clicar no próprio nome para atualizar o perfil ou trocar a senha. A troca ou redefinição de senha e a desativação encerram as sessões anteriores.

### Problemas comuns

1. Desconectado na barra inferior: o servidor não está aberto. Abra Arkhive Server ou rode o passo 2 da opção 2 e tente de novo.
2. A janela do servidor fecha logo ao abrir: rode o certgen novamente (passo 1 da opção 2) ou reinstale com Instalação completa.
3. Nome de usuário ou senha incorretos: confira as maiúsculas da senha. Depois de muitas tentativas seguidas, espere um minuto.

Troque as senhas fornecidas antes de usar o sistema com documentos privados. O servidor exibe um aviso na inicialização se uma dessas senhas ainda estiver em uso. O aplicativo também mostra o aviso a administradores. Reinicie o servidor depois de trocar as senhas fornecidas para atualizar o aviso.

## Screenshots

![Arkhive em português com resultados de busca e um documento aberto](assets/screenshot-pt.png)

![Arkhive in English with search results and a document open](assets/screenshot.png)

## Features

Search titles, tags, departments and document text with accent folding and typo tolerance. Choose All or one department. Select the star in a result or an open document to pin it. Pins appear first in recent documents for the same account and server.

Staff can create and edit documents. Choose New document or Edit document, then enter the title, department, tags, access and Markdown body. Switch between Write and Preview before saving. If the file changed while you were editing, copy any changes you want to keep, then reload the latest revision. Use Reload after changing files on disk. If a file is invalid, the server keeps the previous index.

Use the language menu in the status bar to switch between English and Brazilian Portuguese or enable Reduce motion. The app saves the motion setting on this computer.

## Architecture

```mermaid
flowchart LR
    UI["Desktop client · egui"] <--> Net["Network thread"]
    Net <-->|TLS 1.3| Server["Axum server"]
    Server --> Auth["Authentication"]
    Auth --> Filter["RBAC filter"]
    Filter --> Index["In-memory document index"]
    Folder["Markdown documents folder"] <-->|Load, save and reload| Index
```

The server loads documents from `data/documents` at startup. Changes made in the app update the index when saved. The client sends API requests on a separate network thread.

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

Select Continue as guest to open a public session without a password. Set `server.allow_guest` to `false` and restart the server to block new and existing sessions of this type. Set `client.allow_guest_button` to `false` to hide the button in the app. Set `client.locale` to `"pt-BR"` or `"en-US"` to choose the starting language.

## Private documents and accounts

Create `private-data/` and set `server.documents_dir` to that directory. Add accounts to `ARKHIVE_USERS` in `.env` as `username:password:role:Display Name`, wrapped in single quotes. To drop the bundled logins, set `server.users_path` to `users.local.json` containing `[]`. Git ignores both paths and `.env`.

Replace the bundled passwords before real use. The server resolves relative paths against the config file's directory. It looks for `.env` beside the config file first and uses the working directory if that file is missing. Keep `.env` and private keys on the server.

## Administration and profile

Provision the first administrator in the server's `.env`. Set `ARKHIVE_USERS` to an entry in the form `username:password:admin:Display Name` wrapped in single quotes. Choose a private username and password, restart the server and sign in with that account. The `admin` role grants staff access and account management. The bundled `staff` and `visitor` logins have no admin permissions.

Open Admin in the status bar to create accounts, update display names and roles, change admin permissions, disable or enable accounts, and reset passwords. Accounts provisioned through `.env` are managed there. Sign in with an app-managed account and click your name in the status bar to change your display name or password. A password change, password reset or account disable revokes previous sessions.

The server warns at startup when a bundled password is still in use. Admins also see a dismissible warning in the app. Restart the server after rotating bundled passwords to refresh the warning.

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

The client verifies the server certificate using the configured local CA and connects over TLS 1.3. Session tokens are signed and expire. The server filters documents by role before listing or searching them. Requests for restricted and missing documents return the same HTTP 404 response. The server verifies passwords with Argon2id and rate limits sign-in and guest session requests by client IP. Password changes have a separate rate limit for each account. The server logs document views and account changes.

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

Setup keeps `config.json`, `.env`, and existing documents and accounts. Older documents may remain. Set `server.documents_dir` to a fresh folder for a clean set. After upgrading from 1.0.0, set `server.host` to `127.0.0.1` for local use. For LAN access, rerun certgen with the same `--host`.

Build the installer in PowerShell.

```powershell
.\installer\build.ps1
```

The build writes `arkhive-setup-1.2.0.exe` to `installer/Output`. The executable is unsigned, so Windows SmartScreen may warn.

## Running tests

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

Arkhive is available under the [MIT License](LICENSE).
