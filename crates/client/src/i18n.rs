use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use shared::Role;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    En,
    Pt,
}

impl Lang {
    pub fn from_locale(locale: Option<&str>) -> Self {
        if locale.is_some_and(|locale| locale.to_ascii_lowercase().starts_with("pt")) {
            Self::Pt
        } else {
            Self::En
        }
    }
}

macro_rules! translations {
    ($($key:ident => $en:literal, $pt:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Key { $($key,)* }

        impl Key {
            pub const ALL: &[Self] = &[$(Self::$key,)*];
        }

        pub fn t(lang: Lang, key: Key) -> &'static str {
            match (lang, key) {
                $((Lang::En, Key::$key) => $en, (Lang::Pt, Key::$key) => $pt,)*
            }
        }
    };
}

translations! {
    AppName => "Arkhive", "Arkhive";
    ServerUrl => "Server URL", "URL do servidor";
    Username => "Username", "Nome de usuário";
    Password => "Password", "Senha";
    SignIn => "Sign in", "Entrar";
    ContinueAsGuest => "Continue as guest", "Continuar como visitante";
    SignOut => "Sign out", "Sair";
    English => "EN", "EN";
    Portuguese => "PT", "PT";
    EnglishName => "English", "Inglês";
    PortugueseName => "Portuguese", "Português";
    Language => "Language and display", "Idioma e exibição";
    ReduceMotion => "Reduce motion", "Reduzir movimento";
    ReduceMotionHint => "Turns off fades and the spinning indicator", "Desativa transições e o indicador giratório";
    Search => "Search", "Buscar";
    SearchShortcut => "Ctrl+K", "Ctrl+K";
    Recent => "Recent documents", "Documentos recentes";
    Results => "Search results", "Resultados da busca";
    NoDocuments => "No documents available", "Nenhum documento disponível";
    NoResults => "No documents match your search", "Nenhum documento corresponde à busca";
    SelectDocument => "Select a document", "Selecione um documento";
    HintBrowse => "Browse results", "Navegar pelos resultados";
    HintOpen => "Open document", "Abrir documento";
    Loading => "Loading…", "Carregando…";
    Retry => "Retry", "Tentar novamente";
    Guest => "Guest", "Visitante";
    Staff => "Staff", "Equipe";
    VisitorAccount => "Visitor", "Visitante";
    StaffAccount => "Staff User", "Usuário da equipe";
    Internal => "Internal", "Interno";
    Public => "Public", "Público";
    Updated => "Updated", "Atualizado";
    Review => "Review", "Revisão";
    ReviewDate => "Review date", "Data de revisão";
    Overdue => "Overdue", "Vencida";
    CopyReference => "Copy reference", "Copiar referência";
    ReferenceCopied => "Reference copied", "Referência copiada";
    Print => "Print", "Imprimir";
    Attach => "Attach file", "Anexar arquivo";
    Files => "Attachments", "Anexos";
    SupportedFiles => "Supported files", "Arquivos aceitos";
    EmptyFiles => "No attachments", "Sem anexos";
    PublicAttachments => "Visitors can download these files.", "Visitantes podem baixar estes arquivos.";
    SaveAttachment => "Save as", "Salvar como";
    DeleteAttachment => "Delete", "Excluir";
    DeleteAttachmentNote => "This cannot be undone.", "Esta ação não pode ser desfeita.";
    UploadingFile => "Uploading", "Enviando";
    SavingFile => "Saving", "Salvando";
    DeletingFile => "Deleting", "Excluindo";
    WaitingForDialog => "Waiting for file dialog", "Aguardando a janela de arquivos";
    AttachmentUploaded => "File attached", "Arquivo anexado";
    AttachmentSaved => "File saved", "Arquivo salvo";
    AttachmentDeleted => "Attachment deleted", "Anexo excluído";
    AttachmentTooLarge => "Attachments can be up to 10 MiB", "Cada anexo pode ter até 10 MiB";
    AttachmentIo => "Could not read or save the file", "Não foi possível ler ou salvar o arquivo";
    PrintFailed => "Could not prepare the print page.", "Não foi possível preparar a página para impressão.";
    Verified => "TLS 1.3 verified", "TLS 1.3 verificado";
    NotSignedIn => "Not signed in", "Sessão não iniciada";
    OfflineRetrying => "Offline · retrying", "Desconectado · tentando novamente";
    RetryNow => "Retry now", "Tentar agora";
    Connecting => "Connecting…", "Conectando…";
    Online => "Online", "Conectado";
    Offline => "Offline", "Desconectado";
    InvalidCredentials => "Incorrect username or password.", "Nome de usuário ou senha incorretos.";
    Unauthorized => "You are not authorized to perform this action.", "Você não tem autorização para realizar esta ação.";
    SessionExpired => "Your session expired. Sign in again.", "Sua sessão expirou. Entre novamente.";
    NotFound => "Document not found.", "Documento não encontrado.";
    Forbidden => "You do not have permission for this action.", "Você não tem permissão para esta ação.";
    Conflict => "The request conflicts with current data.", "A solicitação entra em conflito com os dados atuais.";
    NewDocument => "New document", "Novo documento";
    NewShortcut => "Ctrl+N", "Ctrl+N";
    EditDocument => "Edit document", "Editar documento";
    EditShortcut => "Ctrl+E", "Ctrl+E";
    DocumentTitle => "Title", "Título";
    Department => "Department", "Departamento";
    Tags => "One tag per line", "Um marcador por linha";
    Access => "Access", "Acesso";
    Write => "Write", "Escrever";
    Preview => "Preview", "Visualizar";
    Markdown => "Markdown body", "Conteúdo em Markdown";
    DiscardQuestion => "Discard unsaved changes?", "Descartar alterações não salvas?";
    Discard => "Discard changes", "Descartar alterações";
    KeepEditing => "Keep editing", "Continuar editando";
    RevisionConflict => "This document changed on the server. Reload it to edit the latest revision.", "Este documento mudou no servidor. Recarregue para editar a versão mais recente.";
    ReloadDocument => "Reload document", "Recarregar documento";
    DocumentTaken => "A document with that ID already exists. Try a different title.", "Já existe um documento com esse identificador. Tente outro título.";
    PublicDocument => "Guest accounts can read public documents.", "Contas de visitante podem ler documentos públicos.";
    RequiredHint => "* Required", "* Obrigatório";
    Untitled => "Untitled", "Sem título";
    Monospace => "Monospace", "Monoespaçada";
    SaveShortcut => "Ctrl+S", "Ctrl+S";
    NewDepartment => "New department", "Novo departamento";
    DepartmentName => "Department name", "Nome do departamento";
    SelectDepartment => "Select a department", "Selecione um departamento";
    DateHelp => "YYYY-MM-DD or DD/MM/YYYY", "AAAA-MM-DD ou DD/MM/AAAA";
    TitleRequired => "Enter a title", "Informe um título";
    DepartmentRequired => "Choose or enter a department", "Escolha ou informe um departamento";
    DateInvalid => "Not a valid date. Use YYYY-MM-DD or DD/MM/YYYY", "Data inválida. Use AAAA-MM-DD ou DD/MM/AAAA";
    TooManyTags => "Use up to 20 tags", "Use até 20 marcadores";
    TagTooLong => "Each tag can have up to 40 characters", "Cada marcador pode ter até 40 caracteres";
    InternalDocument => "Guest accounts cannot read internal documents.", "Contas de visitante não leem documentos internos.";
    DocumentSize => "The document exceeds the 1 MiB request limit.", "O documento excede o limite de 1 MiB da solicitação.";
    DocumentSaved => "Document saved", "Documento salvo";
    Profile => "Profile", "Perfil";
    Users => "Manage accounts", "Gerenciar contas";
    NewUser => "New account", "Nova conta";
    DisplayName => "Display name", "Nome de exibição";
    Role => "Role", "Função";
    Admin => "Admin", "Admin";
    Disabled => "Disabled", "Desativada";
    Enabled => "Active", "Ativa";
    Managed => "Managed by server configuration", "Gerenciada pela configuração do servidor";
    InitialPassword => "Initial password", "Senha inicial";
    CurrentPassword => "Current password", "Senha atual";
    NewPassword => "New password", "Nova senha";
    ChangePassword => "Change password", "Alterar senha";
    ResetPassword => "Reset password", "Redefinir senha";
    PasswordChanged => "Password updated. Previous sessions were revoked.", "Senha atualizada. As sessões anteriores foram encerradas.";
    Save => "Save", "Salvar";
    Close => "Close", "Fechar";
    Edit => "Edit", "Editar";
    Saved => "Changes saved.", "Alterações salvas.";
    Create => "Create", "Criar";
    Cancel => "Cancel", "Cancelar";
    Dismiss => "Dismiss", "Dispensar";
    LastAdmin => "At least one active admin is required.", "É necessário manter pelo menos um administrador ativo.";
    DuplicateUser => "That username is already in use.", "Esse nome de usuário já está em uso.";
    DefaultPassword => "A bundled account still uses its default password.", "Uma conta incluída ainda usa a senha padrão.";
    NoAccounts => "No accounts", "Nenhuma conta";
    UsernameRules => "3 to 32 ASCII letters, digits, dots, hyphens or underscores", "3 a 32 letras ASCII, números, pontos, hífens ou sublinhados";
    NameRules => "1 to 60 characters", "1 a 60 caracteres";
    PasswordRules => "10 to 128 characters", "10 a 128 caracteres";
    UsernameInvalid => "Use 3 to 32 ASCII letters, digits, dots, hyphens or underscores, starting with a letter or digit", "Use de 3 a 32 letras ASCII, números, pontos, hífens ou sublinhados, começando com letra ou número";
    NameInvalid => "Enter a display name of 1 to 60 characters", "Informe um nome de exibição de 1 a 60 caracteres";
    PasswordLength => "Use a password of 10 to 128 characters", "Use uma senha de 10 a 128 caracteres";
    CurrentPasswordRequired => "Enter your current password", "Informe sua senha atual";
    UsernameRequired => "Enter your username", "Informe seu nome de usuário";
    PasswordRequired => "Enter your password", "Informe sua senha";
    Status => "Status", "Situação";
    Actions => "Actions", "Ações";
    ConfigBadge => "Config", "Config";
    Back => "Back", "Voltar";
    ShowPassword => "Show password", "Mostrar senha";
    HidePassword => "Hide password", "Ocultar senha";
    ServerLabel => "Server", "Servidor";
    ChangeServer => "Change", "Alterar";
    ServerHint => "HTTPS only, for example https://localhost:8443", "Somente HTTPS, por exemplo https://localhost:8443";
    DisableConfirm => "Disabling this account ends its active sessions.", "Desativar esta conta encerra as sessões ativas.";
    ResetConfirm => "Resetting the password ends this account's active sessions.", "Redefinir a senha encerra as sessões ativas desta conta.";
    AllDepartments => "All", "Todos";
    ReloadIndex => "Reload", "Recarregar";
    IndexReloaded => "Documents reloaded", "Documentos recarregados";
    Pin => "Pin document", "Fixar documento";
    Unpin => "Unpin document", "Desafixar documento";
    PinnedTip => "Pinned. Click to unpin", "Fixado. Clique para desafixar";
    Pinned => "Pinned", "Fixados";
    RecentGroup => "Recent", "Recentes";
    ClearSearch => "Clear search", "Limpar busca";
    SearchAllDepartments => "Search all departments", "Buscar em todos os departamentos";
    GuestPublicOnly => "Visitors see public documents only", "Visitantes veem apenas documentos públicos";
    MoreDepartments => "More", "Mais";
    PayloadTooLarge => "The request exceeds the size limit.", "A solicitação excede o limite de tamanho.";
    UnsupportedAttachmentType => "Unsupported file type. Use PNG, JPG, JPEG, PDF, TXT or CSV.", "Tipo de arquivo não aceito. Use PNG, JPG, JPEG, PDF, TXT ou CSV.";
    AttachmentLimitReached => "This document already has 10 attachments", "Este documento já tem 10 anexos";
    BadRequest => "The server rejected the request.", "O servidor rejeitou a solicitação.";
    RateLimited => "Too many requests. Try again in a moment.", "Muitas solicitações. Tente novamente em instantes.";
    ServerError => "The server could not complete the request.", "O servidor não conseguiu concluir a solicitação.";
    InvalidUrl => "Enter a server URL such as https://localhost:8443.", "Informe uma URL de servidor como https://localhost:8443.";
    HttpsRequired => "The server URL must use HTTPS.", "A URL do servidor deve usar HTTPS.";
    CaMissing => "CA certificate file not found.", "Arquivo do certificado da CA não encontrado.";
    CaInvalid => "The CA certificate file is unreadable or invalid.", "O arquivo do certificado da CA está ilegível ou é inválido.";
    ConfigRead => "Could not read the client configuration.", "Não foi possível ler a configuração do cliente.";
    ConfigInvalid => "The client configuration is invalid.", "A configuração do cliente é inválida.";
    TlsError => "Could not verify the server certificate or establish TLS 1.3.", "Não foi possível verificar o certificado do servidor ou estabelecer TLS 1.3.";
    ConnectionRefused => "The server refused the connection.", "O servidor recusou a conexão.";
    ConnectionFailed => "Could not connect to the server.", "Não foi possível conectar ao servidor.";
    Timeout => "The server took too long to respond.", "O servidor demorou demais para responder.";
    InvalidResponse => "The server returned an unexpected response.", "O servidor retornou uma resposta inesperada.";
    WorkerUnavailable => "Networking is unavailable. Restart Arkhive.", "A conexão de rede está indisponível. Reinicie o Arkhive.";
    DraftOffline => "The connection stopped. Copy your changes before restarting Arkhive.", "A conexão caiu. Copie suas alterações antes de reiniciar o Arkhive.";
}

pub(crate) fn account_name(lang: Lang, role: Role, name: &str) -> &str {
    let key = [
        (Role::Guest, Key::Guest),
        (Role::Guest, Key::VisitorAccount),
        (Role::Staff, Key::StaffAccount),
    ]
    .into_iter()
    .find_map(|(account_role, key)| {
        (role == account_role && name == t(Lang::En, key)).then_some(key)
    });
    key.map_or(name, |key| t(lang, key))
}

const PT_MONTHS: [&str; 12] = [
    "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
];

pub fn date(lang: Lang, date: NaiveDate) -> String {
    match lang {
        Lang::En => date.format("%b %-d, %Y").to_string(),
        Lang::Pt => format!(
            "{} {} {}",
            date.day(),
            PT_MONTHS[date.month0() as usize],
            date.year()
        ),
    }
}

/// Same as [`date`] without the year when it is the current one.
pub fn short_date(lang: Lang, value: NaiveDate, today: NaiveDate) -> String {
    if value.year() != today.year() {
        return date(lang, value);
    }
    match lang {
        Lang::En => value.format("%b %-d").to_string(),
        Lang::Pt => format!("{} {}", value.day(), PT_MONTHS[value.month0() as usize]),
    }
}

#[cfg(test)]
mod tests {
    use crate::i18n::{Key, Lang, account_name, date, short_date, t};
    use chrono::NaiveDate;
    use shared::Role;

    #[test]
    fn translations_cover_every_key() {
        for key in Key::ALL {
            for lang in [Lang::En, Lang::Pt] {
                assert!(!t(lang, *key).trim().is_empty(), "{lang:?} {key:?}");
            }
        }
    }

    #[test]
    fn portuguese_locale_variants_select_portuguese() {
        assert_eq!(Lang::from_locale(Some("pt-BR")), Lang::Pt);
        assert_eq!(Lang::from_locale(Some("pt_PT")), Lang::Pt);
        assert_eq!(Lang::from_locale(Some("en-US")), Lang::En);
        assert_eq!(Lang::from_locale(None), Lang::En);
    }

    #[test]
    fn formats_english_and_portuguese_dates() {
        let updated = NaiveDate::from_ymd_opt(2026, 9, 14).unwrap();
        assert_eq!(date(Lang::En, updated), "Sep 14, 2026");
        assert_eq!(date(Lang::Pt, updated), "14 set 2026");
    }

    #[test]
    fn short_dates_drop_only_the_current_year() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let this_year = NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let last_year = NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        assert_eq!(short_date(Lang::En, this_year, today), "Sep 4");
        assert_eq!(short_date(Lang::Pt, this_year, today), "4 set");
        assert_eq!(short_date(Lang::En, last_year, today), "Dec 31, 2025");
        assert_eq!(short_date(Lang::Pt, last_year, today), "31 dez 2025");
    }

    #[test]
    fn portuguese_status_translates_bundled_account_names() {
        assert_eq!(account_name(Lang::Pt, Role::Guest, "Guest"), "Visitante");
        assert_eq!(account_name(Lang::Pt, Role::Guest, "Visitor"), "Visitante");
        assert_eq!(
            account_name(Lang::Pt, Role::Staff, "Staff User"),
            "Usuário da equipe"
        );
        assert_eq!(
            account_name(Lang::Pt, Role::Staff, "Shift Lead"),
            "Shift Lead"
        );
        assert_eq!(
            account_name(Lang::En, Role::Staff, "Staff User"),
            "Staff User"
        );
    }
}
