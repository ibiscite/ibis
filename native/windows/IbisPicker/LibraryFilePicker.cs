using Microsoft.UI.Xaml;
using System.Runtime.InteropServices;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.Shell.Common;
using static Windows.Win32.UI.Shell.FILEOPENDIALOGOPTIONS;

namespace IbisPicker;

internal static partial class LibraryFilePicker
{
    private const int Cancelled = unchecked((int)0x800704C7);

    private sealed record NewFile(string Title, string Name, string Format, bool AskToReplace = false,
        HomeShareFile[]? Types = null)
    {
        public int SelectedType { get; set; }
    }

    internal static string? SaveNew(Window owner, string extension, string title, string filename, string format,
        bool askToReplace = false) =>
        PickFiles(owner, [extension], null, true, null, new NewFile(title, filename, format, askToReplace)).SingleOrDefault();

    /// Where to save one of the kinds the sheet offers. The dialog asks before replacing a file, and the engine
    /// never replaces a library.
    internal static (HomeShareFile File, string Path)? SaveShare(Window owner, string title, HomeShareFile[] files)
    {
        string[] extensions = files.Select(file => Path.GetExtension(file.Filename).TrimStart('.')).ToArray();
        var suggestion = new NewFile(title, files[0].Filename, files[0].Label, AskToReplace: true, Types: files);
        var path = PickFiles(owner, extensions, null, true, null, suggestion).SingleOrDefault();
        return path is null ? null : (files[suggestion.SelectedType], path);
    }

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
            dialog.GetOptions(out var options);
            options |= FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT;
            if (multiple)
                options |= FOS_ALLOWMULTISELECT;
            if (newFile is not null)
            {
                // The engine creates the file and reports an existing destination,
                // unless the dialog itself asks before replacing one.
                options = newFile.AskToReplace
                    ? options | FOS_NOTESTFILECREATE | FOS_OVERWRITEPROMPT
                    : (options | FOS_NOTESTFILECREATE) & ~FOS_OVERWRITEPROMPT;
                if (newFile.Title.Length != 0)
                    dialog.SetTitle(newFile.Title);
                dialog.SetFileName(newFile.Name);
            }
            else
                dialog.SetOkButtonLabel(button ?? SettingsDeclaration.Text("openLibrary"));
            dialog.SetOptions(options);
            string[] patterns = extensions.Select(extension => $"*.{extension}").ToArray();
            string patternLabel = string.Join(", ", patterns);
            if (newFile?.Types is { } types)
            {
                SetShareFilters(dialog, types, patterns);
                dialog.SetFileTypeIndex(1);
            }
            else SetFilter(dialog, newFile is null ? patternLabel : $"{newFile.Format} ({patternLabel})", string.Join(";", patterns));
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
                PInvoke.SHCreateItemFromParsingName(folder, null, out IShellItem start).ThrowOnFailure();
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

            int result = dialog.Show((HWND)WinRT.Interop.WindowNative.GetWindowHandle(owner));
            if (result == Cancelled)
                return [];
            Marshal.ThrowExceptionForHR(result);
            if (!multiple)
            {
                if (newFile?.Types is not null)
                {
                    dialog.GetFileTypeIndex(out uint index);
                    if (index == 0 || index > extensions.Length) throw new IOException();
                    newFile.SelectedType = (int)index - 1;
                }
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
            dialog.GetOptions(out var options);
            dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT);
            dialog.SetOkButtonLabel(button);
            int result = dialog.Show((HWND)WinRT.Interop.WindowNative.GetWindowHandle(owner));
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

    // The dialog copies the filter strings during SetFileTypes.
    private static unsafe void SetFilter(IFileDialog dialog, string label, string patterns)
    {
        fixed (char* name = label, spec = patterns)
            dialog.SetFileTypes([new COMDLG_FILTERSPEC { pszName = name, pszSpec = spec }]);
    }

    private static unsafe void SetShareFilters(IFileDialog dialog, HomeShareFile[] files, string[] patterns)
    {
        var pins = new List<GCHandle>();
        char* Pin(string value)
        {
            var handle = GCHandle.Alloc(value, GCHandleType.Pinned);
            pins.Add(handle);
            return (char*)handle.AddrOfPinnedObject();
        }
        try
        {
            var filters = new COMDLG_FILTERSPEC[files.Length];
            for (int i = 0; i < files.Length; i++)
                filters[i] = new() { pszName = Pin($"{files[i].Label} ({patterns[i]})"), pszSpec = Pin(patterns[i]) };
            dialog.SetFileTypes(filters);
        }
        finally
        {
            foreach (var pin in pins) pin.Free();
        }
    }

    private static unsafe string ReadPath(IShellItem item)
    {
        try
        {
            item.GetDisplayName(SIGDN.SIGDN_FILESYSPATH, out var path);
            try
            {
                return path.ToString();
            }
            finally
            {
                Marshal.FreeCoTaskMem((nint)path.Value);
            }
        }
        finally
        {
            Marshal.ReleaseComObject(item);
        }
    }
}
