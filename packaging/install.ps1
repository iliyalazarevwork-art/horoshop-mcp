# Installs or updates horoshop-mcp on Windows:
#
#   irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
#
# It takes the program from the latest release and puts it into
# %LOCALAPPDATA%\Programs\horoshop-mcp. HOROSHOP_MCP_DIR sets another folder.
# It changes nothing else.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # The progress bar makes the download many times slower

    $from = if ($env:HOROSHOP_MCP_FROM) { $env:HOROSHOP_MCP_FROM } else { 'https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download' }
    $dir = if ($env:HOROSHOP_MCP_DIR) { $env:HOROSHOP_MCP_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\horoshop-mcp' }
    $name = 'horoshop-mcp-windows'
    $exe = Join-Path $dir 'horoshop-mcp.exe'
    $old = Join-Path $dir 'horoshop-mcp.old.exe'
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())

    New-Item -ItemType Directory -Force $tmp, $dir | Out-Null
    try {
        Invoke-WebRequest "$from/$name.zip" -OutFile "$tmp\$name.zip" -UseBasicParsing
        # Not Expand-Archive: PowerShell 5 breaks it when it takes this module from PowerShell 7.
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory("$tmp\$name.zip", $tmp)
        $new = "$tmp\horoshop-mcp\horoshop-mcp.exe"
        $version = & $new --version
        # Windows does not replace a program that works now, but it renames it.
        Remove-Item $old -Force -ErrorAction SilentlyContinue
        if (Test-Path $exe) { Move-Item $exe $old -Force }
        Copy-Item $new $exe
        Remove-Item $old -Force -ErrorAction SilentlyContinue
    }
    finally {
        Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }

    "Installed: $version in $dir"
    ''
    'Next:'
    "  & `"$exe`" login      add your store"
    "  & `"$exe`" connect    what to write in Claude, Cursor and other programs"
}
