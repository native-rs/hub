param([Parameter(Mandatory)][string]$Png)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null=[Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
$null=[Windows.Storage.Streams.IRandomAccessStream,Windows.Storage.Streams,ContentType=WindowsRuntime]
$null=[Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
$null=[Windows.Graphics.Imaging.SoftwareBitmap,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
$null=[Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
$null=[Windows.Media.Ocr.OcrResult,Windows.Foundation,ContentType=WindowsRuntime]
$asTask=([System.WindowsRuntimeSystemExtensions].GetMethods()|Where-Object {$_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Length -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq ('IAsyncOperation' + [char]96 + '1')}|Select-Object -First 1)
if(!$asTask){throw 'Windows Runtime task conversion unavailable'}
function Await($operation,[Type]$resultType){$t=$asTask.MakeGenericMethod($resultType).Invoke($null,@($operation));$null=$t.Wait(20000);if(!$t.IsCompleted){throw 'OCR operation timed out'};$t.GetAwaiter().GetResult()}
function Read-Ocr {
 $file=Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($Png)) ([Windows.Storage.StorageFile])
 $stream=Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
 try{
  $decoder=Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
  $bitmap=Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
  try {
   $engine=[Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
   if(!$engine){throw 'No installed OCR language'}
   $result=Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
   foreach($line in $result.Lines){foreach($w in $line.Words){[ordered]@{text=$w.Text;x=$w.BoundingRect.X;y=$w.BoundingRect.Y;w=$w.BoundingRect.Width;h=$w.BoundingRect.Height}}}
  }finally{$bitmap.Dispose()}
 }finally{$stream.Dispose()}
}
ConvertTo-Json -InputObject @(Read-Ocr) -Depth 3 -Compress
