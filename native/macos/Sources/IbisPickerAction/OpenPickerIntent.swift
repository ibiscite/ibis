import AppIntents
import Foundation

/// The control includes the same action as the app. Its foreground mode
/// routes execution to the app, which supplies the window action.
public struct OpenPickerIntent: AppIntent {
    public static let title = LocalizedStringResource("intent-open-picker", defaultValue: "Open Ibis Picker")
    public static let supportedModes: IntentModes = .foreground(.immediate)
    public static var parameterSummary: some ParameterSummary { Summary("Open Ibis searching for \(\.$query)") }
    @Parameter(title: LocalizedStringResource("intent-search", defaultValue: "Search")) public var query: String?

    public init() {}

    @MainActor
    public func perform() async throws -> some IntentResult {
        guard let open = PickerIntentHost.open else { throw CocoaError(.featureUnsupported) }
        try open(query)
        return .result()
    }
}

public enum PickerIntentHost {
    @MainActor public static var open: ((String?) throws -> Void)?
}

public struct IbisPickerActionPackage: AppIntentsPackage {}
