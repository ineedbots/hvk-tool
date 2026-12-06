param(
    [string]$HkscRoot = (Join-Path $PSScriptRoot '../../hksc'),
    [string]$DecompilerRoot = (Join-Path $PSScriptRoot '../../CoDLuaDecompiler')
)
$ErrorActionPreference = 'Stop'
$HkscRoot = (Resolve-Path -LiteralPath $HkscRoot).Path
$DecompilerRoot = (Resolve-Path -LiteralPath $DecompilerRoot).Path
$projectRoot = Split-Path $PSScriptRoot -Parent
$fixture = Join-Path $projectRoot 'tests/fixtures/scoreboard'
$referenceCommit = '734d9d857a01b9bcf0999adac637958450e43f67'
$compilerCommit = 'afa5ace6b2d11891b094ca637ccc772b9ef4ea59'
$expected = '1B003BB3A4BA24EBC3CEBFD22B07931F283E7D6DF12B54DC2B72AA4A935438DA'
$target = Join-Path $fixture 'scoreboard_target.luac'
$source = Join-Path $fixture 'scoreboard.lua'
$hksc = Join-Path $HkscRoot 'build/windows/hksc.exe'
if ((Get-FileHash -LiteralPath $target).Hash -ne $expected) { throw 'Target fixture identity changed' }
if ((Get-FileHash -LiteralPath $source).Hash -ne 'D1E27B1AC919CF7850628BF9D4B23932D08FEFA67BCF04BD2D73C544E5EE3A6A') { throw 'Source fixture identity changed' }
$head = & git -C $HkscRoot rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $head -ne $compilerCommit) { throw 'Unexpected C compiler checkout revision' }
$work = Join-Path $projectRoot '.references/t6-oracle'
$sourceDir = Join-Path $work 'Sources'
New-Item -ItemType Directory -Force $sourceDir | Out-Null
$files = & git -C $DecompilerRoot ls-tree -r --name-only $referenceCommit CoDLuaDecompiler.Decompiler/Hks
if ($LASTEXITCODE -ne 0 -or $files.Count -ne 10) { throw 'Pinned C# reference files unavailable' }
foreach ($path in $files) {
    $object = $referenceCommit + ':' + $path
    $contents = & git -C $DecompilerRoot show $object
    if ($LASTEXITCODE -ne 0) { throw "Failed to export $path" }
    [IO.File]::WriteAllText((Join-Path $sourceDir (Split-Path $path -Leaf)), ($contents -join [string][char]10), [Text.UTF8Encoding]::new($false))
}
# Development-only harness using the pinned dedicated T6 sources.
$csproj = @'
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType><TargetFramework>net8.0</TargetFramework>
    <Nullable>enable</Nullable><ImplicitUsings>enable</ImplicitUsings>
  </PropertyGroup>
</Project>
'@
$program = @'
using CoDLuaDecompiler.Decompiler.Hks;
var warnings = new List<string>();
var source = T6Decompiler.Decompile(File.ReadAllBytes(args[0]), "ui_mp/t6/hud/scoreboard.lua", warnings);
foreach (var warning in warnings) Console.Error.WriteLine(warning);
if (warnings.Count != 0) throw new Exception("Exact decompilation reported warnings");
File.WriteAllText(args[1], source, new System.Text.UTF8Encoding(false));
'@
[IO.File]::WriteAllText((Join-Path $work 'Oracle.csproj'), $csproj)
[IO.File]::WriteAllText((Join-Path $work 'Program.cs'), $program)
& dotnet build (Join-Path $work 'Oracle.csproj') -c Release --nologo
if ($LASTEXITCODE -ne 0) { throw 'C# oracle build failed' }
$fresh = Join-Path $work 'fresh.lua'
& dotnet (Join-Path $work 'bin/Release/net8.0/Oracle.dll') $target $fresh
if ($LASTEXITCODE -ne 0) { throw 'C# oracle decompilation failed' }
foreach ($item in @(@{Source=$source; Name='supplied'}, @{Source=$fresh; Name='fresh-csharp'})) {
    Copy-Item -LiteralPath $item.Source -Destination (Join-Path $work 'input.lua') -Force
    Push-Location $work
    try {
        & $hksc -a -c -m32 '--file-prefix-map=input.lua=ui_mp/t6/hud/scoreboard.lua' -o ($item.Name + '.luac') input.lua
        if ($LASTEXITCODE -ne 0) { throw 'Reference C compilation failed' }
        $output = Join-Path $work ($item.Name + '.luac')
        if ((Get-FileHash -LiteralPath $output).Hash -ne $expected) { throw "Reference roundtrip differs: $($item.Name)" }
        $actualBytes = [IO.File]::ReadAllBytes($output)
        $expectedBytes = [IO.File]::ReadAllBytes($target)
        if ($actualBytes.Length -ne $expectedBytes.Length) { throw 'Output size differs' }
        for ($i=0; $i -lt $actualBytes.Length; $i++) {
            if ($actualBytes[$i] -ne $expectedBytes[$i]) { throw "Byte mismatch at $i" }
        }
        Write-Output "PASS: $($item.Name) -> C compiler equals target ($expected)"
    } finally { Pop-Location }
}
[ordered]@{
    target_sha256 = $expected
    compiler_commit = $compilerCommit
    compiler_executable_sha256 = (Get-FileHash -LiteralPath $hksc).Hash
    decompiler_commit = $referenceCommit
    supplied_source_exact = $true
    fresh_csharp_source_exact = $true
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $work 'results.json')
