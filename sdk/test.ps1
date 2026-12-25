# A mock hub for the compiled sample. No installed copy or hardware is used.
$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot 'build.ps1')
$directory = Join-Path (Split-Path -Parent $PSScriptRoot) 'target\sdk\sample-light'
$license = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $directory 'LICENSE')
if ($license -cne (Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $PSScriptRoot 'LICENSE'))) {
    throw 'The packaged sample must include the SDK license.'
}
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $directory 'integration.json') | ConvertFrom-Json
if ($manifest.api -ne 1 -or $manifest.id -cne 'sample-light' -or
    $manifest.name -cne 'Sample Light' -or $manifest.vendor -cne 'Example') {
    throw 'Unexpected manifest'
}

$utf8 = New-Object System.Text.UTF8Encoding($false, $true)
$provider = New-Object System.Diagnostics.Process
$provider.StartInfo.FileName = Join-Path $directory 'provider.exe'
$provider.StartInfo.WorkingDirectory = $directory
$provider.StartInfo.UseShellExecute = $false
$provider.StartInfo.CreateNoWindow = $true
$provider.StartInfo.RedirectStandardInput = $true
$provider.StartInfo.RedirectStandardOutput = $true
$provider.StartInfo.StandardOutputEncoding = $utf8

function Send-MockRequest([string]$Request, [switch]$ExpectError) {
    $bytes = $utf8.GetBytes($Request + "`n")
    $writer = $provider.StandardInput.BaseStream
    $writer.Write($bytes, 0, $bytes.Length)
    $writer.Flush()
    $task = $provider.StandardOutput.ReadLineAsync()
    if (-not $task.Wait(2000)) { throw 'Response timeout' }
    $line = $task.Result
    if (-not $line -or $utf8.GetByteCount($line) -gt 65536) { throw 'Missing or oversized response' }
    $reply = $line | ConvertFrom-Json
    if ($reply.ok -isnot [bool] -or $reply.ok -eq $ExpectError.IsPresent) {
        throw "Unexpected response: $line"
    }
    if ($ExpectError -and -not $reply.error) { throw 'Missing error message' }
    return $reply
}

function Get-MockControls([string]$Language = 'en') {
    $reply = Send-MockRequest ('{"op":"scan","api":1,"language":"' + $Language + '"}')
    $pad = $reply.devices[0]
    if ($reply.devices.Count -ne 1 -or $pad.id -cne 'pad1' -or $pad.kind -cne 'mousepad' -or
        $pad.leds -ne 8 -or ($pad.controls.type -join ',') -cne 'toggle,slider,button,text' -or
        ($pad.controls.id -join ',') -cne 'power,brightness,test,state') {
        throw 'Unexpected device descriptor'
    }
    return $pad.controls
}

if (-not $provider.Start()) { throw 'Cannot start sample' }
try {
    $labels = '{"en":"Brightness","pl":"Jasno\u015b\u0107","de":"Helligkeit","fr":"Luminosit\u00e9"}' | ConvertFrom-Json
    foreach ($lang in 'pl', 'en', 'fr', 'de') {
        $controls = Get-MockControls $lang
        if ($controls[1].label -cne $labels.$lang -or $controls[1].value -ne 75 -or
            $controls[0].value -ne $true) {
            throw "Unexpected labels or defaults for $lang"
        }
    }
    $scan = '{"op":"scan","api":1,"language":"en"}'
    $null = Send-MockRequest $scan.PadRight(65536)

    $null = Send-MockRequest '{"op":"set","device":"pad1","control":"power","value":false}'
    $null = Send-MockRequest '{"op":"set","device":"pad1","control":"brightness","value":30}'
    $null = Send-MockRequest '{"op":"set","device":"pad1","control":"test","value":null}'
    $controls = Get-MockControls
    if ($controls[0].value -ne $false -or $controls[1].value -ne 30 -or
        $controls[3].value -notlike 'Online*Test 1') { throw 'Control state was lost' }

    $frame = '{"op":"rgb","device":"pad1","colors":[' + ('[255,0,0],' * 7) + '[0,10,255]]}'
    $null = Send-MockRequest $frame
    foreach ($invalid in @(
        'not json',
        ('x' * 65537),
        '{"op":"scan","api":2,"language":"en"}',
        '{"op":"rgb","device":"other","colors":[]}',
        '{"op":"rgb","device":"pad1","colors":[[0,0,0]]}',
        $frame.Replace('[0,10,255]', '[0,10,256]'),
        $frame.Replace('[0,10,255]', '[0,true,0]'),
        '{"op":"set","device":"pad1","control":"power","value":1}',
        '{"op":"set","device":"pad1","control":"brightness","value":101}',
        '{"op":"set","device":"pad1","control":"state","value":"override"}',
        '{"op":"set","device":"pad1","control":"test"}'
    )) {
        $null = Send-MockRequest $invalid -ExpectError
    }
    $controls = Get-MockControls
    if (-not $controls[3].value.StartsWith(('#FF0000 ' * 7) + '#000AFF')) {
        throw 'The last valid RGB frame was lost'
    }
    $null = Send-MockRequest '{"op":"rgb","device":"pad1","colors":[]}'
    $controls = Get-MockControls
    if ($controls[0].value -ne $false -or $controls[1].value -ne 30 -or
        $controls[3].value -notlike 'Online*Test 1') { throw 'Local state was not restored' }

    $provider.StandardInput.Close()
    if (-not $provider.WaitForExit(2000) -or $provider.ExitCode -ne 0) { throw 'Failed to exit on EOF' }
    if ($provider.StandardOutput.ReadToEnd()) { throw 'Unexpected output after EOF' }
    Write-Host 'Sample Light passed: manifest, scan, languages, controls, RGB, errors, EOF.'
}
finally {
    if (-not $provider.HasExited) { $provider.Kill() }
    $provider.Dispose()
}
