; Involvex Term per-user Inno Setup installer.
; Classic HKCU Explorer verbs match crates/session/src/explorer_menu.rs
; (CONTEXT_MENU_ROOTS + context_menu_command). Sparse MSIX registration for
; the Win11 top-level menu is best-effort; unsigned packages need Developer
; Mode or a trusted cert. Settings under ~/.involvex-term survive uninstall.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#ifndef SourceDir
  #define SourceDir "..\..\dist\installer\stage"
#endif

#ifndef OutputDir
  #define OutputDir "..\..\dist\installer"
#endif

#define AppName "Involvex Term"
#define AppPublisher "involvex"
#define AppExeName "involvex-term.exe"
#define SparsePackageName "dev.involvex.term.explorer"
#define SparseMsixName "InvolvexTermExplorerCommand.msix"

[Setup]
AppId={{B1F50BF0-8B1A-41D3-A8AF-BB46944B9E1E}}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename=involvex-term-Windows-{#AppVersion}-Setup
SetupIconFile=..\..\crates\desktop\resources\icon.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
UsePreviousAppDir=yes
ShowLanguageDialog=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\conpty.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\x64\OpenConsole.exe"; DestDir: "{app}\x64"; Flags: ignoreversion
Source: "{#SourceDir}\InvolvexTermExplorerCommand.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\{#SparseMsixName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

; Source of truth for these HKCU keys: crates/session/src/explorer_menu.rs
[Registry]
Root: HKCU; Subkey: "Software\Classes\Directory\shell\InvolvexTerm"; ValueType: string; ValueName: ""; ValueData: "Open in involvex-term"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\InvolvexTerm"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExeName}"",0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\InvolvexTerm\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" nt -d ""%V"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\InvolvexTerm"; ValueType: string; ValueName: ""; ValueData: "Open in involvex-term"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\InvolvexTerm"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExeName}"",0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\InvolvexTerm\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" nt -d ""%V"""; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Drive\shell\InvolvexTerm"; ValueType: string; ValueName: ""; ValueData: "Open in involvex-term"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Drive\shell\InvolvexTerm"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExeName}"",0"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Drive\shell\InvolvexTerm\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" nt -d ""%V"""; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
function RunPowerShell(const Script: String): Boolean;
var
  ResultCode: Integer;
begin
  Result := Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "' + Script + '"',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function SparseRemoveScript: String;
begin
  Result := 'try { $p = Get-AppxPackage -Name ''' + '{#SparsePackageName}' + '''; if ($p) { Remove-AppxPackage -Package $p.PackageFullName -ErrorAction SilentlyContinue } } catch { }';
end;

function SparseRegisterScript: String;
var
  MsixPath: String;
  InstallDir: String;
begin
  MsixPath := ExpandConstant('{app}\{#SparseMsixName}');
  InstallDir := ExpandConstant('{app}');
  Result :=
    'try { $p = Get-AppxPackage -Name ''' + '{#SparsePackageName}' + '''; ' +
    'if ($p) { Remove-AppxPackage -Package $p.PackageFullName -ErrorAction SilentlyContinue }; ' +
    'Add-AppxPackage -Path ''' + MsixPath + ''' -ExternalLocation ''' + InstallDir + ''' -ErrorAction SilentlyContinue } catch { }';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if FileExists(ExpandConstant('{app}\{#SparseMsixName}')) then
    begin
      { Best-effort Win11 top-level menu; classic HKCU verbs already written. }
      RunPowerShell(SparseRegisterScript);
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    RunPowerShell(SparseRemoveScript);
  end;
end;
