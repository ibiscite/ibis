import SwiftUI

struct WhyFormatPopover: View {
    @ObservedObject var store: PickerStore
    let why: PickerWhyFormat

    var body: some View {
        let grid = PickerGrid(s: store.scale)
        ViewThatFits(in: .vertical) {
            content(grid)
            ScrollView { content(grid) }
        }
        .frame(width: 360 * grid.s)
        .frame(maxHeight: 390 * grid.s)
    }

    private func content(_ grid: PickerGrid) -> some View {
        VStack(alignment: .leading, spacing: 10 * grid.s) {
            Text(why.title)
                .pickerText(.panelTitle, grid)
                .accessibilityAddTraits(.isHeader)
            Text(why.reason)
                .fixedSize(horizontal: false, vertical: true)
            ForEach(why.options, id: \.format) { option in
                Divider()
                VStack(alignment: .leading, spacing: 6 * grid.s) {
                    Text(option.label).pickerText(.quiet, grid)
                    Text(option.name).fontWeight(.semibold)
                    if let text = option.text {
                        Text(text)
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if !option.current || option.makeDefault != nil {
                        HStack {
                            if !option.current {
                                Button(why.useOnceLabel) {
                                    store.closeWhyFormat()
                                    store.useFormatOnce(option.useOnce)
                                }
                            }
                            if let request = option.makeDefault {
                                Button(why.makeDefaultLabel) {
                                    store.closeWhyFormat()
                                    store.changeFormat(request)
                                }
                            }
                        }
                    }
                }
            }
        }
        .pickerText(.body, grid)
        .padding(16 * grid.s)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
