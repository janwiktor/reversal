// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The top of the app's own sheets, the welcome and the unlock sheet: the icon and a title over a
// piece of a negative at its own size, grain and all, which is what the app works on. The picture
// is dimmed, and fades into the sheet, so the words stay easy to read.

import SwiftUI

struct SheetHeader<Detail: View>: View {
    let title: String
    /// Room above the icon: more where a toolbar's button sits over the picture.
    var top: CGFloat = 56
    /// What goes under the title, centered with it.
    @ViewBuilder var detail: Detail

    @Environment(\.dynamicTypeSize) private var textSize

    /// The sheet's own color, which the picture fades into.
    static var surface: Color { Color(uiColor: .systemBackground) }
    private static var backdropHeight: CGFloat { 300 }

    var body: some View {
        VStack(spacing: 14) {
            // At the largest text sizes the words need the room more than the picture does.
            if !textSize.isAccessibilitySize {
                Image("Icon")
                    .shadow(color: .black.opacity(0.5), radius: 16, y: 8)
                    .accessibilityHidden(true)
            }
            Text(title)
                .font(.largeTitle.bold())
                .multilineTextAlignment(.center)
                .accessibilityAddTraits(.isHeader)
            detail
                .multilineTextAlignment(.center)
                .padding(.top, -6)
        }
        .padding(.horizontal, 20)
        .padding(.top, top)
        .padding(.bottom, 8)
        .frame(maxWidth: .infinity)
        .background(alignment: .top) {
            // Not resized: a pixel of the scan is a pixel of the screen.
            Image("SheetBackdrop")
                .frame(height: Self.backdropHeight)
                .frame(maxWidth: .infinity)
                .clipped()
                .overlay(Color(white: 0.11).opacity(0.35))
                // Darker at the top, so a toolbar button's glass stays neutral over the picture.
                .overlay(alignment: .top) {
                    LinearGradient(colors: [.black.opacity(0.35), .clear], startPoint: .top, endPoint: .bottom)
                        .frame(height: 100)
                }
                .overlay(LinearGradient(
                    stops: [.init(color: .clear, location: 0.25), .init(color: Self.surface, location: 0.95)],
                    startPoint: .top, endPoint: .bottom))
                .accessibilityHidden(true)
        }
    }
}
