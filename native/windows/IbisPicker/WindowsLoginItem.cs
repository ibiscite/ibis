using Microsoft.Win32;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security;
using Windows.ApplicationModel;

namespace IbisPicker;

internal static class WindowsLoginItem
{
    internal const string StartupArgument = "--startup";
    private const string Name = "Ibis";
    private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string ApprovalKey = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    private const int MaxRunCommandLength = 260;

    internal readonly record struct State(bool? IsOn, string? Reason = null)
    {
        internal bool CanToggle => IsOn.HasValue && Reason is not
            ("startupDisabledByUser" or "startupDisabledByPolicy" or "startupEnabledByPolicy");
    }

    // Welcome and Settings share the native LoginItem binding. Serialize a change with
    // any pending StartupTask read, then show both windows what Windows accepted.
    private static readonly SemaphoreSlim Gate = new(1, 1);
    internal static event Action<State>? Changed;

    // Record the first request, never the OS setting. A refusal or later opt-out sticks.
    internal static async Task ApplyDefaultOnceAsync()
    {
        if (Environment.GetEnvironmentVariable("IBIS_TEST_PROFILE") is not null)
            return;
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(@"Software\Ibis");
            const string applied = "OpenAtLoginDefaultApplied";
            if (key.GetValue(applied) is not null)
                return;
            key.SetValue(applied, 1, RegistryValueKind.DWord);
        }
        catch (Exception error) when (StartupAccessFailed(error))
        {
            return;
        }
        await UpdateAsync(true);
    }

    internal static async Task UpdateAsync(bool? requested = null)
    {
        await Gate.WaitAsync();
        try
        {
            var state = requested is { } enabled ? await SetAsync(enabled) : await ReadAsync();
            Changed?.Invoke(state);
        }
        finally
        {
            Gate.Release();
        }
    }

    private static async Task<State> ReadAsync()
    {
        try
        {
            if (!HasPackageIdentity())
                return ReadRun();

            var task = await StartupTask.GetAsync(Name);
            return task.State switch
            {
                StartupTaskState.DisabledByUser => new(false, "startupDisabledByUser"),
                StartupTaskState.DisabledByPolicy => new(false, "startupDisabledByPolicy"),
                StartupTaskState.EnabledByPolicy => new(true, "startupEnabledByPolicy"),
                StartupTaskState.Enabled => new(true),
                _ => new(false),
            };
        }
        catch (Exception error) when (StartupAccessFailed(error))
        {
            return new(null, "startupReadFailed");
        }
    }

    private static async Task<State> SetAsync(bool enabled)
    {
        try
        {
            if (HasPackageIdentity())
            {
                var task = await StartupTask.GetAsync(Name);
                if (enabled && task.State == StartupTaskState.Disabled)
                    await task.RequestEnableAsync();
                else if (!enabled && task.State == StartupTaskState.Enabled)
                    task.Disable();
            }
            else
            {
                SetRun(enabled);
            }
        }
        catch (Exception error) when (StartupAccessFailed(error))
        {
            // Read the effective state below even when Windows rejects a change.
        }

        var state = await ReadAsync();
        return state.IsOn != enabled && state.Reason is null
            ? state with { Reason = "startupChangeFailed" }
            : state;
    }

    private static State ReadRun()
    {
        using var run = Registry.CurrentUser.OpenSubKey(RunKey);
        var command = run?.GetValue(Name, null, RegistryValueOptions.DoNotExpandEnvironmentNames) as string;
        if (command is null || command.Length > MaxRunCommandLength || !string.Equals(command, RunCommand, StringComparison.OrdinalIgnoreCase))
            return new(false);

        using var approval = Registry.CurrentUser.OpenSubKey(ApprovalKey);
        // Explorer uses the low bit of the first byte for a disabled startup item.
        bool disabled = approval?.GetValue(Name) is byte[] { Length: > 0 } data && (data[0] & 1) != 0;
        return disabled ? new(false, "startupDisabledByUser") : new(true);
    }

    private static void SetRun(bool enabled)
    {
        if (enabled)
        {
            string command = RunCommand;
            if (command.Length > MaxRunCommandLength)
                return;
            using var run = Registry.CurrentUser.CreateSubKey(RunKey);
            run.SetValue(Name, command, RegistryValueKind.String);
        }
        else
        {
            using var run = Registry.CurrentUser.OpenSubKey(RunKey, writable: true);
            if (string.Equals(run?.GetValue(Name) as string, RunCommand, StringComparison.OrdinalIgnoreCase))
                run?.DeleteValue(Name, throwOnMissingValue: false);
        }
    }

    private static string RunCommand => $"\"{Environment.ProcessPath ?? throw new InvalidOperationException()}\" {StartupArgument}";

    private static bool StartupAccessFailed(Exception error) => error is COMException or Win32Exception
        or IOException or UnauthorizedAccessException or SecurityException or InvalidOperationException or ArgumentException;

    internal static bool HasPackageIdentity()
    {
        const int insufficientBuffer = 122;
        const int noPackage = 15700;
        uint length = 0;
        return GetCurrentPackageFullName(ref length, 0) switch
        {
            insufficientBuffer => true,
            noPackage => false,
            var error => throw new Win32Exception(error),
        };
    }

    [DllImport("kernel32.dll", ExactSpelling = true)]
    private static extern int GetCurrentPackageFullName(ref uint packageFullNameLength, nint packageFullName);
}
