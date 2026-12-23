# Shared real Hub batch UI fixture. No data or integration flag writes.
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies 'System.Drawing.Primitives','System.Drawing.Common','System.Runtime' -TypeDefinition @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;
public static class LiveHubInput {
 [StructLayout(LayoutKind.Sequential)] public struct Point {public int X,Y;}
 [StructLayout(LayoutKind.Sequential)] public struct Rect {public int L,T,R,B;}
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point p);
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect r);
 [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint a,uint b,uint c,UIntPtr d);
 public static Point Action(Bitmap b,int x0,int y0,int x1,int y1,int min) {
    Point output=new Point();
    for(int y=Math.Max(0,y0);y<Math.Min(b.Height,y1);y++) {
      int n=0;
      for(int x=Math.Max(0,x0);x<Math.Min(b.Width,x1);x++) {
        Color c=b.GetPixel(x,y);
        bool match = c.R==46 && c.G==46 && c.B==48;
        n=match?n+1:0;
        if(n>=min) {
          Color w=b.GetPixel(x-min/2,y+2);
          if(w.R==46&&w.G==46&&w.B==48) {output.X=x-min/2;output.Y=y+1;return output;}
        }
      }
    }
    return output;
 }
}
'@
function Window {
    $script:proc.Refresh()
    $h=$script:proc.MainWindowHandle
    $origin=[LiveHubInput+Point]::new();$r=[LiveHubInput+Rect]::new()
    if(!$h -or ![LiveHubInput]::ClientToScreen($h,[ref]$origin) -or ![LiveHubInput]::GetClientRect($h,[ref]$r)){
        throw 'Hub client area unavailable'
    }
    $scale=[LiveHubInput]::GetDpiForWindow($h)/96.0
    if($scale -lt .9 -or $scale -gt 2.1 -or $r.R -le 640 -or $r.B -le 420) {throw 'Unexpected Windows geometry'}
    return @{h=$h;x=$origin.X;y=$origin.Y;w=$r.R;hpx=$r.B;scale=$scale}
}
function Raise($w){
    [void]$script:keyboard.AppActivate($script:proc.Id)
    Start-Sleep -Milliseconds 150
    if([LiveHubInput]::GetForegroundWindow() -ne $w.h){throw 'Unexpected foreground window'}
}
function Shot($w,[string]$name){
    $bmp=[Drawing.Bitmap]::new($w.w,$w.hpx)
    $graphics=[Drawing.Graphics]::FromImage($bmp)
    try {$graphics.CopyFromScreen($w.x,$w.y,0,0,$bmp.Size)} finally {$graphics.Dispose()}
    if($name){$bmp.Save((Join-Path $evidence "$name.png"),[Drawing.Imaging.ImageFormat]::Png)}
    return $bmp
}
function Click($w,$pt) {
    Raise $w
    if(!$pt.X -or !$pt.Y -or ![LiveHubInput]::SetCursorPos($w.x+$pt.X,$w.y+$pt.Y)){throw 'Action not identified'}
    [LiveHubInput]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [LiveHubInput]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    [void][LiveHubInput]::SetCursorPos($w.x+8,$w.y+8)
}
function Find-Button($w,[bool]$confirmation,[string]$shotName) {
    $s=$w.scale;$img=Shot $w $shotName
    try {
      if($confirmation){
        return [LiveHubInput]::Action($img,[int]($w.w/2),[int]($w.hpx/2+20*$s),[int]($w.w/2+287*$s),[int]($w.hpx/2+182*$s),[int](54*$s))
      }
      return [LiveHubInput]::Action($img,[int]($w.w-214*$s),[int](69*$s),[int]($w.w-19*$s),[int](152*$s),[int](54*$s))
    } finally { $img.Dispose() }
}
