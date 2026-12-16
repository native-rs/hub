using System;
using System.Runtime.InteropServices;

public static class SetupIcons {
    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellLinkW {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] System.Text.StringBuilder path,
            int limit, IntPtr findData, uint flags);
    }
    public static string ReadLink(string source) {
        object link = Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("00021401-0000-0000-C000-000000000046")));
        try {
            ((System.Runtime.InteropServices.ComTypes.IPersistFile)link).Load(source, 0);
            var path = new System.Text.StringBuilder(32768);
            // Do not request a short DOS path or resolve/modify the shortcut.
            ((IShellLinkW)link).GetPath(path,path.Capacity, IntPtr.Zero,0);
            return path.ToString();
        } finally { Marshal.ReleaseComObject(link); }
    }
    [DllImport("kernel32",CharSet=CharSet.Unicode)] static extern IntPtr LoadLibraryEx(string file, IntPtr zero, uint flags);
    [DllImport("kernel32")] static extern bool FreeLibrary(IntPtr module);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern IntPtr LoadImage(IntPtr module, IntPtr resource, uint type, int x, int y, uint flags);
    [DllImport("user32",EntryPoint="LoadImageW",CharSet=CharSet.Unicode)] static extern IntPtr LoadIconFile(IntPtr module, string path, uint type, int x, int y, uint flags);
    [DllImport("user32",EntryPoint="GetClassLongPtrW")] static extern IntPtr GetClassLongPtr(IntPtr window,int index);
    [DllImport("user32", EntryPoint="SendMessageTimeoutW", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr w,uint msg,IntPtr wp,IntPtr lp,uint flags,uint timeout,out IntPtr value);
    [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr window,int id);
    [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32")] public static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32")] public static extern int GetWindowLongW(IntPtr window,int index);
    [DllImport("user32")] public static extern IntPtr FindWindowW([MarshalAs(UnmanagedType.LPWStr)]string klass, IntPtr title);
    public static string Text(IntPtr hwnd) {
        IntPtr allocated=Marshal.AllocHGlobal(4096);
        try {
            IntPtr count;
            if (SendMessageTimeout(hwnd,0x000D,(IntPtr)2048,allocated,2,3000,out count)==IntPtr.Zero)
                return "";
            return Marshal.PtrToStringUni(allocated,count.ToInt32());
        } finally { Marshal.FreeHGlobal(allocated); }
    }
    public static void Click(IntPtr hwnd,int id) {
        IntPtr button=GetDlgItem(hwnd,id), result;
        if(!IsWindowVisible(button) || SendMessageTimeout(button,0xF5,IntPtr.Zero,IntPtr.Zero,2,3000,out result)==IntPtr.Zero)
            throw new InvalidOperationException("Wizard button not visible/responsive: "+id);
    }
    public static IntPtr[] Read(string setup, string brandPath, IntPtr window) {
        IntPtr module = LoadLibraryEx(setup,IntPtr.Zero,2);
        if(module==IntPtr.Zero) throw new InvalidOperationException("Cannot load icon resource modules");
        var icons = new IntPtr[6];
        int offset=0;
        try {
            foreach (int side in new [] {16,32}) {
                IntPtr setupIcon=LoadImage(module,(IntPtr)1,1,side,side,0);
                IntPtr hubIcon=LoadIconFile(IntPtr.Zero,brandPath,1,side,side,0x10);
                IntPtr windowIcon;
                if(SendMessageTimeout(window,0x007F,(IntPtr)(side==16?0:1),IntPtr.Zero,2,3000,out windowIcon)==IntPtr.Zero)
                    throw new InvalidOperationException("No WM_GETICON response.");
                if(windowIcon==IntPtr.Zero) windowIcon=GetClassLongPtr(window,side==16?-34:-14);
                if(setupIcon==IntPtr.Zero||hubIcon==IntPtr.Zero||windowIcon==IntPtr.Zero)
                    throw new InvalidOperationException("Missing executable or window class icon at "+side);
                icons[offset++]=setupIcon;
                icons[offset++]=hubIcon;
                icons[offset++]=windowIcon;
            }
            const int WS_EX_TOOLWINDOW=0x80;
            if(!IsWindowVisible(window)||GetWindow(window,4)!=IntPtr.Zero||(GetWindowLongW(window,-20)&WS_EX_TOOLWINDOW)!=0)
                throw new InvalidOperationException("Wizard is not an unowned visible taskbar window.");
            return icons;
        } finally { FreeLibrary(module); }
    }
}
