using Microsoft.UI.Xaml;
using System.Runtime.InteropServices;

namespace IbisPicker;

internal static class LibraryFilePicker
{
    private const int Cancelled = unchecked((int)0x800704C7);
    private const uint ForceFileSystem = 0x40, DontAddToRecent = 0x02000000;
    private const uint FileSystemPath = 0x80058000;

    // The Common Item Dialog lets recovery start at an arbitrary folder on Windows App SDK 1.8.
    internal static string? Pick(Window owner, string[] extensions, string? missing, bool save = false, string? button = null)
    {
        var dialog = save ? (IFileDialog)new FileSaveDialog() : (IFileDialog)new FileOpenDialog();
        try
        {
            dialog.GetOptions(out uint options);
            dialog.SetOptions(options | ForceFileSystem | DontAddToRecent);
            dialog.SetOkButtonLabel(button ?? SettingsDeclaration.Text("openLibrary"));
            string[] patterns = extensions.Select(extension => $"*.{extension}").ToArray();
            dialog.SetFileTypes(1, [new FileType(string.Join(", ", patterns), string.Join(";", patterns))]);
            if (save)
                dialog.SetDefaultExtension(extensions[0]);

            string? folder = missing is null ? null : Path.GetDirectoryName(missing);
            while (folder is not null && !Directory.Exists(folder))
                folder = Path.GetDirectoryName(folder);

            bool recovering = folder is not null;
            folder ??= Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments);
            if (folder.Length != 0)
            {
                var shellItem = typeof(IShellItem).GUID;
                SHCreateItemFromParsingName(folder, 0, in shellItem, out var start);
                try
                {
                    if (recovering)
                        dialog.SetFolder(start);
                    else
                        dialog.SetDefaultFolder(start);
                }
                finally
                {
                    Marshal.ReleaseComObject(start);
                }
            }

            int result = dialog.Show(WinRT.Interop.WindowNative.GetWindowHandle(owner));
            if (result == Cancelled)
                return null;
            Marshal.ThrowExceptionForHR(result);
            dialog.GetResult(out var selection);
            try
            {
                selection.GetDisplayName(FileSystemPath, out string file);
                return file;
            }
            finally
            {
                Marshal.ReleaseComObject(selection);
            }
        }
        finally
        {
            Marshal.ReleaseComObject(dialog);
        }
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, PreserveSig = false)]
    private static extern void SHCreateItemFromParsingName(string path, nint bindContext, in Guid iid, out IShellItem item);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private readonly struct FileType(string name, string pattern)
    {
        public readonly string Name = name;
        public readonly string Pattern = pattern;
    }

    [ComImport, Guid("DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7")]
    private class FileOpenDialog { }

    [ComImport, Guid("C0B4E2F3-BA21-4773-8DBA-335EC946EB8B")]
    private class FileSaveDialog { }

    [ComImport, Guid("42F85136-DB7E-439C-85F1-E4075D135FC8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IFileDialog
    {
        [PreserveSig] int Show(nint owner);
        void SetFileTypes(uint count, [MarshalAs(UnmanagedType.LPArray, SizeParamIndex = 0)] FileType[] types);
        void SetFileTypeIndex(uint index);
        void GetFileTypeIndex(out uint index);
        void Advise(nint events, out uint cookie);
        void Unadvise(uint cookie);
        void SetOptions(uint options);
        void GetOptions(out uint options);
        void SetDefaultFolder(IShellItem folder);
        void SetFolder(IShellItem folder);
        void GetFolder(out IShellItem folder);
        void GetCurrentSelection(out IShellItem selection);
        void SetFileName([MarshalAs(UnmanagedType.LPWStr)] string name);
        void GetFileName([MarshalAs(UnmanagedType.LPWStr)] out string name);
        void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string title);
        void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void SetFileNameLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void GetResult(out IShellItem selection);
        void AddPlace(IShellItem item, int alignment);
        void SetDefaultExtension([MarshalAs(UnmanagedType.LPWStr)] string extension);
    }

    [ComImport, Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItem
    {
        void BindToHandler(nint bindContext, in Guid handler, in Guid iid, out nint result);
        void GetParent(out IShellItem parent);
        void GetDisplayName(uint format, [MarshalAs(UnmanagedType.LPWStr)] out string name);
    }
}
