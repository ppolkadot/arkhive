<img src="assets/icon.svg" width="64" height="64" alt="Ícone do Arkhive">

# Arkhive

Use o Arkhive para buscar e ler documentos internos. Os arquivos ficam em Markdown no servidor da sua equipe.

## Como executar

### Instalar no Windows

1. Baixe `arkhive-setup-1.3.0.exe` na [página da versão 1.3.0](https://github.com/ppolkadot/arkhive/releases/tag/v1.3.0).
2. Execute o instalador. Como o arquivo não tem assinatura digital, o Windows SmartScreen pode exibir um aviso.
3. Escolha Instalação completa e conclua a instalação. Você pode instalar sem permissões de administrador.
4. No menu Iniciar, abra Arkhive Server. Mantenha aberta a janela que aparecer.
5. No menu Iniciar, abra Arkhive.
6. Entre com uma das contas abaixo.

Se você instalou a versão 1.3.0, consulte o [guia daquela versão](https://github.com/ppolkadot/arkhive/blob/v1.3.0/README.md). Os passos abaixo descrevem o código-fonte atual.

### Executar pelo código-fonte

No Windows, use o Rust 1.99 ou mais recente com MSVC. Instale as ferramentas de C++ do Visual Studio e o Windows SDK. Abra o PowerShell na pasta do projeto.

1. Copie a configuração e gere os certificados e a chave secreta usada para assinar os tokens. Faça isso uma vez.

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

O botão Continuar como visitante abre uma sessão sem senha com acesso aos documentos públicos. Para bloquear novas sessões desse tipo e invalidar as que já estiverem em andamento, defina `server.allow_guest` como `false` e reinicie o servidor. Para ocultar o botão no aplicativo, defina `client.allow_guest_button` como `false`.

Troque as senhas padrão antes de guardar documentos privados. O servidor avisa na inicialização se uma conta ativa ainda usa uma dessas senhas. Administradores também veem o aviso no aplicativo.

### Como usar

Digite um termo como `caixa` ou `ferias`. A busca consulta títulos, marcadores, departamentos e o texto dos documentos. Ela ignora acentos e tolera pequenos erros de digitação. Por exemplo, `ferias` também encontra `férias`. O aplicativo exibe cada documento no idioma em que foi escrito.

Para ver a diferença entre as contas, busque `salarios`. A conta `staff` encontra o documento interno de faixas salariais. A conta `visitor` só encontra documentos públicos.

Use Todos ou escolha um departamento para filtrar os resultados. Clique na estrela ao lado de um resultado ou no documento aberto para fixá-lo. Os documentos fixados aparecem primeiro na lista de recentes da mesma conta e do mesmo servidor.

A equipe pode criar ou editar documentos em Markdown. Confira o texto em **Visualizar** e clique em **Salvar**. Se alguém salvar antes de você, copie o que quiser aproveitar e use **Recarregar documento**. Depois de alterar arquivos diretamente na pasta, clique em **Recarregar**. Se algum arquivo for inválido, o servidor mantém o índice anterior.

A data de revisão é opcional. Use o formato YYYY-MM-DD ou deixe o campo vazio para remover a data. A lista de resultados e o documento aberto destacam as revisões vencidas.

**Copiar referência** copia o título e o identificador do documento. **Imprimir** abre uma página temporária no navegador. O Arkhive remove as páginas da sessão quando você sai da conta ou fecha o aplicativo normalmente.

A equipe pode anexar arquivos PNG, JPG, JPEG, PDF, TXT e CSV. Cada documento aceita até 10 anexos, com até 10 MiB por arquivo. Quem tem acesso ao documento pode baixar um anexo com **Salvar como**. Para remover um anexo, clique em **Excluir** na lista de anexos e confirme em **Excluir** na janela que abrir.

Clique em **PT** ou **EN** ao lado da engrenagem na barra inferior para escolher o idioma ou ativar **Reduzir movimento**. O aplicativo salva a preferência de movimento neste computador. Para escolher o idioma inicial, defina `client.locale` como `"pt-BR"` ou `"en-US"`.

O selo TLS 1.3 verificado na barra inferior indica que a conexão com o servidor está protegida.

### Atalhos de teclado

| Tecla | Ação |
| --- | --- |
| Ctrl+K | Move o foco para a busca |
| Seta para cima ou para baixo | Move a seleção nos resultados |
| Enter | Abre o documento selecionado ou envia o formulário de entrada |
| Esc | Limpa o campo de busca. Se estiver vazio, limpa a seleção |
| Ctrl+N | Abre o editor para criar um documento (equipe) |
| Ctrl+E | Abre o documento atual no editor (equipe) |
| Ctrl+S | Salva o documento no editor |
| Page Up ou Page Down | Rola o documento aberto |
| Home ou End | Vai ao início ou ao fim do documento, exceto se o foco estiver no campo de busca com texto |
| Ctrl+Home ou Ctrl+End | Vai ao início ou ao fim do documento aberto |

### Problemas comuns

1. Se aparecer **Desconectado**, confira se o servidor está rodando. Abra **Arkhive Server** pelo menu Iniciar ou execute o comando do servidor no PowerShell.
2. Se o servidor fechar logo ao abrir, execute-o pelo PowerShell para ler a mensagem de erro. Se faltarem certificados, rode o gerador de certificados na pasta do servidor. Na instalação para Windows, use `.\arkhive-certgen.exe --out certs --env-file .env`.
3. Se o aplicativo indicar que o nome de usuário ou a senha está incorreto, confira as letras maiúsculas da senha. Depois de muitas tentativas seguidas, espere um minuto.

## Capturas de tela

As imagens mostram a interface do código-fonte atual. Veja as [capturas da versão 1.3.0](https://github.com/ppolkadot/arkhive/blob/v1.3.0/README.md#capturas-de-tela) no guia daquela versão.

![Arkhive em português com resultados de busca e um documento aberto](assets/screenshot-pt.png)

![Arkhive em inglês com resultados de busca e um documento aberto](assets/screenshot.png)

## Arquitetura

```mermaid
flowchart LR
    UI["Aplicativo de desktop (egui)"] <--> Net["Thread de rede"]
    Net <-->|TLS 1.3| Server["Servidor Axum"]
    Server --> Auth["Autenticação"]
    Auth --> Filter["Filtro de acesso por função (RBAC)"]
    Filter --> Index["Índice de documentos em memória"]
    Folder["Pasta de documentos em Markdown"] <-->|Carregar, salvar e recarregar| Index
```

O servidor carrega os documentos de `data/documents` na inicialização. Ao salvar um documento no aplicativo, o servidor atualiza o índice. O aplicativo envia as requisições à API em uma thread de rede separada.

## Documentos privados e contas

Crie `private-data/` e aponte `server.documents_dir` para essa pasta. Para adicionar contas pelo `.env`, use `username:password:role:Nome de exibição` em `ARKHIVE_USERS`. Separe as contas com `;` e coloque o valor inteiro entre aspas simples. Para remover as contas padrão, aponte `server.users_path` para `users.local.json` com o conteúdo `[]`. O Git ignora esses arquivos e pastas locais.

O servidor resolve os caminhos relativos a partir da pasta do arquivo de configuração. Ele procura `.env` primeiro nessa pasta e recorre ao diretório de trabalho se o arquivo estiver ausente. Mantenha `.env` e as chaves privadas no servidor.

## Administração e perfil

Para criar o primeiro administrador, configure `ARKHIVE_USERS` no `.env` do servidor. Use o formato `username:password:admin:Nome de exibição` entre aspas simples. Reinicie o servidor e entre com essa conta. A função `admin` dá acesso aos documentos da equipe e à administração de contas. As contas padrão `staff` e `visitor` não têm acesso administrativo.

Se você é administrador, clique no seu nome na barra inferior e escolha **Gerenciar contas**. Ali você pode criar contas, mudar a **Função**, redefinir senhas e desativar ou reativar contas. Edite as contas do `.env` no próprio arquivo. Se sua conta for gerenciada pelo aplicativo, clique no seu nome na barra inferior para alterar o nome de exibição ou a senha. Trocar ou redefinir a senha, ou desativar a conta, encerra as sessões anteriores.

## Como usar o aplicativo em outro computador

1. Na configuração do servidor, defina `server.host` como o IP do servidor na rede local. Permita conexões TCP de entrada da rede local na porta configurada.
2. Execute o certgen com `--host` definido como o endereço que os clientes usam. Substitua o IP abaixo pelo IP do servidor na rede local.

```powershell
cargo run -p certgen -- --out certs --env-file .env --host 192.168.1.20
```

3. Reinicie o servidor. Copie o certificado público `certs/ca.pem` para o computador cliente por um canal confiável e aponte `client.ca_path` para esse arquivo. Os caminhos relativos partem da pasta do arquivo de configuração do cliente.
4. Defina `client.server_url` como o endereço HTTPS do servidor com a porta configurada. Use o mesmo endereço informado ao certgen com `--host`.
5. Entre no aplicativo e confira se aparece o selo TLS 1.3 verificado.

## Segurança

O aplicativo verifica o certificado do servidor usando a autoridade certificadora local (CA) configurada e se conecta por TLS 1.3. Os tokens de sessão têm assinatura e prazo de validade. O servidor filtra os documentos pela função da conta antes de listá-los ou realizar buscas. Documentos restritos e inexistentes retornam a mesma resposta HTTP 404.

O servidor verifica as senhas com Argon2id e limita por IP as tentativas de login e de acesso como visitante. A troca de senha tem um limite por conta. Os registros incluem a criação, edição e visualização de documentos, as operações com anexos e as alterações em contas.

## Instalador

O instalador é compatível com Windows x64. A instalação padrão inclui aplicativo, servidor e documentos. Se já houver um servidor disponível, escolha Apenas o cliente. Quando instala o servidor, o instalador gera o certificado e a chave secreta usada para assinar os tokens.

A atualização da versão 1.2.0 para a 1.3.0 preserva a configuração, as contas, os documentos, os anexos e as credenciais do servidor. Feche o aplicativo e pare o servidor antes de atualizar. Se estiver atualizando da versão 1.0.0, defina `server.host` como `127.0.0.1` para uso no próprio computador. Para acesso pela rede local, execute o certgen novamente com o mesmo `--host`.

### Cópia de segurança e restauração

Pare o servidor antes de copiar `config.json`, a pasta indicada por `server.documents_dir` com a subpasta `files/` e o arquivo indicado por `server.users_path`. Guarde o `.env` em local seguro. Se o servidor usa variáveis de ambiente, guarde os valores de `ARKHIVE_TOKEN_SECRET` e `ARKHIVE_USERS`. Inclua o certificado TLS, a chave TLS e o certificado da autoridade certificadora usado pelo aplicativo. Confira os caminhos em `config.json` para localizar esses arquivos.

Para restaurar, copie os arquivos para uma pasta nova. Restaure o `.env` ou as variáveis de ambiente e confira os caminhos em `config.json` antes de iniciar o servidor. Entre no aplicativo, faça uma busca e baixe um anexo para conferir a restauração. Faça a cópia antes de desinstalar. A desinstalação remove `certs/` e `.env` da pasta de instalação.

### Como compilar o instalador

Além dos requisitos para compilar pelo código-fonte, você precisa de PowerShell e Inno Setup 6.3 ou mais recente com o arquivo de idioma Português do Brasil. Execute no PowerShell.

```powershell
.\installer\build.ps1
```

A compilação gera `arkhive-setup-1.3.0.exe` em `installer/Output`.

## Como executar os testes

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

## Licença

O Arkhive está disponível sob a [licença MIT](LICENSE).
