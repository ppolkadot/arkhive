[Setup]
AppId={{CBC73A17-0B39-443A-AC9E-4F4856B462CE}
AppName=Arkhive
AppVersion=1.3.1
AppPublisher=kyokopp
AppPublisherURL=https://github.com/ppolkadot/arkhive
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Arkhive
DefaultGroupName=Arkhive
UninstallDisplayIcon={app}\arkhive.ico
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
SourceDir=..
SetupIconFile=assets\icon.ico
LicenseFile=LICENSE
OutputDir=installer\Output
OutputBaseFilename=arkhive-setup-1.3.1
WizardStyle=modern
Compression=lzma2
SolidCompression=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[CustomMessages]
english.ClientComponent=Arkhive client
english.ServerComponent=Arkhive server and documents
english.FullInstall=Full installation
english.ClientOnly=Client only
english.CustomInstall=Custom installation
english.LaunchClient=Launch Arkhive
brazilianportuguese.ClientComponent=Cliente Arkhive
brazilianportuguese.ServerComponent=Servidor Arkhive e documentos
brazilianportuguese.FullInstall=Instalação completa
brazilianportuguese.ClientOnly=Apenas o cliente
brazilianportuguese.CustomInstall=Instalação personalizada
brazilianportuguese.LaunchClient=Abrir o Arkhive

[Types]
Name: "full"; Description: "{cm:FullInstall}"
Name: "clientonly"; Description: "{cm:ClientOnly}"
Name: "custom"; Description: "{cm:CustomInstall}"; Flags: iscustom

[Components]
Name: "client"; Description: "{cm:ClientComponent}"; Types: full clientonly custom; Flags: fixed
Name: "server"; Description: "{cm:ServerComponent}"; Types: full

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Components: client; Flags: unchecked

[Files]
Source: "target\x86_64-pc-windows-msvc\release\arkhive-client.exe"; DestDir: "{app}"; Components: client; Flags: ignoreversion
Source: "target\x86_64-pc-windows-msvc\release\arkhive-server.exe"; DestDir: "{app}"; Components: server; Flags: ignoreversion
Source: "target\x86_64-pc-windows-msvc\release\arkhive-certgen.exe"; DestDir: "{app}"; Components: server; Flags: ignoreversion
Source: "data\documents\*.md"; DestDir: "{app}\data\documents"; Components: server; Flags: ignoreversion onlyifdoesntexist; Check: ShouldSeedDocuments
Source: "data\users.json"; DestDir: "{app}\data"; Components: server; Flags: ignoreversion onlyifdoesntexist
Source: "config.example.json"; DestDir: "{app}"; DestName: "config.json"; Flags: ignoreversion onlyifdoesntexist
Source: "assets\icon.ico"; DestDir: "{app}"; DestName: "arkhive.ico"; Flags: ignoreversion

[Icons]
Name: "{group}\Arkhive"; Filename: "{app}\arkhive-client.exe"; WorkingDir: "{app}"; IconFilename: "{app}\arkhive.ico"; Components: client
Name: "{group}\Arkhive Server"; Filename: "{app}\arkhive-server.exe"; Parameters: "--config ""{app}\config.json"""; WorkingDir: "{app}"; IconFilename: "{app}\arkhive.ico"; Components: server
Name: "{autodesktop}\Arkhive"; Filename: "{app}\arkhive-client.exe"; WorkingDir: "{app}"; IconFilename: "{app}\arkhive.ico"; Components: client; Tasks: desktopicon

[Run]
Filename: "{app}\arkhive-certgen.exe"; Parameters: "--out ""{app}\certs"" --env-file ""{app}\.env"""; WorkingDir: "{app}"; Components: server; Flags: runhidden; Check: NeedsInitialCredentials
Filename: "{app}\arkhive-client.exe"; Description: "{cm:LaunchClient}"; WorkingDir: "{app}"; Components: client; Flags: nowait postinstall skipifsilent unchecked

[UninstallDelete]
Type: filesandordirs; Name: "{app}\certs"
Type: files; Name: "{app}\.env"

[Code]
var
  SeedDocuments: Boolean;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  SeedDocuments := not DirExists(ExpandConstant('{app}\data\documents'));
  Result := '';
end;

function ShouldSeedDocuments: Boolean;
begin
  Result := SeedDocuments;
end;

function NeedsInitialCredentials: Boolean;
begin
  Result := not FileExists(ExpandConstant('{app}\certs\server.pem')) or
    not FileExists(ExpandConstant('{app}\certs\server.key')) or
    not FileExists(ExpandConstant('{app}\.env'));
end;
