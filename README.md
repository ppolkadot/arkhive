<img src="assets/icon.svg" width="64" height="64" alt="Ícone do Arkhive">

# Arkhive

O Arkhive é uma plataforma de conhecimento interno escrita em Rust, projetada para uso local. O aplicativo de desktop permite buscar e ler documentos em Markdown armazenados em um servidor controlado pela sua equipe.

## Como executar

Inicie o servidor antes de abrir o aplicativo e deixe a janela do servidor aberta enquanto usa o Arkhive.

### Opção 1. Instalador para Windows

1. Abra a página de [versões do Arkhive](https://github.com/ppolkadot/arkhive/releases/latest) e baixe o arquivo `arkhive-setup` da versão mais recente.
2. Execute o instalador. Como o arquivo não tem assinatura digital, o Windows SmartScreen pode exibir um aviso.
3. Escolha Instalação completa e conclua a instalação. Você pode instalar sem permissões de administrador.
4. No menu Iniciar, abra Arkhive Server. Mantenha aberta a janela que aparecer.
5. No menu Iniciar, abra Arkhive.
6. Entre com uma das contas abaixo.

### Opção 2. Código-fonte

Instale o Rust 1.99 ou mais recente com Cargo e um vinculador nativo. No Windows, use a cadeia de ferramentas MSVC, as ferramentas de compilação C++ do Visual Studio e o Windows SDK. Abra o PowerShell na pasta do projeto.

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

Troque as senhas fornecidas antes de usar o sistema com documentos privados. O servidor emite um aviso na inicialização se uma conta ativa ainda usar uma dessas senhas. Administradores também veem um aviso no aplicativo e podem dispensá-lo.

### Como usar

Digite um termo como `caixa` ou `ferias`. A busca consulta títulos, marcadores, departamentos e o texto dos documentos. Ela ignora acentos e tolera pequenos erros de digitação. Por exemplo, `ferias` também encontra `férias`. O aplicativo exibe cada documento no idioma em que foi escrito.

Para ver a diferença entre as contas, busque `salarios`. A conta `staff` encontra o documento interno de faixas salariais. A conta `visitor` só encontra documentos públicos.

Use Todos ou escolha um departamento para filtrar os resultados. Clique na estrela ao lado de um resultado ou no documento aberto para fixá-lo. Os documentos fixados aparecem primeiro na lista de recentes da mesma conta e do mesmo servidor.

A equipe pode clicar em Novo documento ou Editar documento. Preencha título, departamento, marcadores, acesso e texto em Markdown. Alterne entre Escrever e Visualizar para conferir o conteúdo e clique em Salvar. Se outra pessoa salvar primeiro, copie as alterações que quiser reaproveitar antes de descartar o rascunho e recarregar a versão atual. Depois de alterar arquivos diretamente na pasta, clique em Recarregar. Se um arquivo for inválido, o servidor mantém o índice anterior.

A data de revisão é opcional. Use o formato YYYY-MM-DD ou deixe o campo vazio para remover a data. A lista de resultados e o documento aberto destacam as revisões vencidas.

Use Copiar referência para copiar o título e o identificador do documento. Use Imprimir para abrir uma página temporária no navegador padrão e imprimir pelo menu do navegador. O Arkhive limpa essas páginas ao iniciar e ao sair da conta.

A equipe pode usar Anexar arquivo para incluir PNG, JPG, JPEG, PDF, TXT e CSV. Cada documento aceita até 10 arquivos de até 10 MiB cada. Os anexos seguem o mesmo acesso do documento. Quem pode ler o documento pode baixar seus anexos com Salvar como. A equipe pode usar Excluir e confirmar a exclusão.

Abra o menu Idioma e exibição na barra inferior para escolher Português ou Inglês ou ativar Reduzir movimento. O aplicativo salva a preferência de movimento neste computador. Para escolher o idioma inicial, defina `client.locale` como `"pt-BR"` ou `"en-US"`.

O selo TLS 1.3 verificado na barra inferior indica que a conexão com o servidor está protegida.

### Atalhos de teclado

| Tecla | Ação |
| --- | --- |
| Ctrl+K | Move o foco para a busca |
| Seta para cima ou para baixo | Move a seleção nos resultados |
| Enter | Abre o documento selecionado ou envia o formulário de entrada |
| Esc | Limpa a consulta. Se ela estiver vazia, limpa a seleção |

### Problemas comuns

1. Se a barra inferior mostrar Desconectado, verifique se o servidor está aberto. Abra Arkhive Server ou siga o passo 2 da opção 2 e tente novamente.
2. Se a janela do servidor fechar logo ao abrir, execute o certgen novamente conforme o passo 1 da opção 2 ou reinstale com Instalação completa.
3. Se o aplicativo indicar que o nome de usuário ou a senha está incorreto, confira as letras maiúsculas da senha. Depois de muitas tentativas seguidas, espere um minuto.

## Capturas de tela

![Arkhive em português com resultados de busca e um documento aberto](assets/screenshot-pt.png)

![Arkhive em inglês com resultados de busca e um documento aberto](assets/screenshot.png)

## Arquitetura

```mermaid
flowchart LR
    UI["Aplicativo de desktop (egui)"] <--> Net["Thread de rede"]
    Net <-->|TLS 1.3| Server["Servidor Axum"]
    Server --> Auth["Autenticação"]
    Auth --> Filter["Filtro de acesso por papel (RBAC)"]
    Filter --> Index["Índice de documentos em memória"]
    Folder["Pasta de documentos em Markdown"] <-->|Carregar, salvar e recarregar| Index
```

O servidor carrega os documentos de `data/documents` na inicialização. Ao salvar um documento no aplicativo, o servidor atualiza o índice. O aplicativo envia as requisições à API em uma thread de rede separada.

## Documentos privados e contas

Crie `private-data/` e aponte `server.documents_dir` para essa pasta. Para adicionar contas, configure `ARKHIVE_USERS` em `.env` com entradas no formato `username:password:role:Display Name` entre aspas simples. Para remover as contas fornecidas, aponte `server.users_path` para `users.local.json` com o conteúdo `[]`. O Git ignora `private-data/`, `users.local.json` e `.env`.

O servidor resolve os caminhos relativos a partir da pasta do arquivo de configuração. Ele procura `.env` primeiro nessa pasta e recorre ao diretório de trabalho se o arquivo estiver ausente. Mantenha `.env` e as chaves privadas no servidor.

## Administração e perfil

Para criar o primeiro administrador, configure `ARKHIVE_USERS` no `.env` do servidor. Use o formato `username:password:admin:Nome de exibição` entre aspas simples, com um nome de usuário e uma senha privados. Reinicie o servidor e entre com essa conta. O papel `admin` concede acesso aos documentos da equipe e ao gerenciamento de contas. As contas `staff` e `visitor` fornecidas não têm permissão administrativa.

Abra Admin na barra inferior para criar contas, alterar nomes de exibição, papéis e permissões administrativas, desativar ou reativar contas e redefinir senhas. Gerencie as contas definidas em `.env` no próprio arquivo. Se sua conta é gerenciada pelo aplicativo, clique no seu nome na barra inferior para alterar seu nome de exibição ou sua senha. Trocar ou redefinir a senha, ou desativar a conta, encerra as sessões anteriores.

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

O aplicativo verifica o certificado do servidor usando a autoridade certificadora local (CA) configurada e se conecta por TLS 1.3. Os tokens de sessão têm assinatura e prazo de validade. O servidor filtra os documentos pelo papel da conta antes de listá-los ou realizar buscas. Documentos restritos e inexistentes retornam a mesma resposta HTTP 404.

O servidor verifica as senhas com Argon2id e limita, por IP do cliente, as tentativas de entrada e os pedidos de sessão como visitante. A troca de senha tem um limite separado por conta. O servidor registra a criação e a visualização de documentos, o acesso aos anexos para download e as alterações em contas.

## Instalador

O instalador é compatível com Windows x64. A instalação padrão inclui aplicativo, servidor e documentos. Se já houver um servidor disponível, escolha Apenas o cliente. Quando instala o servidor, o instalador gera o certificado e a chave secreta usada para assinar os tokens.

A atualização da versão 1.2.0 para a 1.3.0 preserva a configuração, as contas, os documentos, os anexos e as credenciais do servidor. Feche o aplicativo e pare o servidor antes de atualizar. Se estiver atualizando da versão 1.0.0, defina `server.host` como `127.0.0.1` para uso no próprio computador. Para acesso pela rede local, execute o certgen novamente com o mesmo `--host`.

### Cópia de segurança e restauração

Com o servidor parado, copie `config.json`, a pasta indicada por `server.documents_dir` com a subpasta `files/` e o arquivo indicado por `server.users_path`. Guarde a origem das credenciais usada pelo servidor. Copie o `.env` ou guarde em local seguro os valores de `ARKHIVE_TOKEN_SECRET` e `ARKHIVE_USERS` quando definidos no ambiente. Inclua o certificado TLS, a chave TLS e o certificado da autoridade certificadora usado pelo cliente. Alguns desses arquivos podem estar fora da pasta de instalação.

Para restaurar, copie os arquivos para uma pasta nova, recoloque as credenciais e verifique os caminhos em `config.json` antes de iniciar o servidor. Entre no aplicativo, faça uma busca e baixe um anexo para conferir a restauração. Faça a cópia antes de desinstalar. A desinstalação remove `certs/` e `.env` da pasta de instalação.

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
