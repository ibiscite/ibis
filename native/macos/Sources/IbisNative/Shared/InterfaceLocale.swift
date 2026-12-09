import Foundation

extension PickerWords {
    /// The locale for the dates and numbers Ibis shows: the interface
    /// language, with the person's own region for order and the clock, and
    /// Latin digits, as citations, keys and pages use (decision 0080). Not
    /// `Locale.current`, which may name a language Ibis does not speak.
    static let locale = interfaceLocale(language, region: Locale.current.region)

    static func interfaceLocale(_ language: Language, region: Locale.Region?) -> Locale {
        var components = Locale.Components(identifier: language.rawValue)
        if let region { components.region = region }
        components.numberingSystem = Locale.NumberingSystem("latn")
        return Locale(components: components)
    }
}
