$ErrorActionPreference = 'Stop'
$host.UI.RawUI.WindowTitle = 'Side Panel'
Add-Type -Path (Join-Path $PSScriptRoot 'Deck.cs') -ReferencedAssemblies 'System.Core', 'System.Web.Extensions', 'System.Drawing' -IgnoreWarnings
[SidePanel.Program]::Run($PSScriptRoot, $true)
