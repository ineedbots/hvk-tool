param(
    [Parameter(Mandatory = $true)][string]$DllPath,
    [string]$DumpRoot,
    [string]$GoldenRoot,
    [string]$ReportDirectory
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$dll = (Resolve-Path -LiteralPath $DllPath).Path
if (-not $GoldenRoot) { $GoldenRoot = Join-Path $repo 'artifacts/golden' }
if (-not $ReportDirectory) {
    $ReportDirectory = Join-Path $repo ('artifacts/dll-verification-' + [guid]::NewGuid().ToString('N'))
}
if (Test-Path -LiteralPath $ReportDirectory) { throw 'ReportDirectory must be new.' }
$report = New-Item -ItemType Directory -Path $ReportDirectory
$harness = Join-Path $repo 'artifacts/windows/havok-dll-compiler.exe'
$native = Join-Path $repo 'artifacts/windows/hvk-tool.exe'
& rustc --edition 2024 -D warnings -C opt-level=2 -C target-feature=+crt-static (Join-Path $PSScriptRoot 'havok-dll-compiler.rs') -o $harness
if ($LASTEXITCODE -ne 0) { throw 'Harness build failed.' }
$before = (Get-FileHash -LiteralPath $dll -Algorithm SHA256).Hash
$rows = [System.Collections.Generic.List[object]]::new()
function Record($kind, $name, $status, $expected, $actual, $detail) {
    $rows.Add([pscustomobject]@{ kind=$kind; file=$name; status=$status; expected=$expected; actual=$actual; detail=($detail -replace '[\r\n\t]+', ' ') })
}
function Compare-Source($kind, $name, $source, $logical, $expected) {
    $output = Join-Path $report.FullName ($rows.Count.ToString() + '.luac')
    $messages = & $harness $dll $source $output $logical --profile t6-experimental 2>&1
    if ($LASTEXITCODE -ne 0) { Record $kind $name 'compiler-error' $expected '' ($messages -join ' '); return }
    $actual = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash
    $status = if ($actual -ieq $expected) { 'exact' } else { 'different' }
    Record $kind $name $status $expected $actual ''
}
try {
    $fixtures = @(Get-ChildItem -LiteralPath $GoldenRoot -Filter '*.lua' | Sort-Object Name)
    if ($fixtures.Count -eq 0) { throw 'No C golden sources found.' }
    foreach ($source in $fixtures) {
        $expected = (Get-FileHash -LiteralPath ([IO.Path]::ChangeExtension($source.FullName, 'luac'))).Hash
        Compare-Source 'c-golden' $source.Name $source.FullName 'test.lua' $expected
    }
    if ($DumpRoot) {
        $manifest = Import-Csv -LiteralPath (Join-Path $repo 'tests/fixtures/decompiler-corpus/full-pc-manifest.tsv') -Delimiter "`t"
        foreach ($entry in $manifest) {
            $inputFile = Join-Path $DumpRoot $entry.file
            if ((Get-FileHash -LiteralPath $inputFile).Hash -ine $entry.sha256) {
                Record 'full-pc' $entry.file 'input-hash-mismatch' $entry.sha256 '' ''; continue
            }
            $logical = ($entry.file -split '/', 2)[1]
            $source = Join-Path $report.FullName ($rows.Count.ToString() + '.lua')
            $messages = & $native decompile $inputFile --chunk-path $logical -o $source 2>&1
            if ($LASTEXITCODE -ne 0) { Record 'full-pc' $entry.file 'decompiler-error' $entry.sha256 '' ($messages -join ' ') }
            else { Compare-Source 'full-pc' $entry.file $source $logical $entry.sha256 }
            if ($rows.Count % 200 -eq 0) { Write-Host "Checked $($rows.Count) cases" }
        }
    }
} finally {
    $rows | Export-Csv -LiteralPath (Join-Path $report.FullName 'report.tsv') -Delimiter "`t" -NoTypeInformation
    $after = (Get-FileHash -LiteralPath $dll -Algorithm SHA256).Hash
    [pscustomobject]@{
        dll=$dll; dll_sha256_before=$before; dll_sha256_after=$after
        harness_sha256=(Get-FileHash -LiteralPath $harness).Hash
        native_sha256=(Get-FileHash -LiteralPath $native).Hash
        harness_source_sha256=(Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'havok-dll-compiler.rs')).Hash
        patch_source_sha256=(Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'havok-dll-patches.rs')).Hash
        profile='t6-experimental'; rustc=(& rustc --version); utc=[DateTime]::UtcNow.ToString('o')
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $report.FullName 'provenance.json')
    $rows | Group-Object kind,status | Select-Object Name,Count | Format-Table
    Write-Host "Report: $($report.FullName)"
}
if ($before -ne $after) { throw 'DLL changed on disk during verification.' }
if (@($rows | Where-Object status -ne 'exact').Count -ne 0) { throw 'Verification found failures; inspect report.tsv.' }
