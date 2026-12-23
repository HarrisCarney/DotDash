# -Quiet: started by Windows at sign-in, so don't open the setup page.
param([switch]$Quiet)
$ErrorActionPreference = 'Stop'
try {
  Add-Type -Path (Join-Path $PSScriptRoot 'Deck.cs'), (Join-Path $PSScriptRoot 'LocalName.cs'), (Join-Path $PSScriptRoot 'Tray.cs') -ReferencedAssemblies 'System.Core', 'System.Web.Extensions', 'System.Drawing', 'System.Windows.Forms' -IgnoreWarnings
  [Dotdash.Program]::Run($PSScriptRoot, -not $Quiet)
} catch {
  # There is no window to print to, so say it in a message box.
  Add-Type -AssemblyName System.Windows.Forms
  [void][System.Windows.Forms.MessageBox]::Show("Dotdash could not start.`n`n$($_.Exception.GetBaseException().Message)", 'Dotdash')
}
