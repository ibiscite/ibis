using Microsoft.UI.Xaml;
using System.Runtime.InteropServices;
using Windows.ApplicationModel.DataTransfer;
using Windows.Foundation;

namespace IbisPicker;

// One per owner window. Windows requests the payload after Show returns.
internal sealed class SharePresenter : IDisposable
{
    private DataTransferManager? transferManager;
    private TypedEventHandler<DataTransferManager, DataRequestedEventArgs>? shareData;

    internal bool Show(Window owner, string title, Action<DataPackage> populate)
    {
        try
        {
            Dispose();
            nint window = WinRT.Interop.WindowNative.GetWindowHandle(owner);
            var interop = DataTransferManager.As<IDataTransferManagerInterop>();
            var iid = new Guid("A5CAEE9B-8708-49D1-8D36-67D25A8DA00C");
            nint pointer = interop.GetForWindow(window, ref iid);
            try { transferManager = WinRT.MarshalInterface<DataTransferManager>.FromAbi(pointer); }
            finally { Marshal.Release(pointer); }
            shareData = (_, args) =>
            {
                args.Request.Data.Properties.Title = title;
                populate(args.Request.Data);
                args.Request.Data.RequestedOperation = DataPackageOperation.Copy;
            };
            transferManager.DataRequested += shareData;
            interop.ShowShareUIForWindow(window);
            return true;
        }
        catch (Exception error) when (error is COMException or InvalidCastException or PlatformNotSupportedException)
        {
            Dispose();
            return false;
        }
    }

    public void Dispose()
    {
        if (transferManager is not null && shareData is not null)
            transferManager.DataRequested -= shareData;
        transferManager = null;
        shareData = null;
    }

    [ComImport, Guid("3A3DCD6C-3EAB-43DC-BCDE-45671CE800C8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IDataTransferManagerInterop
    {
        nint GetForWindow(nint hwnd, ref Guid iid);
        void ShowShareUIForWindow(nint hwnd);
    }
}
