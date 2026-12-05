// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The unlock sheet: what the full version adds, its price from the App Store, and the ways to
// buy it or get back a purchase. It's the shell's and not the page's, because what's locked is
// on the start screen, which is up before any page is.

import StoreKit
import SwiftUI

struct UnlockView: View {
    /// What was chosen that needs the full version, if that's what brought the sheet up.
    let note: String?

    @ObservedObject private var store = Store.shared
    @Environment(\.purchase) private var purchase
    @Environment(\.dismiss) private var dismiss
    /// A purchase or a restore is with the App Store.
    @State private var working = false
    /// How the last try ended, when that needs saying.
    @State private var message: String?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 28) {
                    header
                    VStack(spacing: 28) {
                        includes
                        buying
                    }
                    .frame(maxWidth: Self.column)
                    .padding(.horizontal, 20)
                    .padding(.bottom, 24)
                }
            }
            .background(Self.surface)
            .ignoresSafeArea(edges: .top)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(store.unlocked ? "Done" : "Close") { dismiss() }
                }
            }
            .toolbarBackground(.hidden, for: .navigationBar)
            .task { await store.loadOffer() }
        }
    }

    /// The widest the text gets: a sheet on an iPad is wider than reads well.
    private static let column: CGFloat = 440
    /// The sheet's own color, which the picture fades into.
    private static let surface = Color(uiColor: .systemBackground)

    /// The icon and the name, over a piece of a negative at its own size, grain and all: what
    /// the app works on. It's dimmed, and fades into the sheet, so the words stay easy to read.
    private var header: some View {
        VStack(spacing: 14) {
            // At the largest text sizes the words need the room more than the picture does.
            if !textSize.isAccessibilitySize {
                Image("Icon")
                    .shadow(color: .black.opacity(0.5), radius: 16, y: 8)
                    .accessibilityHidden(true)
            }
            Text("Reversal Pro")
                .font(.largeTitle.bold())
                .accessibilityAddTraits(.isHeader)
            // Why the sheet is up, when a locked choice brought it: with the name, not the list.
            if let note, !store.unlocked {
                Label(note, systemImage: "lock.fill")
                    .font(.subheadline)
                    .foregroundStyle(.primary.opacity(0.8))
                    .multilineTextAlignment(.center)
                    .padding(.top, -6)
            }
        }
        .padding(.horizontal, 20)
        .padding(.top, 76)
        .padding(.bottom, 8)
        .frame(maxWidth: .infinity)
        .background(alignment: .top) {
            // Not resized: a pixel of the scan is a pixel of the screen.
            Image("UnlockBackdrop")
                .frame(height: Self.backdropHeight)
                .frame(maxWidth: .infinity)
                .clipped()
                .overlay(Color(white: 0.11).opacity(0.35))
                // Darker at the top, so the Close button's glass stays neutral over the picture.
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

    private static let backdropHeight: CGFloat = 300
    /// The feature symbols' column, which grows with them at larger text sizes.
    @ScaledMetric(relativeTo: .body) private var symbolWidth = 26.0
    @Environment(\.dynamicTypeSize) private var textSize

    private var includes: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("Reversal Pro includes")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.secondary)
            feature("sdcard", "Batch and external media import")
            feature("folder", "Work in place, with settings metadata saved next to DNGs")
            feature("square.stack", "Unlimited import volume")
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func feature(_ symbol: String, _ text: String) -> some View {
        // The symbols differ in width: one column for them keeps the words in line.
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Image(systemName: symbol)
                .foregroundStyle(.tint)
                .frame(width: symbolWidth)
                .accessibilityHidden(true)
            Text(text)
        }
    }

    /// What it costs and how it's paid for, with the button: the part to read before buying,
    /// so it's the one that stands out.
    private var buying: some View {
        VStack(spacing: 16) {
            if store.unlocked {
                Label {
                    Text("Reversal Pro unlocked")
                } icon: {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                }
                .font(.headline)
            } else {
                VStack(spacing: 4) {
                    Text("One time purchase")
                        .font(.title3.bold())
                        .padding(.bottom, 2)
                    Text("At a price of a single roll of film")
                        .foregroundStyle(.secondary)
                    Text("No subscription")
                }
                .font(.callout)
                .multilineTextAlignment(.center)
                .accessibilityElement(children: .combine)
                offer
                if let message {
                    Text(message)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                Button("Restore Purchases") { restore() }
                    .font(.footnote)
                    .frame(minHeight: 30)
                    .disabled(working)
            }
        }
        .padding(20)
        .frame(maxWidth: .infinity)
        .background(Color(uiColor: .secondarySystemBackground), in: RoundedRectangle(cornerRadius: 20, style: .continuous))
    }

    @ViewBuilder private var offer: some View {
        switch store.offer {
        case .loading:
            HStack(spacing: 8) {
                ProgressView()
                Text("Getting the price…").foregroundStyle(.secondary)
            }
            .frame(minHeight: 50)
        case .ready(let product):
            Button { buy(product) } label: {
                HStack(spacing: 8) {
                    if working { ProgressView() }
                    Text("Buy for \(product.displayPrice)").font(.headline)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6)
            }
            .buttonStyle(.borderedProminent)
            .disabled(working)
        case .unreachable: noOffer(Self.unreachable)
        case .unavailable: noOffer("Reversal Pro isn't available right now")
        }
    }

    private static let unreachable = "Could not reach the App Store"

    @ViewBuilder private func noOffer(_ why: String) -> some View {
        Text(why).foregroundStyle(.secondary)
        Button("Try Again") { Task { await store.loadOffer() } }
    }

    private func buy(_ product: Product) {
        run("Could not complete the purchase") {
            switch try await store.finish(try await purchase(product)) {
            case .unlocked, .canceled: nil
            case .pending: "Waiting for approval. Reversal Pro unlocks when the purchase is approved"
            case .unlisted: "The purchase went through, but the App Store doesn't list it yet. Choose Restore Purchases"
            }
        }
    }

    private func restore() {
        run("Could not restore purchases") {
            try await store.restore() ? nil : "No purchase to restore for this Apple Account"
        }
    }

    /// One request to the App Store at a time. It returns what to say when it's over, if
    /// anything; a sheet the user closed themselves has nothing to explain. `failure` names
    /// what didn't happen, ahead of the App Store's own reason.
    private func run(_ failure: String, _ request: @escaping () async throws -> String?) {
        working = true
        message = nil
        Task {
            do {
                message = try await request()
            } catch StoreKitError.userCancelled {
            } catch StoreKitError.networkError {
                message = Self.unreachable
            } catch {
                Store.log.error("\(failure, privacy: .public): \(String(describing: error), privacy: .public)")
                message = "\(failure): \(error.localizedDescription)"
            }
            working = false
        }
    }
}
