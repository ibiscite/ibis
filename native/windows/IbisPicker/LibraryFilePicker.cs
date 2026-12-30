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
    internal const int Cancelled = unchecked((int)0x800704C7);

    private sealed record NewFile(string Title, string Name, string Format, HomeShareFile[]? Types = null)
    {
        public int SelectedType { get; set; }
    }

    internal static string? SaveNew(Window owner, string extension, string title, string filename, string format) =>
        PickFiles(owner, [extension], null, true, null, new NewFile(title, filename, format)).SingleOrDefault();

    private sealed unsafe class SaveEvents(Action<string> overwrite) : IFileDialogEvents
    {
        internal (string? Path, Exception Error)? Failure { get; private set; }

        public void OnOverwrite(IFileDialog dialog, IShellItem item, FDE_OVERWRITE_RESPONSE* response)
        {
            *response = FDE_OVERWRITE_RESPONSE.FDEOR_DEFAULT;
            // Report a failed inspection after Show, without throwing through the COM callback.
            Failure = null;
            string? path = null;
            try
            {
                path = FilePath(item);
                overwrite(path);
            }
            catch (Exception error) when (PickerWindow.IsShellError(error)) { Failure = (path, error); }
        }

        public void OnFileOk(IFileDialog dialog) { }
        public void OnFolderChanging(IFileDialog dialog, IShellItem folder) { }
        public void OnFolderChange(IFileDialog dialog) { }
        public void OnSelectionChange(IFileDialog dialog) { }
        public void OnShareViolation(IFileDialog dialog, IShellItem item, FDE_SHAREVIOLATION_RESPONSE* response) =>
            *response = FDE_SHAREVIOLATION_RESPONSE.FDESVR_DEFAULT;
        public void OnTypeChange(IFileDialog dialog) { }
    }

    private static SaveDestination? Save(Window owner, string[] extensions, NewFile suggestion) =>
        SaveDestination.Choose((previous, overwrite) =>
            PickFiles(owner, extensions, previous, true, null, suggestion, overwrite: overwrite).SingleOrDefault());

    internal static SaveDestination? SaveExport(Window owner, HomeSave file, string label) =>
        Save(owner, [file.Extension], new NewFile(label, file.Basename, label));

    /// Where to save one of the kinds the sheet offers.
    internal static (HomeShareFile File, string Path, bool Replace)? SaveShare(Window owner, string title,
        HomeShareFile[] files, CancellationToken token)
    {
        string[] extensions = files.Select(file => Path.GetExtension(file.Filename).TrimStart('.')).ToArray();
        var suggestion = new NewFile(title, files[0].Filename, files[0].Label, Types: files);
        return Save(owner, extensions, suggestion)?.Confirm(token) is { } target
            ? (files[suggestion.SelectedType], target.Path, target.Replace) : null;
    }

    /// Where to save a copy of a file, suggesting `filename`.
    internal static SaveDestination? SaveCopy(Window owner, string filename, string title = "")
    {
        string extension = Path.GetExtension(filename).TrimStart('.');
        if (extension.Length == 0)
            extension = "pdf";
        return Save(owner, [extension], new NewFile(title, filename, extension.ToUpperInvariant()));
    }

    internal static string? Pick(Window owner, string[] extensions, string? missing, bool save = false, string? button = null, string? name = null, string? title = null) =>
        PickFiles(owner, extensions, missing, save, button, name: name, title: title).SingleOrDefault();

    internal static string[] PickMany(Window owner, string[] extensions, string button) =>
        PickFiles(owner, extensions, null, false, button, multiple: true);

    // The Common Item Dialog lets recovery start at an arbitrary folder on Windows App SDK 1.8.
    private static string[] PickFiles(Window owner, string[] extensions, string? initialPath, bool save, string? button,
        NewFile? newFile = null, bool multiple = false, Action<string>? overwrite = null, string? name = null, string? title = null)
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
                // A new library is always created exclusively.
                options |= FOS_NOTESTFILECREATE;
                options = overwrite is null ? options & ~FOS_OVERWRITEPROMPT : options | FOS_OVERWRITEPROMPT;
                if (newFile.Title.Length != 0)
                    dialog.SetTitle(newFile.Title);
                dialog.SetFileName(initialPath is null ? newFile.Name : Path.GetFileName(initialPath));
            }
            else
            {
                if (title is not null) dialog.SetTitle(title);
                else dialog.SetOkButtonLabel(button ?? SettingsDeclaration.Text("openLibrary"));
                if (name is not null)
                    dialog.SetFileName(name);
            }
            dialog.SetOptions(options);
            string[] patterns = extensions.Select(extension => $"*.{extension}").ToArray();
            string patternLabel = string.Join(", ", patterns);
            if (newFile?.Types is { } types)
            {
                SetShareFilters(dialog, types, patterns);
                dialog.SetFileTypeIndex((uint)newFile.SelectedType + 1);
            }
            else if (patterns.Length > 0) SetFilter(dialog, newFile is null ? patternLabel : $"{newFile.Format} ({patternLabel})", string.Join(";", patterns));
            if (save)
                dialog.SetDefaultExtension(extensions[newFile?.SelectedType ?? 0]);

            string? folder = Path.GetDirectoryName(initialPath);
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

            var window = (HWND)WinRT.Interop.WindowNative.GetWindowHandle(owner);
            SaveEvents? events = null;
            int result;
            if (overwrite is null)
                result = dialog.Show(window);
            else
            {
                events = new SaveEvents(overwrite);
                dialog.Advise(events, out uint cookie);
                try { result = dialog.Show(window); }
                finally { dialog.Unadvise(cookie); }
            }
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
                string path = ReadPath(selection);
                if (events?.Failure is { } failure && (failure.Path is null || failure.Path == path))
                    throw failure.Error;
                return [path];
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

    private static string ReadPath(IShellItem item)
    {
        try { return FilePath(item); }
        finally { Marshal.ReleaseComObject(item); }
    }

    // The item passed to OnOverwrite belongs to the dialog.
    private static unsafe string FilePath(IShellItem item)
    {
        item.GetDisplayName(SIGDN.SIGDN_FILESYSPATH, out var path);
        try { return path.ToString(); }
        finally { Marshal.FreeCoTaskMem((nint)path.Value); }
    }
}
