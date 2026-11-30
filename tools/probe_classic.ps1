# Abre un binario original del modo clasico (Super PI, wPrime), vuelca el arbol de controles
# de las ventanas que crea y lo cierra. Sirve para escribir el lanzador oculto: dice que
# ventanas, menus y controles hay y como se llaman. No pulsa nada ni lanza ningun calculo.
#
#   powershell -ExecutionPolicy Bypass -File tools\probe_classic.ps1 -Exe ruta\programa.exe
#
# Solo ASCII: Windows PowerShell 5.1 lee los ficheros sin BOM como ANSI.
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [int]$WaitSeconds = 20
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

$automation = [System.Windows.Automation.AutomationElement]
$walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
$script:nodes = 0

function Get-TopLevelWindows {
    $list = @()
    $child = $walker.GetFirstChild($automation::RootElement)
    while ($null -ne $child) {
        $list += $child
        $child = $walker.GetNextSibling($child)
    }
    return $list
}

function Write-Element($element, [int]$depth) {
    if ($script:nodes -ge 800 -or $depth -gt 12) { return }
    $script:nodes++
    $indent = '  ' * $depth
    try {
        $c = $element.Current
        $handle = '{0:X}' -f $c.NativeWindowHandle
        Write-Output ("{0}[{1}] class='{2}' name='{3}' id='{4}' hwnd=0x{5} enabled={6} offscreen={7} rect={8}" -f `
            $indent, $c.ControlType.ProgrammaticName, $c.ClassName, $c.Name, $c.AutomationId, `
            $handle, $c.IsEnabled, $c.IsOffscreen, $c.BoundingRectangle)
    } catch {
        Write-Output ("{0}(elemento no disponible: {1})" -f $indent, $_.Exception.Message)
        return
    }
    try {
        $child = $walker.GetFirstChild($element)
        while ($null -ne $child) {
            Write-Element $child ($depth + 1)
            $child = $walker.GetNextSibling($child)
        }
    } catch {
        Write-Output ("{0}  (hijos no disponibles: {1})" -f $indent, $_.Exception.Message)
    }
}

$path = (Resolve-Path $Exe).Path
$folder = Split-Path $path
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = New-Object Security.Principal.WindowsPrincipal $identity
$admin = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Write-Output "exe: $path"
Write-Output ("sistema: {0} 64bit={1}" -f [Environment]::OSVersion.VersionString, [Environment]::Is64BitOperatingSystem)
Write-Output "powershell: $($PSVersionTable.PSVersion)"
Write-Output "administrador: $admin"
Write-Output ("sesion interactiva: {0}" -f [Environment]::UserInteractive)

$before = @{}
foreach ($window in Get-TopLevelWindows) {
    try { $before[$window.Current.NativeWindowHandle] = $true } catch { }
}
Write-Output "ventanas antes de lanzar: $($before.Count)"

$process = $null
$found = @()
try {
    $process = Start-Process -FilePath $path -WorkingDirectory $folder -PassThru
    Write-Output "pid: $($process.Id)"
    $deadline = (Get-Date).AddSeconds($WaitSeconds)
    while ((Get-Date) -lt $deadline -and $found.Count -eq 0) {
        Start-Sleep -Milliseconds 500
        foreach ($window in Get-TopLevelWindows) {
            try {
                if (-not $before.ContainsKey($window.Current.NativeWindowHandle)) { $found += $window }
            } catch { }
        }
        if ($process.HasExited -and $found.Count -eq 0) {
            Write-Output "el proceso termino solo con codigo $($process.ExitCode)"
            break
        }
    }

    # Unos segundos mas para que termine de dibujarse y aparezcan dialogos de inicio.
    Start-Sleep -Seconds 3
    $found = @()
    foreach ($window in Get-TopLevelWindows) {
        try {
            if (-not $before.ContainsKey($window.Current.NativeWindowHandle)) { $found += $window }
        } catch { }
    }
    Write-Output "ventanas nuevas: $($found.Count)"
    foreach ($window in $found) {
        $owner = 0
        try { $owner = $window.Current.ProcessId } catch { }
        $ownerPath = ''
        try { $ownerPath = (Get-Process -Id $owner).Path } catch { }
        Write-Output ''
        Write-Output "=== ventana del proceso $owner ($ownerPath) ==="
        Write-Element $window 0
    }
    Write-Output ''
    Write-Output "elementos volcados: $($script:nodes)"
} finally {
    # Cierra lo que se abrio: el proceso lanzado y los que cuelguen de la misma carpeta.
    $targets = @()
    if ($null -ne $process) { $targets += $process.Id }
    foreach ($window in $found) {
        try {
            $owner = $window.Current.ProcessId
            $ownerPath = (Get-Process -Id $owner).Path
            if ($ownerPath -and $ownerPath.StartsWith($folder, [StringComparison]::OrdinalIgnoreCase)) {
                $targets += $owner
            }
        } catch { }
    }
    foreach ($id in ($targets | Select-Object -Unique)) {
        try {
            Stop-Process -Id $id -Force -ErrorAction Stop
            Write-Output "proceso $id cerrado"
        } catch {
            Write-Output "proceso $id no se pudo cerrar: $($_.Exception.Message)"
        }
    }
}

if ($found.Count -eq 0) {
    Write-Output 'no aparecio ninguna ventana'
    exit 1
}
exit 0
