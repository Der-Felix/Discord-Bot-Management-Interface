# Checkmk-Plugin: Zustand des Discord Bot Management Interface und aller Bots.
#
# Gehoert nach C:\ProgramData\checkmk\agent\plugins. Die Einstellungen stehen in
# C:\ProgramData\checkmk\agent\config\discord_bmi.cfg, lesbar nur fuer Administratoren:
#
#     URL=http://127.0.0.1:9090
#     KEY=bmi_...
param([string]$Config)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false

if (-not $Config) {
    $folder = $env:MK_CONFDIR
    if (-not $folder) { $folder = Join-Path $env:ProgramData 'checkmk\agent\config' }
    $Config = Join-Path $folder 'discord_bmi.cfg'
}
try {
    $values = @{}
    foreach ($line in Get-Content -LiteralPath $Config -Encoding UTF8) {
        $name, $value = $line -split '=', 2
        if ($value) { $values[$name.Trim()] = $value.Trim() }
    }
    if (-not $values.URL -or -not $values.KEY) { throw "In $Config fehlt URL oder KEY" }
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $request = [Net.WebRequest]::Create($values.URL.TrimEnd('/') + '/api/monitoring/checkmk')
    $request.Timeout = 15000
    $request.AllowAutoRedirect = $false
    $request.Headers.Add('Authorization', 'Bearer ' + $values.KEY)
    $response = $request.GetResponse()
    if ([int]$response.StatusCode -ne 200) { throw "Antwort $([int]$response.StatusCode)" }
    $encoding = New-Object System.Text.UTF8Encoding $false
    $reader = New-Object System.IO.StreamReader $response.GetResponseStream(), $encoding
    $text = $reader.ReadToEnd()
    $reader.Close()
    [Console]::Out.Write($text.Replace("`r", ''))
}
catch {
    $reason = $_.Exception.GetBaseException().Message -replace '[\r\n\\]+', ' '
    [Console]::Out.Write("<<<local:sep(0)>>>`n2 `"Discord BMI`" - Keine Antwort: $reason`n")
}
