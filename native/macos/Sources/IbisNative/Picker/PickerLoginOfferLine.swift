import SwiftUI

struct PickerLoginOfferLine: View {
    let grid: PickerGrid
    let answer: (LoginOffer.Answer) -> Void

    var body: some View {
        HStack(spacing: 10 * grid.s) {
            Text(PickerWords.text(.loginOffer))
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Button(PickerWords.text(.loginOfferTurnOn)) { answer(.turnOn) }
                .focusable(false)
                .accessibilityIdentifier("ibis.picker.login-offer.turn-on")
            Button(PickerWords.text(.loginOfferNotNow)) { answer(.notNow) }
                .focusable(false)
                .accessibilityIdentifier("ibis.picker.login-offer.not-now")
        }
        .buttonStyle(.link)
        .font(grid.font(12))
        .padding(.leading, grid.title)
        .padding(.trailing, grid.trailing)
        .frame(maxWidth: .infinity, alignment: .leading)
        .frame(height: grid.heading)
    }
}
