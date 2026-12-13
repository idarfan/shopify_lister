# 圖片換字（translation-spec P6b）：Windows 內建日文 OCR（Windows.Media.Ocr），輸出每行文字與每個字的外框（像素）JSON。
# 只用來取得位置；文字以 Claude 讀圖為準（Windows OCR 濁點常錯）。用法：powershell.exe -File ocr.ps1 <PNG 路徑> [<PNG 路徑> ...]
# 可一次給多張（例：原尺寸與縮小版），只載入一次引擎；輸出 [{lines:[...]}, ...]，順序同輸入。
param([Parameter(ValueFromRemainingArguments = $true)][string[]]$Paths)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Await($op, [Type]$t) { $task = $asTask.MakeGenericMethod($t).Invoke($null, @($op)); $task.Wait(-1) | Out-Null; $task.Result }
[Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime] | Out-Null
[Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime] | Out-Null
[Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics, ContentType=WindowsRuntime] | Out-Null
[Windows.Globalization.Language, Windows.Globalization, ContentType=WindowsRuntime] | Out-Null
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage((New-Object Windows.Globalization.Language 'ja'))
if ($null -eq $engine) { [Console]::Error.WriteLine('NO_JA_OCR'); exit 3 }

function Recognize([string]$Path) {
  $file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($Path)) ([Windows.Storage.StorageFile])
  $stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
  $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
  $bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
  $result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
  $stream.Dispose()
  $out = @()
  $id = 0
  foreach ($line in $result.Lines) {
    $id++
    $words = @($line.Words | ForEach-Object {
      $r = $_.BoundingRect
      [pscustomobject]@{ t = $_.Text; x0 = [int]$r.X; y0 = [int]$r.Y; x1 = [int]($r.X + $r.Width); y1 = [int]($r.Y + $r.Height) }
    })
    $out += [pscustomobject]@{ id = $id; words = $words }
  }
  # TextAngle：OCR 判斷的文字傾斜角度（度，順時針）。字框是轉正之後的座標，程式要依這個角度轉回原圖（裁示 56）
  [pscustomobject]@{ angle = $result.TextAngle; lines = @($out) }
}

$passes = @($Paths | ForEach-Object { Recognize $_ })
ConvertTo-Json -InputObject $passes -Depth 6 -Compress
