using System.Runtime.InteropServices;
using Windows.Win32;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.Shell.Common;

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

    internal static unsafe void RememberDocument(string path)
    {
        sessionDocuments = sessionDocuments.Prepend(path).Distinct(StringComparer.OrdinalIgnoreCase).Take(RecentLimit).ToArray();
        if (UseShellHistory && Persistent(path))
            fixed (char* name = path)
                PInvoke.SHAddToRecentDocs((uint)SHARD.SHARD_PATHW, name);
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
            lists.GetList<IObjectArray>(APPDOCLISTTYPE.ADLT_RECENT, RecentLimit, out items);
            items.GetCount(out uint count);
            for (uint i = 0; i < count; i++)
            {
                try
                {
                    items.GetAt(i, out IShellItem item);
                    paths.Add(ReadPath(item));
                }
                // A shell link may be inaccessible or have no filesystem path.
                catch (Exception error) when (error is COMException or IOException or UnauthorizedAccessException or InvalidCastException) { }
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
}
