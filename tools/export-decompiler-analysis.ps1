param(
    [Parameter(Mandatory=$true)][string]$DumpRoot,
    [string]$DecompilerRoot = (Join-Path $PSScriptRoot '../../CoDLuaDecompiler')
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
$referenceCommit = '734d9d857a01b9bcf0999adac637958450e43f67'
$work = Join-Path $projectRoot '.references/analysis-oracle'
$sourceDir = Join-Path $work 'Sources'
$output = Join-Path $projectRoot 'artifacts/decompiler-oracle'
$DumpRoot = (Resolve-Path -LiteralPath $DumpRoot).Path
$DecompilerRoot = (Resolve-Path -LiteralPath $DecompilerRoot).Path
New-Item -ItemType Directory -Force $sourceDir | Out-Null
foreach ($name in @('HksChunk.cs','HksOp.cs','DefUse.cs')) {
    $object = $referenceCommit + ':CoDLuaDecompiler.Decompiler/Hks/' + $name
    $contents = & git -C $DecompilerRoot show $object
    if ($LASTEXITCODE -ne 0) { throw "Could not export pinned $name" }
    [IO.File]::WriteAllText((Join-Path $sourceDir $name), ($contents -join "`n"), [Text.UTF8Encoding]::new($false))
}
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
using System.Text;
static void Dump(HksProto p, string path, StringBuilder sb) {
    var code=p.Code.Select(x=>new Ins(x)).ToArray();
    var du=new DefUse(code);
    for(int pc=0;pc<code.Length;pc++) {
        var i=code[pc];
        var writes=du.Writes(pc).ToList();
        var definitions=new List<int>(writes);
        if(i.Op==Op.TESTSET) definitions.Add(i.A);
        var uses=string.Join(",", definitions.Select(r=>$"{r}:{du.UseCount(pc,r)}"));
        var succ=i.Op==Op.DATA ? "" : string.Join(",",du.Succ(pc));
        sb.Append($"{path}\t{pc}\t{i.Raw:x8}\t{(int)i.RawOp}\t{(int)i.Op}\t{i.A}\t{i.B}\t{i.C}\t{i.Bx}\t{i.SBx}\t{du.MultretBase(pc)}\t{string.Join(",",du.Reads(pc))}\t{string.Join(",",writes)}\t{succ}\t{uses}\n");
    }
    for(int n=0;n<p.Protos.Count;n++) Dump(p.Protos[n],$"{path}.{n}",sb);
}
var root=Path.GetFullPath(args[0]);
int count=0;
foreach(var file in Directory.EnumerateFiles(root,"*.lua",SearchOption.AllDirectories).OrderBy(x=>x)) {
    var bytes=File.ReadAllBytes(file);
    if(!HksChunk.IsT6Chunk(bytes)) continue;
    var p=HksChunk.Read(bytes);
    var sb=new StringBuilder();
    Dump(p,"main",sb);
    var output=Path.Combine(args[1],Path.GetRelativePath(root,file))+".analysis";
    Directory.CreateDirectory(Path.GetDirectoryName(output)!);
    File.WriteAllText(output,sb.ToString(),new UTF8Encoding(false));
    count++;
}
Console.WriteLine($"Exported pinned C# analysis for {count} game chunks");
'@
[IO.File]::WriteAllText((Join-Path $work 'Analysis.csproj'), $csproj)
[IO.File]::WriteAllText((Join-Path $work 'Program.cs'), $program)
& dotnet build (Join-Path $work 'Analysis.csproj') -c Release --nologo
if ($LASTEXITCODE -ne 0) { throw 'C# analysis oracle build failed' }
& dotnet (Join-Path $work 'bin/Release/net8.0/Analysis.dll') $DumpRoot $output
if ($LASTEXITCODE -ne 0) { throw 'C# analysis export failed' }
Write-Output "Set HVK_DECOMPILER_ORACLE to $output when running the external decompiler analysis test."
