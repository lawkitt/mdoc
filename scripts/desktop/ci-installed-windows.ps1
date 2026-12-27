# CI only: never run an installer or capture the maintainer's desktop.
# Drives the installed app from outside (UI Automation, keys, the shell), so a
# release build needs no test hooks (#1492 decision 4).
[CmdletBinding()]
param(
    # The broken twin: the Vault disappears between the two launches, so the
    # document can't come back and the run must fail.
    [switch] $LoseVault,
    [ValidateRange(1, 120)]
    [int] $TimeoutSeconds = 60
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Installed desktop smoke requires a GitHub-hosted Windows runner.'
}
$profilePath = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'mdoc'
$vaultPath = Join-Path $profilePath 'vault-2'
$oldKey = Join-Path $profilePath 'cases/key.dpapi'
$recoveredKey = Join-Path $profilePath 'vault-key.dpapi'
$installDir = Join-Path $env:RUNNER_TEMP 'mdoc-installed-smoke'
$exe = Join-Path $installDir 'mdoc.exe'
$progId = 'io.github.lawkitt.mdoc.document'
$shim = Join-Path $installDir 'mdoc-mcp.exe'
$openWithTypes = 'md', 'markdown', 'mdown', 'txt', 'pdf', 'docx'
# Fictional: the whole first document, so Select All selects the name alone.
$name = 'Avery Novak'
$documentTitle = 'First document'
$secondTitle = 'Opened from Explorer'
# The app's own sample (workspace/sample.rs), fictional too. Its PERSON_1 is $sampleName.
$sampleHeading = '# Settlement agreement'
$sampleName = 'Ms Maya Bennett'
$neverSent = $name, 'Maya Bennett', 'Daniel Bennett', 'Priya Shah', 'Harrow', 'Larch Road'
$evidence = New-Item -ItemType Directory -Path installed-windows-evidence -Force
Start-Transcript -Path (Join-Path $evidence.FullName 'smoke.log')

Add-Type -Namespace Mdoc -Name Native -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct ShellInfo {
    public int cbSize; public uint fMask; public IntPtr hwnd;
    public string lpVerb; public string lpFile; public string lpParameters; public string lpDirectory;
    public int nShow; public IntPtr hInstApp; public IntPtr lpIDList;
    public string lpClass; public IntPtr hkeyClass; public uint dwHotKey; public IntPtr hIcon; public IntPtr hProcess;
}
[DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
static extern bool ShellExecuteExW(ref ShellInfo info);
[DllImport("user32.dll")]
public static extern bool SetForegroundWindow(IntPtr window);
[DllImport("user32.dll")]
public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")]
public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
// What Explorer runs for an app the user picks under Open with.
public static void OpenAs(string file, string progId) {
    var info = new ShellInfo { fMask = 0x1 | 0x400, lpFile = file, lpClass = progId, lpVerb = "open", nShow = 1 };
    info.cbSize = Marshal.SizeOf(info);
    if (!ShellExecuteExW(ref info)) throw new System.ComponentModel.Win32Exception();
}
'@

function Save-Screen([string] $name) {
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
        $bitmap.Save((Join-Path $evidence.FullName "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

function Run-Installer([string] $installer, [string] $arguments) {
    $process = Start-Process -FilePath $installer -ArgumentList $arguments -PassThru
    if (-not $process.WaitForExit(120000)) {
        $process.Kill($true)
        throw "Installer timed out: $installer"
    }
    if ($process.ExitCode -ne 0) { throw "Installer failed ($($process.ExitCode)): $installer" }
}

function Get-AppWindows {
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $script:app.Id)
    [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
        [System.Windows.Automation.TreeScope]::Children, $condition)
}

function Save-UiaEvidence([string] $name = 'uia') {
    $path = Join-Path $evidence.FullName "$name.txt"
    try {
        $lines = [System.Collections.Generic.List[string]]::new()
        if ($app) {
            foreach ($item in Get-AppWindows) {
                $state = $item.Current
                $lines.Add("Window: Name=$($state.Name) PID=$($state.ProcessId) Role=$($state.ControlType.ProgrammaticName) Offscreen=$($state.IsOffscreen) Bounds=$($state.BoundingRectangle)")
                foreach ($control in $item.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                    [System.Windows.Automation.Condition]::TrueCondition)) {
                    $lines.Add("  Role=$($control.Current.ControlType.ProgrammaticName) Name=$($control.Current.Name) Bounds=$($control.Current.BoundingRectangle)")
                }
            }
        }
        if ($lines.Count -eq 0) { $lines.Add('No UI Automation windows found for the launched process (or no process was launched).') }
        $lines | Out-File $path
    } catch {
        "UI Automation evidence unavailable: $_" | Out-File $path
    }
}

# Poll until $check gives something; a UI Automation element may vanish mid-read.
function Wait-For([string] $what, [scriptblock] $check, [int] $seconds = $TimeoutSeconds) {
    $deadline = [DateTime]::UtcNow.AddSeconds($seconds)
    do {
        if ($app -and $app.HasExited) { throw "Installed mdoc exited ($($app.ExitCode)) before $what." }
        $found = try { & $check } catch [System.Windows.Automation.ElementNotAvailableException] { $null }
        if ($found) { return $found }
        Start-Sleep -Milliseconds 300
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Installed mdoc: no $what within $seconds seconds."
}

# The first control whose name matches, in the main window or inside $within.
function Find-Control([string] $pattern, $type = $null, $within = $script:window) {
    foreach ($control in $within.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition)) {
        if ($control.Current.Name -match $pattern -and (-not $type -or $control.Current.ControlType -eq $type)) { return $control }
    }
}

function Show-Window {
    $handle = [IntPtr] $script:window.Current.NativeWindowHandle
    Wait-For 'mdoc in front' { [Mdoc.Native]::SetForegroundWindow($handle) | Out-Null; [Mdoc.Native]::GetForegroundWindow() -eq $handle } | Out-Null
}

function Send-Keys([string] $keys) {
    Show-Window
    [System.Windows.Forms.SendKeys]::SendWait($keys)
    Start-Sleep -Milliseconds 700
}

function Click-At([int] $x, [int] $y) {
    Show-Window
    [System.Windows.Forms.Cursor]::Position = [System.Drawing.Point]::new($x, $y)
    Start-Sleep -Milliseconds 200
    [Mdoc.Native]::mouse_event(0x2, 0, 0, 0, [IntPtr]::Zero)
    [Mdoc.Native]::mouse_event(0x4, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 700
}

function Click-Element($control) {
    $bounds = $control.Current.BoundingRectangle
    Click-At ($bounds.X + $bounds.Width / 2) ($bounds.Y + $bounds.Height / 2)
}

function Click-Control([string] $pattern, $type = $null, $within = $script:window) {
    Click-Element (Wait-For "control $pattern" { Find-Control $pattern $type $within })
}

# The page's lower left: no text, card or panel is there. Then keys go to the text.
function Click-Document {
    $bounds = $script:window.Current.BoundingRectangle
    Click-At ($bounds.X + 300) ($bounds.Bottom - 120)
}

# The open document's text as it is stored, by Copy text: the window shows the
# real names, and Ctrl+C copies what it shows.
function Assert-Text([string] $pattern, [string] $when) {
    try {
        Wait-For "text matching $pattern $when" {
            # A copy that does nothing must not pass on earlier text.
            [System.Windows.Forms.Clipboard]::SetText('mdoc smoke: nothing copied')
            Send-Keys '^+m'
            [System.Windows.Forms.Clipboard]::GetText() -match $pattern
        } | Out-Null
    } catch { throw "$_ Copied last: $([System.Windows.Forms.Clipboard]::GetText())" }
}

function Find-Dialog {
    $dialog = [System.Windows.Automation.OrCondition]::new(
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::IsDialogProperty, $true),
        [System.Windows.Automation.PropertyCondition]::new(
            [System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Window))
    $script:window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $dialog)
}

# Nothing may ask: one mdoc window, and no dialog in it.
function Assert-NothingAsked([string] $when) {
    $windows = @(Get-AppWindows | Where-Object { -not $_.Current.IsOffscreen })
    if ($windows.Count -ne 1) { throw "mdoc shows $($windows.Count) windows $when." }
    $asked = Find-Dialog
    if ($asked) { throw "mdoc asks $when`: $($asked.Current.Name)" }
    # The crash report and errors are notices, not dialogs.
    $notice = Find-Control '^(\d+ notices?|Close notices|Dismiss notice|Send…)$'
    if ($notice) { throw "mdoc shows a notice $when`: $($notice.Current.Name)" }
}

# A document's row in the sidebar: its title, then its kind and states.
function Find-Document([string] $title) {
    Find-Control "^(Active document: )?$title\n" ([System.Windows.Automation.ControlType]::TreeItem)
}

function Wait-Document([string] $title, [string] $when) {
    Wait-For "document `"$title`" $when" { Find-Document $title } | Out-Null
}

function Start-Mdoc([switch] $FirstRun) {
    # The Start menu entry, as a user launches it.
    Start-Process -FilePath $startEntry
    Attach-Mdoc 'the Start entry' -FirstRun:$FirstRun
}

# The mdoc that $from started, and its window. The first-run pages show on a
# -FirstRun only: a profile that hasn't been through them, with an empty Vault.
function Attach-Mdoc([string] $from, [switch] $FirstRun) {
    $script:app = Wait-For "process from $from" { Get-Process mdoc -ErrorAction SilentlyContinue | Select-Object -First 1 }
    $null = $script:app.Handle # keep ExitCode readable
    if ($script:app.Path -ne $exe) { throw "$from started $($script:app.Path), not $exe." }
    $script:window = Wait-For 'visible UI Automation main window titled mdoc' {
        foreach ($candidate in Get-AppWindows) {
            # A restored document's title comes first.
            $state = $candidate.Current
            if ($state.ControlType -eq [System.Windows.Automation.ControlType]::Window -and
                $state.Name -match '(^| — )mdoc$' -and -not $state.IsOffscreen -and
                $state.BoundingRectangle.Width -gt 100 -and $state.BoundingRectangle.Height -gt 100) { return $candidate }
        }
    }
    # Give the first frame time to present.
    Start-Sleep -Seconds 2
    if ($FirstRun) { Wait-For 'first-run page' { Find-Control '^Continue$' } | Out-Null }
    else {
        Wait-For "window content from $from" { Find-Control '^(Continue|Settings)$' } | Out-Null
        if (Find-Control '^Continue$') { throw "mdoc from $from shows the first-run pages again." }
    }
}

# The two first-run pages: what mdoc does, then the model, which stays out.
function Finish-FirstRun {
    Click-Control '^Continue$'
    Click-Control '^Continue without downloading$'
    Wait-For 'mdoc after the first-run pages' { Find-Control '^Settings$' } | Out-Null
}

# -Quit: by Ctrl+Q, as closing the window may keep mdoc in the tray.
function Stop-Mdoc([switch] $Quit) {
    if ($Quit) { Send-Keys '^q' }
    elseif (-not $app.CloseMainWindow()) { throw 'Could not request a clean main-window close.' }
    if (-not $app.WaitForExit(15000)) { throw 'Installed mdoc did not quit cleanly within 15 seconds.' }
    if ($app.ExitCode -ne 0) { throw "Installed mdoc quit with exit code $($app.ExitCode)." }
    $script:app = $null
}

# The name, the whole text, by its alias. Its number follows the sample's:
# there is one series for the whole Vault.
function Replace-Name {
    Click-Control '^Find names$'
    Assert-Text "^\s*$name\s*$" 'before replacing'
    Click-Document
    Send-Keys '^a'
    Send-Keys '^%p'
    Wait-For 'proposed replacement' { Find-Control '^Replace 1 name$' } | Out-Null
    Send-Keys '^{ENTER}'
    Assert-Text '^\s*PERSON_\d+\s*$' 'after replacing'
    $script:alias = [System.Windows.Forms.Clipboard]::GetText().Trim()
}

function Assert-NamesBack([string] $when) {
    Wait-Document $documentTitle $when
    Assert-Text "^\s*$alias\s*$" $when
    $panel = Wait-For "side panel button $when" { Find-Control '^(Show|Hide) Review, Replies and Notes$' }
    if ($panel.Current.Name -match '^Show') { Click-Control $panel.Current.Name }
    Wait-For "$name in `"$documentTitle`" $when" { Find-Control "^$name to $alias, 1 mentions, 1 applied" } | Out-Null
}

# One call by a test MCP client, through the shim Settings gave the AI app.
function Call-Connector([string] $tool, [hashtable] $arguments = @{}) {
    $never = $neverSent | ForEach-Object { '--never', $_ }
    $said = & python scripts/desktop/connector-client.py --shim $connector @never `
        --transcript (Join-Path $evidence.FullName 'connector.txt') $tool ($arguments | ConvertTo-Json -Compress)
    if ($LASTEXITCODE -ne 0) { throw "The test MCP client failed in $tool." }
    $said | ConvertFrom-Json
}

function Assert-Said($answer, [bool] $isError, [string] $pattern, [string] $call) {
    if ($answer.isError -ne $isError -or $answer.text -cnotmatch $pattern) { throw "$call answered: $($answer.text)" }
}

# What an earlier build kept: contents, sizes and times must never change.
function Get-OldProfile {
    $items = @(Get-Item (Join-Path $profilePath 'recents.json')) + @(Get-ChildItem (Join-Path $profilePath 'cases') -Recurse)
    ($items | Sort-Object FullName | ForEach-Object {
        if ($_.PSIsContainer) { "$($_.FullName)\" }
        else { "$($_.FullName) $($_.Length) $($_.LastWriteTimeUtc.Ticks) $((Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash)" }
    }) -join "`n"
}

function Assert-OldProfile([string] $when) {
    $now = Get-OldProfile
    if ($now -ne $before) { throw "The saved-cases folder changed $when.`nBefore:`n$before`nNow:`n$now" }
}

# A Vault key as its recovery key (mdoc-vault, recovery.rs): base32, no padding.
function Format-RecoveryKey([byte[]] $key) {
    $bits = -join ($key | ForEach-Object { [Convert]::ToString($_, 2).PadLeft(8, '0') })
    $bits = $bits.PadRight([Math]::Ceiling($bits.Length / 5) * 5, '0')
    -join ([regex]::Matches($bits, '.{5}') | ForEach-Object { 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'[[Convert]::ToInt32($_.Value, 2)] })
}

function Get-UninstallEntry {
    Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall', 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall', 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall' -ErrorAction SilentlyContinue |
        Get-ItemProperty | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'mdoc' }
}

function Get-StartEntries {
    @('Programs', 'CommonPrograms' | ForEach-Object {
        Get-ChildItem ([Environment]::GetFolderPath($_)) -Recurse -Filter 'mdoc.lnk' -ErrorAction SilentlyContinue
    })
}

$before = $null
$alias = $null
$app = $null
$window = $null
$passed = $false
$screenReady = $false
$installAttempted = $false
$started = [DateTime]::UtcNow
try {
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms, System.Security.Cryptography.ProtectedData
    if (-not [Environment]::UserInteractive) { throw 'No interactive desktop session.' }
    $screenReady = $true
    if (Test-Path -LiteralPath $profilePath) { throw "Fresh runner profile required: $profilePath already exists." }
    if (Get-Process mdoc -ErrorAction SilentlyContinue) { throw 'mdoc is already running.' }
    if (Test-Path -LiteralPath $installDir) { throw "Install directory already exists: $installDir" }
    $installers = @(Get-ChildItem dist/mdoc_*-setup.exe)
    if ($installers.Count -ne 1) { throw 'Expected exactly one NSIS installer in dist.' }
    $version = $installers[0].Name -replace '^mdoc_(.+)_x64-setup\.exe$', '$1'
    # /D must be last and unquoted (NSIS); use a separate installation directory.
    $installAttempted = $true
    Run-Installer $installers[0].FullName "/S /D=$installDir"
    $uninstaller = Join-Path $installDir 'uninstall.exe'
    if (-not (Test-Path -LiteralPath $exe) -or -not (Test-Path -LiteralPath $uninstaller)) {
        throw 'NSIS did not install mdoc.exe and uninstall.exe.'
    }
    # The AI connector's shim, beside mdoc.exe, where Settings points AI apps.
    if (-not (Test-Path -LiteralPath $shim)) {
        throw 'NSIS did not install mdoc-mcp.exe beside mdoc.exe.'
    }
    # The DOCX preview's fallback fonts ship beside mdoc.exe with their licences.
    foreach ($font in 'Carlito-Regular.ttf', 'Caladea-Regular.ttf', 'LiberationSans-Regular.ttf', 'Carlito-OFL.txt', 'Caladea-OFL.txt', 'Liberation-LICENSE.txt') {
        if (-not (Test-Path -LiteralPath (Join-Path $installDir "fonts\$font"))) { throw "NSIS did not install fonts\$font." }
    }
    Write-Host "Installed executable: $exe"
    Get-FileHash -Algorithm SHA256 -LiteralPath $exe | Format-List
    $entry = @(Get-UninstallEntry)
    if ($entry.Count -ne 1 -or $entry[0].DisplayVersion -ne $version) { throw "Installed apps lists version $($entry.DisplayVersion), not $version." }
    $startEntries = @(Get-StartEntries)
    if ($startEntries.Count -ne 1) { throw "Expected one Start menu entry, found $($startEntries.Count)." }
    $startEntry = $startEntries[0].FullName
    # Listed under Open with, never the default app.
    foreach ($type in $openWithTypes) {
        if ((Get-Item "Registry::HKEY_CLASSES_ROOT\.$type\OpenWithProgids").GetValueNames() -notcontains $progId) { throw "Open with does not list mdoc for .$type." }
        if ((Get-Item "Registry::HKEY_CLASSES_ROOT\.$type").GetValue('') -eq $progId) { throw "Installing made mdoc the default app for .$type." }
    }

    # UI Automation can't read About's version and the binary has no version
    # resource: the update check's User-Agent holds the same constant.
    if (-not [System.Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe)).Contains("mdoc/$version (")) {
        throw "mdoc.exe was not built as version $version."
    }

    # 1. A clean first launch, and a first document that asks nothing.
    Start-Mdoc -FirstRun
    Save-UiaEvidence 'first-launch'
    Save-Screen 'first-launch'
    Assert-NothingAsked 'at the first launch'
    Finish-FirstRun
    Save-UiaEvidence 'home'
    Save-Screen 'home'
    # The keyboard shortcuts are a dialog, so they prove that Find-Dialog sees one.
    Send-Keys '^/'
    Wait-For 'keyboard shortcuts dialog' { Find-Dialog } | Out-Null
    Send-Keys '{ESC}'
    Send-Keys '^,'
    Click-Control '^About$'
    Save-Screen 'about'
    Send-Keys '{ESC}'
    $documents = New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP 'mdoc-smoke-documents')
    $first = Join-Path $documents "$documentTitle.md"
    Set-Content -LiteralPath $first -Value $name -NoNewline
    [Mdoc.Native]::OpenAs($first, $progId)
    Wait-Document $documentTitle 'opened from the shell'
    Wait-For 'Vault key in cases/key.dpapi' { Test-Path -LiteralPath $oldKey -PathType Leaf } | Out-Null
    if (-not (Test-Path -LiteralPath $vaultPath -PathType Container)) { throw 'The first run made no Vault.' }
    Start-Sleep -Seconds 2
    Assert-NothingAsked 'with the first document'
    # With no model set up, the review starts empty and the name is marked by hand.
    Replace-Name
    Save-UiaEvidence 'first-document'
    Save-Screen 'first-document'
    Stop-Mdoc

    # 2. Quit and relaunch: the document and its names are back.
    if ($LoseVault) { Move-Item -LiteralPath $vaultPath -Destination (Join-Path $env:RUNNER_TEMP 'mdoc-lost-vault') }
    Start-Mdoc
    Save-UiaEvidence 'relaunch'
    Save-Screen 'relaunch'
    Assert-NamesBack 'after a relaunch'
    Assert-NothingAsked 'after a relaunch'
    Stop-Mdoc

    # 3. A profile from before the Vault, with saved cases and a key: its
    # first Vault uses that key. It never saw the first-run pages, so they
    # show, and a file that the shell opens meanwhile waits for their end.
    $scope = [System.Security.Cryptography.DataProtectionScope]::CurrentUser
    $recoveryKey = Format-RecoveryKey ([System.Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($oldKey), $null, $scope))
    $earlier = Join-Path $env:RUNNER_TEMP 'mdoc-earlier-profile'
    Move-Item -LiteralPath $profilePath -Destination $earlier
    $cases = Join-Path $profilePath 'cases'
    New-Item -ItemType Directory -Path (Join-Path $cases 'archive/2025') -Force | Out-Null
    [IO.File]::WriteAllBytes($oldKey, [System.Security.Cryptography.ProtectedData]::Protect([System.Security.Cryptography.RandomNumberGenerator]::GetBytes(32), $null, $scope))
    Set-Content -LiteralPath (Join-Path $cases 'user.lists') -Value 'An earlier build''s sealed lists (stand-in).'
    Set-Content -LiteralPath (Join-Path $cases 'archive/2025/notes.txt') -Value 'Kept by an earlier build.'
    Set-Content -LiteralPath (Join-Path $profilePath 'recents.json') -Value '{"files":[{"path":"/old/Lease.md","opened":1735776000,"pseudonymized":true}]}'
    @(Get-Item (Join-Path $profilePath 'recents.json')) + @(Get-ChildItem $cases -Recurse -File) | ForEach-Object { $_.LastWriteTimeUtc = [DateTime]::new(2025, 1, 2, 0, 0, 0, [DateTimeKind]::Utc) }
    $before = Get-OldProfile
    Start-Mdoc -FirstRun
    $second = Join-Path $documents "$secondTitle.docx"
    Copy-Item tests/fixtures/import/text.docx $second
    [Mdoc.Native]::OpenAs($second, $progId)
    Finish-FirstRun
    Wait-Document $secondTitle 'opened from the shell'
    Assert-Text '^# Fixture Document' 'opened from the shell'
    if (@(Get-Process mdoc | Where-Object { $_.MainWindowHandle -ne 0 }).Count -ne 1) { throw 'Opening a file left a second mdoc running.' }
    Save-UiaEvidence 'opened'
    Save-Screen 'opened'
    Stop-Mdoc
    if (-not (Test-Path -LiteralPath $vaultPath -PathType Container)) { throw 'The old profile got no Vault.' }
    if (Test-Path -LiteralPath $recoveredKey) { throw 'vault-key.dpapi was written with no recovery key.' }
    Assert-OldProfile 'after its first Vault'

    # 4. The first profile's Vault, as copied from another computer: its
    # recovery key opens it and goes to vault-key.dpapi beside it.
    Remove-Item -LiteralPath $vaultPath -Recurse
    Remove-Item -LiteralPath (Join-Path $profilePath 'session.json') -ErrorAction SilentlyContinue
    Copy-Item -LiteralPath (Join-Path $earlier 'vault-2') -Destination $vaultPath -Recurse
    Start-Mdoc
    $field = Wait-For 'recovery key field' { Find-Control '^Recovery key$' ([System.Windows.Automation.ControlType]::Edit) }
    Save-Screen 'recovery'
    $field.SetFocus()
    Send-Keys $recoveryKey
    Send-Keys '{ENTER}'
    Wait-For 'vault-key.dpapi beside the Vault' { Test-Path -LiteralPath $recoveredKey -PathType Leaf } | Out-Null
    Wait-Document $documentTitle 'opened by the recovery key'
    if (Find-Control '^Recovery key$' ([System.Windows.Automation.ControlType]::Edit)) { throw 'The recovery key opened the Vault and is still asked for.' }
    Click-Element (Find-Document $documentTitle)
    Assert-NamesBack 'after the recovery key'
    Stop-Mdoc

    # 5. The next launch asks nothing.
    Start-Mdoc
    Assert-NamesBack 'after the recovery key and a relaunch'
    Assert-NothingAsked 'after the recovery key and a relaunch'
    Assert-OldProfile 'after the recovery key'

    # 6. The AI connector: off until Settings turns it on, which adds the
    # installed shim to Claude Desktop (its folder stands for the app).
    $claude = New-Item -ItemType Directory -Path (Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'Claude')
    Send-Keys '^,'
    Click-Control '^AI connector$'
    Click-Control '^AI connector \(preview\)$'
    Click-Control '^Add to Claude Desktop$'
    Wait-For 'consent card' { Find-Control '^Cancel$' } | Out-Null
    Save-UiaEvidence 'connector-consent'
    Save-Screen 'connector-consent'
    if (Get-ChildItem $claude) { throw 'Claude Desktop was changed before the consent card was answered.' }
    Click-Control '^Add to Claude Desktop$'
    Wait-For 'Claude Desktop entry' { Find-Control '^Remove from Claude Desktop$' } | Out-Null
    Send-Keys '{ESC}'
    $claudeEntry = (Get-Content (Join-Path $claude 'claude_desktop_config.json') -Raw | ConvertFrom-Json).mcpServers.mdoc
    $connector = $claudeEntry.command
    if ($connector -ne $shim -or @($claudeEntry.args).Count -ne 0 -or $claudeEntry.PSObject.Properties['env']) {
        throw "Claude Desktop's entry is not the installed shim alone: $($claudeEntry | ConvertTo-Json -Compress)"
    }
    Stop-Mdoc -Quit

    # The shim starts mdoc. Nothing is shared, so it reads nothing.
    if (Get-Process mdoc -ErrorAction SilentlyContinue) { throw 'mdoc still runs before the connector starts it.' }
    Assert-Said (Call-Connector 'list_documents') $true '^No Project is shared' 'list_documents, nothing shared'
    Attach-Mdoc 'the connector'
    $launched = (Get-CimInstance Win32_Process -Filter "ProcessId=$($app.Id)").CommandLine
    if ($launched -notmatch '--mdoc-connector-launch') { throw "The connector started mdoc as: $launched" }
    Assert-Said (Call-Connector 'get_document' @{ doc_id = 'any' }) $true '^No Project is shared' 'get_document, nothing shared'
    $prompt = Wait-For 'share prompt' { Find-Control '^mdoc test client asked for documents$' }
    Save-UiaEvidence 'connector-share'
    Save-Screen 'connector-share'
    Click-Control '^Share$' $null $prompt
    Wait-For 'shared Project' { Find-Control '^Stop sharing\b' } | Out-Null

    # With no model only the sample is Ready: a name marked by hand counts as
    # no review (#1821). Aliases only: the client fails on any word of a name.
    $listed = Call-Connector 'list_documents'
    Assert-Said $listed $false '^\{"documents":' 'list_documents'
    $shared = @(($listed.text | ConvertFrom-Json).documents)
    if ($shared.Count -ne 1 -or $shared[0].label -cne ($sampleHeading -replace '^# ') -or $shared[0].state -ne 'ready') { throw "list_documents listed: $($listed.text)" }
    $read = Call-Connector 'get_document' @{ doc_id = $shared[0].doc_id }
    Assert-Said $read $false "\n---\s+$sampleHeading\s[\s\S]*\bPERSON_1\b" 'get_document'
    $reply = @{ kind = 'reply'; markdown = 'PERSON_1 signs on Monday.'; read = @($shared[0].doc_id) }
    Assert-Said (Call-Connector 'deliver_reply' $reply) $false '^Delivered to mdoc as a reply\. mdoc restored 1 value\.$' 'deliver_reply'

    # mdoc shows the reply with the name back.
    Click-Control '\b1 new from AI apps, open the newest$'
    Wait-For 'Reply page' { Find-Control '^Copy reply$' } | Out-Null
    Save-UiaEvidence 'connector-reply'
    Save-Screen 'connector-reply'
    [System.Windows.Forms.Clipboard]::SetText('mdoc smoke: nothing copied')
    Click-Control '^Copy reply$'
    Wait-For 'restored reply' { [System.Windows.Forms.Clipboard]::GetText() -match "^\s*$sampleName signs on Monday\.\s*$" } | Out-Null
    # Not shared any more, the same read is refused.
    Click-Control '^Stop sharing\b'
    Wait-For 'no shared Project' { -not (Find-Control '^Stop sharing\b') } | Out-Null
    Assert-Said (Call-Connector 'get_document' @{ doc_id = $shared[0].doc_id }) $true '^No Project is shared' 'get_document, sharing stopped'
    Stop-Mdoc -Quit
    Assert-OldProfile 'after the connector'
    $passed = $true
} catch {
    $_ | Format-List * -Force | Out-File (Join-Path $evidence.FullName 'failure.txt')
    Write-Host "Smoke failed: $_"
    throw
} finally {
    Write-Host "Ran for $([int]([DateTime]::UtcNow - $started).TotalSeconds) seconds."
    try {
        if (-not $passed) { Save-UiaEvidence }
        if (-not $passed -and $screenReady) { Save-Screen 'failure' }
    } catch {
        "Screen capture failed: $_" | Out-File (Join-Path $evidence.FullName 'capture-error.txt')
    } finally {
        try {
            # Forced termination is cleanup only; it can never make the smoke pass.
            # Any other mdoc, such as a second launch, would lock its file.
            Get-Process mdoc, mdoc-mcp -ErrorAction SilentlyContinue | ForEach-Object { $_.Kill($true); $_.WaitForExit() }
            $uninstaller = Join-Path $installDir 'uninstall.exe'
            if ($installAttempted -and (Test-Path -LiteralPath $uninstaller)) {
                # NSIS must preserve both DPAPI Vault keys across uninstall/reinstall.
                # Seed only after the app exits: dummy bytes are not a real key.
                $dummies = [System.Collections.Generic.List[string]]::new()
                try {
                    foreach ($key in $oldKey, $recoveredKey) {
                        if (-not (Test-Path -LiteralPath $key)) {
                            New-Item -ItemType Directory -Path (Split-Path $key) -Force | Out-Null
                            New-Item -ItemType File -Path $key -Value 'mdoc CI uninstall sentinel (not a DPAPI key)' | Out-Null
                            $dummies.Add($key)
                        }
                    }
                    $keys = (Get-FileHash -Algorithm SHA256 -LiteralPath $oldKey, $recoveredKey).Hash -join ' '
                    # _?= runs in place, so WaitForExit observes the real uninstaller.
                    Run-Installer $uninstaller "/S _?=$installDir"
                    foreach ($binary in 'mdoc.exe', 'mdoc-mcp.exe') {
                        if (Test-Path -LiteralPath (Join-Path $installDir $binary)) { throw "Uninstall left $binary installed." }
                    }
                    if (@(Get-StartEntries).Count -ne 0) { throw 'Uninstall left the Start menu entry.' }
                    if (Get-UninstallEntry) { throw 'Uninstall left mdoc under Installed apps.' }
                    foreach ($type in $openWithTypes) {
                        $openWith = Get-Item "Registry::HKEY_CLASSES_ROOT\.$type\OpenWithProgids" -ErrorAction SilentlyContinue
                        if ($openWith -and $openWith.GetValueNames() -contains $progId) { throw "Uninstall left mdoc under Open with for .$type." }
                    }
                    foreach ($class in $progId, 'Applications\mdoc.exe') {
                        if (Test-Path "Registry::HKEY_CLASSES_ROOT\$class") { throw "Uninstall left the $class registration." }
                    }
                    foreach ($key in $oldKey, $recoveredKey) {
                        if (-not (Test-Path -LiteralPath $key -PathType Leaf)) { throw "Uninstall deleted a Vault key ($key)." }
                    }
                    if ($keys -ne ((Get-FileHash -Algorithm SHA256 -LiteralPath $oldKey, $recoveredKey).Hash -join ' ')) { throw 'Uninstall changed a Vault key.' }
                    if ($passed) { Assert-OldProfile 'in the uninstall' }
                    'Uninstall preserved cases/key.dpapi and vault-key.dpapi.' | Tee-Object -FilePath (Join-Path $evidence.FullName 'vault-key.txt')
                    Write-Host 'Uninstall completed.'
                } finally {
                    # Never remove a key that was already present before seeding.
                    foreach ($key in $dummies) { if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key } }
                }
            }
        } catch {
            $_ | Format-List * -Force | Out-File (Join-Path $evidence.FullName 'cleanup-error.txt')
            Write-Host "Cleanup failed: $_"
            throw
        } finally { Stop-Transcript }
    }
}
