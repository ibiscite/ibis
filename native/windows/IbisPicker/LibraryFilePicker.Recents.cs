using System.Runtime.InteropServices;

namespace IbisPicker;

public sealed record RecentDocument(string Path)
{
    public string Name => System.IO.Path.GetFileName(Path);
    public string? Folder => System.IO.Path.GetDirectoryName(Path);
}

internal static partial class LibraryFilePicker
{
    private const int RecentLimit = 8;
    // The shell can take time to update its list. Keep this run's opens first,
    // including in isolated profiles where we never read or write Windows history.
    private static string[] sessionDocuments = [];
    private static bool UseShellHistory =>
        string.IsNullOrEmpty(Environment.GetEnvironmentVariable("IBIS_CONFIG_DIR")) &&
        Environment.GetEnvironmentVariable("IBIS_TEST_PROFILE") is null or "0";

    private static bool Persistent(string path) =>
        Path.IsPathFullyQualified(path) && !path.StartsWith(Path.GetTempPath(), StringComparison.OrdinalIgnoreCase);

    internal static void RememberDocument(string path)
    {
        sessionDocuments = sessionDocuments.Prepend(path).Distinct(StringComparer.OrdinalIgnoreCase).Take(RecentLimit).ToArray();
        if (UseShellHistory && Persistent(path))
            SHAddToRecentDocs(3 /* SHARD_PATHW */, path);
    }

    internal static Task<RecentDocument[]> RecentDocumentsAsync(string[] extensions)
    {
        var session = sessionDocuments;
        return Task.Run(() => session.Concat(UseShellHistory ? ShellDocuments().Where(Persistent) : [])
            .Distinct(StringComparer.OrdinalIgnoreCase)
            .Where(path => File.Exists(path) && extensions.Contains(Path.GetExtension(path).TrimStart('.'), StringComparer.OrdinalIgnoreCase))
            .Take(RecentLimit)
            .Select(path => new RecentDocument(path)).ToArray());
    }

    // Windows scopes this list to our process's AppUserModelID. Never enumerate the user's Recent folder.
    private static List<string> ShellDocuments()
    {
        var paths = new List<string>();
        IApplicationDocumentLists? lists = null;
        IObjectArray? items = null;
        try
        {
            lists = (IApplicationDocumentLists)new ApplicationDocumentLists();
            lists.GetList(0 /* ADLT_RECENT */, RecentLimit, typeof(IObjectArray).GUID, out items);
            items.GetCount(out uint count);
            for (uint i = 0; i < count; i++)
            {
                IShellItem? item = null;
                try
                {
                    items.GetAt(i, typeof(IShellItem).GUID, out item);
                    item.GetDisplayName(FileSystemPath, out string path);
                    paths.Add(path);
                }
                // A shell link may be inaccessible or have no filesystem path.
                catch (Exception error) when (error is COMException or IOException or UnauthorizedAccessException or InvalidCastException) { }
                finally
                {
                    if (item is not null)
                        Marshal.ReleaseComObject(item);
                }
            }
        }
        catch (Exception error) when (error is COMException or UnauthorizedAccessException or IOException) { }
        finally
        {
            if (items is not null)
                Marshal.ReleaseComObject(items);
            if (lists is not null)
                Marshal.ReleaseComObject(lists);
        }
        return paths;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern void SHAddToRecentDocs(uint flags, string path);

    [ComImport, Guid("86BEC222-30F2-47E0-9F25-60D11CD75C28")]
    private class ApplicationDocumentLists { }

    [ComImport, Guid("3C594F9F-9F30-47A1-979A-C9E83D3D0A06"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IApplicationDocumentLists
    {
        void SetAppID([MarshalAs(UnmanagedType.LPWStr)] string appID);
        void GetList(int type, uint limit, in Guid iid, out IObjectArray items);
    }

    [ComImport, Guid("92CA9DCD-5622-4BBA-A805-5E9F541BD8C9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IObjectArray
    {
        void GetCount(out uint count);
        void GetAt(uint index, in Guid iid, out IShellItem item);
    }
}
