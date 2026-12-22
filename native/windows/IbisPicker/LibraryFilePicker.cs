using Microsoft.UI.Xaml;
using System.Runtime.InteropServices;

namespace IbisPicker;

internal static partial class LibraryFilePicker
{
    private const int Cancelled = unchecked((int)0x800704C7);
    private const uint OverwritePrompt = 0x2, ForceFileSystem = 0x40, NoTestFileCreate = 0x10000,
        DontAddToRecent = 0x02000000;
    private const uint FileSystemPath = 0x80058000;
    private const uint PickFolders = 0x20, AllowMultiSelect = 0x200;

    private sealed record NewFile(string Title, string Name, string Format, bool AskToReplace = false);

    internal static string? SaveNew(Window owner, string extension, string title, string filename, string format) =>
        PickFiles(owner, [extension], null, true, null, new NewFile(title, filename, format)).SingleOrDefault();

    /// Where to save a copy of a file, suggesting `filename`. The dialog asks
    /// before replacing a file there.
    internal static string? SaveCopy(Window owner, string filename)
    {
        string extension = Path.GetExtension(filename).TrimStart('.');
        if (extension.Length == 0)
            extension = "pdf";
        return PickFiles(owner, [extension], null, true, null,
            new NewFile("", filename, extension.ToUpperInvariant(), AskToReplace: true)).SingleOrDefault();
    }

    internal static string? Pick(Window owner, string[] extensions, string? missing, bool save = false, string? button = null) =>
        PickFiles(owner, extensions, missing, save, button).SingleOrDefault();

    internal static string[] PickMany(Window owner, string[] extensions, string button) =>
        PickFiles(owner, extensions, null, false, button, multiple: true);

    // The Common Item Dialog lets recovery start at an arbitrary folder on Windows App SDK 1.8.
    private static string[] PickFiles(Window owner, string[] extensions, string? missing, bool save, string? button,
        NewFile? newFile = null, bool multiple = false)
    {
        var dialog = save ? (IFileDialog)new FileSaveDialog() : (IFileDialog)new FileOpenDialog();
        try
        {
            dialog.GetOptions(out uint options);
            options |= ForceFileSystem | DontAddToRecent;
            if (multiple)
                options |= AllowMultiSelect;
            if (newFile is not null)
            {
                // The engine creates the file and reports an existing destination,
                // unless the dialog itself asks before replacing one.
                options = newFile.AskToReplace
                    ? options | NoTestFileCreate | OverwritePrompt
                    : (options | NoTestFileCreate) & ~OverwritePrompt;
                if (newFile.Title.Length != 0)
                    dialog.SetTitle(newFile.Title);
                dialog.SetFileName(newFile.Name);
            }
            else
                dialog.SetOkButtonLabel(button ?? SettingsDeclaration.Text("openLibrary"));
            dialog.SetOptions(options);
            string[] patterns = extensions.Select(extension => $"*.{extension}").ToArray();
            string patternLabel = string.Join(", ", patterns);
            dialog.SetFileTypes(1, [new FileType(newFile is null ? patternLabel : $"{newFile.Format} ({patternLabel})",
                string.Join(";", patterns))]);
            if (save)
                dialog.SetDefaultExtension(extensions[0]);

            string? folder = missing is null ? null : Path.GetDirectoryName(missing);
            while (folder is not null && !Directory.Exists(folder))
                folder = Path.GetDirectoryName(folder);

            bool recovering = folder is not null;
            folder ??= Environment.GetEnvironmentVariable("IBIS_TEST_ROOT") ??
                Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments);
            if (folder.Length != 0)
            {
                var shellItem = typeof(IShellItem).GUID;
                SHCreateItemFromParsingName(folder, 0, in shellItem, out var start);
                try
                {
                    if (recovering || WindowsLoginItem.TestProfile)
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
                return [];
            Marshal.ThrowExceptionForHR(result);
            if (!multiple)
            {
                dialog.GetResult(out var selection);
                return [ReadPath(selection)];
            }
            ((IFileOpenDialog)dialog).GetResults(out var results);
            try
            {
                results.GetCount(out uint count);
                var paths = new string[count];
                for (uint i = 0; i < count; i++)
                {
                    results.GetItemAt(i, out var item);
                    paths[i] = ReadPath(item);
                }
                return paths;
            }
            finally
            {
                Marshal.ReleaseComObject(results);
            }
        }
        finally
        {
            Marshal.ReleaseComObject(dialog);
        }
    }

    /// <summary>A folder, such as one iCloud Drive, Dropbox or OneDrive keeps in sync, or null when cancelled.</summary>
    internal static string? PickFolder(Window owner, string button)
    {
        var dialog = (IFileDialog)new FileOpenDialog();
        try
        {
            dialog.GetOptions(out uint options);
            dialog.SetOptions(options | PickFolders | ForceFileSystem | DontAddToRecent);
            dialog.SetOkButtonLabel(button);
            int result = dialog.Show(WinRT.Interop.WindowNative.GetWindowHandle(owner));
            if (result == Cancelled)
                return null;
            Marshal.ThrowExceptionForHR(result);
            dialog.GetResult(out var selection);
            return ReadPath(selection);
        }
        finally
        {
            Marshal.ReleaseComObject(dialog);
        }
    }

    private static string ReadPath(IShellItem item)
    {
        try
        {
            item.GetDisplayName(FileSystemPath, out string path);
            return path;
        }
        finally
        {
            Marshal.ReleaseComObject(item);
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

    [ComImport, Guid("D57C7288-D4AD-4768-BE02-9D969532D960"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IFileOpenDialog
    {
        // ComImport requires slots for all inherited methods before GetResults.
        void Show(); void SetFileTypes(); void SetFileTypeIndex(); void GetFileTypeIndex();
        void Advise(); void Unadvise(); void SetOptions(); void GetOptions();
        void SetDefaultFolder(); void SetFolder(); void GetFolder(); void GetCurrentSelection();
        void SetFileName(); void GetFileName(); void SetTitle(); void SetOkButtonLabel();
        void SetFileNameLabel(); void GetResult(); void AddPlace(); void SetDefaultExtension();
        void Close(); void SetClientGuid(); void ClearClientData(); void SetFilter();
        void GetResults(out IShellItemArray results);
    }

    [ComImport, Guid("B63EA76D-1F85-456F-A19C-48159EFA858B"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItemArray
    {
        void BindToHandler(); void GetPropertyStore(); void GetPropertyDescriptionList(); void GetAttributes();
        void GetCount(out uint count);
        void GetItemAt(uint index, out IShellItem item);
    }
}
