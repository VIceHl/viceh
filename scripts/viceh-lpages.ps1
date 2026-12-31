#requires -Version 5.1

<#
.SYNOPSIS
Installs, checks, starts, blocks and removes the optional viceh-lpages helper (docs/large-pages.md).
.DESCRIPTION
The helper runs as SYSTEM. Read apps/pages/src/main.rs before you install it, and do not install it if you cannot judge the
code or do not trust it. VIceH runs in full without it.

Everything but -Action status needs a PowerShell started as administrator. The script changes two things only: the file
viceh-lpages.exe in Program Files\VIceH, and one scheduled task of the same name that has no trigger, so nothing starts it by itself.
.PARAMETER Action
status   shows what is installed and changes nothing (the default)
install  copies the helper you built and makes its task
start    lets the helper wait up to 3 minutes for one start of the game
block    keeps the helper from starting, whatever the launcher says; it stays installed
unblock  allows it again
remove   deletes the task and the file
.PARAMETER Exe
The helper you built. For install, and for status to compare it with the installed one.
.EXAMPLE
.\scripts\viceh-lpages.ps1 -Action install -Exe .\target\release\viceh-lpages.exe
#>
[CmdletBinding()]
param(
    [ValidateSet('status', 'install', 'start', 'block', 'unblock', 'remove')]
    [string]$Action = 'status',
    [string]$Exe = ''
)

$ErrorActionPreference = 'Stop'
$name = 'viceh-lpages'
$folder = Join-Path $env:ProgramFiles 'VIceH'
$installed = Join-Path $folder "$name.exe"

function Get-Task { Get-ScheduledTask -TaskPath '\' -TaskName $name -ErrorAction SilentlyContinue }

function Show-Status {
    $file = Test-Path -LiteralPath $installed
    "File:    $(if ($file) { $installed } else { 'not installed' })"
    if ($file) {
        $hash = (Get-FileHash -LiteralPath $installed -Algorithm SHA256).Hash
        "SHA-256: $hash"
        if ($Exe) { "Same as ${Exe}: $($hash -eq (Get-FileHash -LiteralPath $Exe -Algorithm SHA256).Hash)" }
        # Writing, deleting, or taking the file over: for Windows and administrators alone. Generic rights stand in the upper bits.
        $change = 0x000D0156 -bor 0x10000000 -bor 0x40000000
        $own = 'S-1-5-18', 'S-1-5-32-544', 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464', 'S-1-3-0'
        $others = foreach ($place in $folder, $installed) {
            (Get-Acl -LiteralPath $place).GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]) |
                Where-Object { $_.AccessControlType -eq 'Allow' -and ([int]$_.FileSystemRights -band $change) -and $_.IdentityReference.Value -notin $own } |
                ForEach-Object { "$place ($($_.IdentityReference.Value))" }
        }
        "Only administrators can change it: $(if ($others) { "NO, remove it: $($others -join ', ')" } else { 'yes' })"
    }
    # Windows shows a SYSTEM task to administrators only.
    $task = Get-Task
    if ($task) { "Task:    $(if ($task.State -eq 'Disabled') { 'blocked' } else { "allowed ($($task.State))" })" }
    elseif (Test-Administrator) { 'Task:    not installed' }
    else { 'Task:    not visible; ask again as administrator' }
}

function Test-Administrator {
    $me = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

if ($Action -ne 'status' -and -not (Test-Administrator)) { throw 'Start PowerShell as administrator for this.' }
if ($Action -in 'start', 'block', 'unblock' -and -not (Get-Task)) { throw 'The helper is not installed.' }

switch ($Action) {
    'install' {
        if (-not $Exe) { throw 'Name the helper you built with -Exe.' }
        $source = (Get-Item -LiteralPath $Exe).FullName
        $wanted = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
        New-Item -ItemType Directory -Force -Path $folder | Out-Null
        Stop-ScheduledTask -TaskPath '\' -TaskName $name -ErrorAction SilentlyContinue
        Copy-Item -LiteralPath $source -Destination $installed -Force
        if ((Get-FileHash -LiteralPath $installed -Algorithm SHA256).Hash -ne $wanted) { throw 'The copy differs from the file you named.' }
        $task = @{
            TaskName  = $name
            Action    = New-ScheduledTaskAction -Execute "`"$installed`""
            Principal = New-ScheduledTaskPrincipal -UserId 'S-1-5-18' -LogonType ServiceAccount -RunLevel Highest
            Settings  = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Minutes 5) -MultipleInstances IgnoreNew -AllowStartIfOnBatteries
        }
        Register-ScheduledTask @task -Force | Out-Null
    }
    'start' {
        if ((Get-Task).State -eq 'Disabled') { throw 'The helper is blocked. Allow it with -Action unblock.' }
        Start-ScheduledTask -TaskPath '\' -TaskName $name
        'Start the game within 3 minutes.'
    }
    'block' {
        Stop-ScheduledTask -TaskPath '\' -TaskName $name
        Disable-ScheduledTask -TaskPath '\' -TaskName $name | Out-Null
    }
    'unblock' { Enable-ScheduledTask -TaskPath '\' -TaskName $name | Out-Null }
    'remove' {
        if (Get-Task) {
            Stop-ScheduledTask -TaskPath '\' -TaskName $name
            Unregister-ScheduledTask -TaskPath '\' -TaskName $name -Confirm:$false
        }
        # A helper that was waiting takes a moment to end.
        for ($i = 0; (Test-Path -LiteralPath $installed) -and $i -lt 10; $i++) {
            Remove-Item -LiteralPath $installed -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $installed) { Start-Sleep -Milliseconds 300 }
        }
        if (Test-Path -LiteralPath $installed) { throw "Could not delete $installed." }
        if ((Test-Path -LiteralPath $folder) -and -not (Get-ChildItem -LiteralPath $folder -Force)) { Remove-Item -LiteralPath $folder }
    }
}
Show-Status
