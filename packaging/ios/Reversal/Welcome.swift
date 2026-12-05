// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// What Reversal is for, said once: before the first scans are in, in place of the start screen.
// It's here and not in the page because the page only loads once a folder is open.

import SwiftUI

enum Welcome {
    private static let seenKey = "welcomeSeen"

    /// Kept with the app's other settings, which last as long as the app is installed.
    static var seen: Bool {
        get { UserDefaults.standard.bool(forKey: seenKey) }
        set { UserDefaults.standard.set(newValue, forKey: seenKey) }
    }

    /// Whether the start screen opens with it: only until it's been read, and only in an app
    /// that hasn't opened scans yet. Someone who has knows what Reversal does, and it stays
    /// away for good: also once their rolls are deleted, or their last folder is gone.
    static func isDue(lastFolder: URL?) -> Bool {
        guard !seen else { return false }
        if lastFolder != nil || !Library.rolls().isEmpty { seen = true }
        return !seen
    }
}

struct WelcomeView: View {
    let done: () -> Void
    /// The symbols' column, which grows with them at larger text sizes.
    @ScaledMetric(relativeTo: .title) private var symbolWidth = 40.0

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Welcome to Reversal")
                        .font(.largeTitle.bold())
                        .accessibilityAddTraits(.isHeader)
                    Text("Film negative scans in, positive DNGs out")
                        .font(.title3)
                        .foregroundStyle(.secondary)
                }
                point(
                    "film", "Converts negatives",
                    "Turns a scan of a color or black and white negative into a positive DNG")
                point(
                    "camera", "Start from camera scans",
                    "Negatives photographed with a digital camera, as camera raw or DNG. Keep some clear film edge in the scan: it sets the color"
                )
                point(
                    "slider.horizontal.3", "Finish in your raw editor",
                    "Each DNG opens there as an ordinary photo, ready to edit. Your scans are never changed")
            }
            .frame(maxWidth: 440, alignment: .leading)
            .padding(.horizontal, 28)
            .padding(.top, 44)
            .padding(.bottom, 16)
            .frame(maxWidth: .infinity)
        }
        .safeAreaInset(edge: .bottom) {
            Button(action: done) {
                Text("Continue").font(.headline).frame(maxWidth: .infinity).padding(.vertical, 6)
            }
            .buttonStyle(.borderedProminent)
            .frame(maxWidth: 440)
            .padding(.horizontal, 28)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity)
            .background(.bar)
        }
    }

    /// One thing to know. Its picture says nothing its heading doesn't, so it reads as one
    /// element, without the picture.
    private func point(_ symbol: String, _ title: String, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 16) {
            Image(systemName: symbol)
                .font(.title)
                .foregroundStyle(.tint)
                .frame(width: symbolWidth)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.headline)
                Text(text).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }
}
