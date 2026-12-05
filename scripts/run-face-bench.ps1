<#
 Runs Folio's real-photo face benchmark and writes BENCHMARK_FACES.log next to this script.
 Usage:  .\run-face-bench.ps1 -PhotoFolder "D:\Photos\Family" [-Threshold 0.40] [-GroundTruth truth.json]
 Photos are only read (Folio never writes to them). Models are downloaded once and SHA-256 verified.
#>
param(
  [Parameter(Mandatory = $true)][string]$PhotoFolder,
  [double]$Threshold = 0.40,
  [string]$GroundTruth
)
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$models = Join-Path $env:LOCALAPPDATA "folio-bench-models"
New-Item -ItemType Directory -Force -Path $models | Out-Null
$files = @(
  @{ n = "face_detection_yunet_2023mar.onnx"; u = "https://github.com/opencv/opencv_zoo/raw/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx"; h = "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4" },
  @{ n = "face_recognition_sface_2021dec.onnx"; u = "https://github.com/opencv/opencv_zoo/raw/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx"; h = "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79" }
)
foreach ($f in $files) {
  $p = Join-Path $models $f.n
  if (-not (Test-Path $p) -or (Get-FileHash $p -Algorithm SHA256).Hash.ToLower() -ne $f.h) {
    Invoke-WebRequest -Uri $f.u -OutFile $p
    if ((Get-FileHash $p -Algorithm SHA256).Hash.ToLower() -ne $f.h) { throw "Checksum mismatch for $($f.n)" }
  }
}
$env:FOLIO_MODELS_DIR = $models
$et = Join-Path $here "exiftool.exe"
if (Test-Path $et) { $env:FOLIO_EXIFTOOL_PATH = $et }
$data = Join-Path $env:TEMP "folio-face-bench-data"
$count = (Get-ChildItem -Path $PhotoFolder -Recurse -File -Include *.jpg,*.jpeg,*.png,*.heic | Measure-Object).Count
$log = Join-Path $here "BENCHMARK_FACES.log"
$bench = @((Join-Path $here "folio-face-bench.exe"), $PhotoFolder, $data, "--threshold", $Threshold)
if ($GroundTruth) { $bench += @("--ground-truth", $GroundTruth) }
"Folio face benchmark - $(Get-Date -Format s) - $env:COMPUTERNAME - image files found: $count - threshold $Threshold" | Out-File -FilePath $log -Encoding utf8
& $bench[0] $bench[1..($bench.Count - 1)] 2>&1 | Out-File -FilePath $log -Encoding utf8 -Append
Write-Host "Log written to $log"
