; Script de instalador Inno Setup para ReaderFast (Windows x64)
#ifndef AppVersion
  #define AppVersion "1.1.0"
#endif

[Setup]
AppId={{8E74A2C4-3B61-4F7D-A219-9D8C71E24F10}
AppName=ReaderFast
AppVersion={#AppVersion}
AppPublisher=LUISFTEC
AppPublisherURL=https://github.com/LUISFTEC/readerfast
AppSupportURL=https://github.com/LUISFTEC/readerfast/issues
DefaultDirName={localappdata}\Programs\ReaderFast
DefaultGroupName=ReaderFast
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
OutputDir=..\..\dist
OutputBaseFilename=ReaderFast-Setup-v{#AppVersion}-windows-x64
SetupIconFile=..\..\assets\icon.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\readerfast.exe

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "contextmenu"; Description: "Añadir «Leer con ReaderFast» al clic derecho en PDF, fotos y texto"; GroupDescription: "Integración con Windows"

[Files]
Source: "..\..\dist\win-bundle\readerfast.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\win-bundle\icon.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\win-bundle\piper\*"; DestDir: "{app}\piper"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\dist\win-bundle\browser-extension\*"; DestDir: "{app}\browser-extension"; Flags: ignoreversion recursesubdirs createallsubdirs

[Registry]
; Menú contextual «Leer con ReaderFast» en Windows Explorer (HKCU, sin administrador)
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.pdf\shell\ReaderFast"; ValueType: string; ValueName: ""; ValueData: "Leer con ReaderFast"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.pdf\shell\ReaderFast"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\icon.ico"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.pdf\shell\ReaderFast\command"; ValueType: string; ValueName: ""; ValueData: """{app}\readerfast.exe"" ""%1"""; Tasks: contextmenu

Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.txt\shell\ReaderFast"; ValueType: string; ValueName: ""; ValueData: "Leer con ReaderFast"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.txt\shell\ReaderFast"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\icon.ico"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.txt\shell\ReaderFast\command"; ValueType: string; ValueName: ""; ValueData: """{app}\readerfast.exe"" ""%1"""; Tasks: contextmenu

Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.md\shell\ReaderFast"; ValueType: string; ValueName: ""; ValueData: "Leer con ReaderFast"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.md\shell\ReaderFast"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\icon.ico"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.md\shell\ReaderFast\command"; ValueType: string; ValueName: ""; ValueData: """{app}\readerfast.exe"" ""%1"""; Tasks: contextmenu

Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.png\shell\ReaderFast"; ValueType: string; ValueName: ""; ValueData: "Leer con ReaderFast (OCR)"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.png\shell\ReaderFast"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\icon.ico"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.png\shell\ReaderFast\command"; ValueType: string; ValueName: ""; ValueData: """{app}\readerfast.exe"" ""%1"""; Tasks: contextmenu

Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.jpg\shell\ReaderFast"; ValueType: string; ValueName: ""; ValueData: "Leer con ReaderFast (OCR)"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.jpg\shell\ReaderFast"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\icon.ico"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.jpg\shell\ReaderFast\command"; ValueType: string; ValueName: ""; ValueData: """{app}\readerfast.exe"" ""%1"""; Tasks: contextmenu

Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.jpeg\shell\ReaderFast"; ValueType: string; ValueName: ""; ValueData: "Leer con ReaderFast (OCR)"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.jpeg\shell\ReaderFast"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\icon.ico"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\SystemFileAssociations\.jpeg\shell\ReaderFast\command"; ValueType: string; ValueName: ""; ValueData: """{app}\readerfast.exe"" ""%1"""; Tasks: contextmenu

[Icons]
Name: "{group}\ReaderFast"; Filename: "{app}\readerfast.exe"; IconFilename: "{app}\icon.ico"
Name: "{group}\Desinstalar ReaderFast"; Filename: "{uninstallexe}"
Name: "{autodesktop}\ReaderFast"; Filename: "{app}\readerfast.exe"; IconFilename: "{app}\icon.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\readerfast.exe"; Description: "Abrir ReaderFast ahora"; Flags: nowait postinstall skipifsilent
