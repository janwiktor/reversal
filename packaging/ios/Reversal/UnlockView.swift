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
            List {
                if let note, !store.unlocked {
                    Section { Label(note, systemImage: "lock.fill") }
                }
                Section {
                    Label("Batch and external media import", systemImage: "sdcard")
                    Label("Work in place, with settings metadata saved next to DNGs", systemImage: "folder")
                    Label("Unlimited import volume", systemImage: "square.stack")
                } header: {
                    Text("Reversal Pro includes")
                } footer: {
                    Text("One time purchase, at a price of a single roll of film. No subscription")
                }
                Section {
                    if store.unlocked {
                        Label("Reversal Pro unlocked", systemImage: "checkmark.circle.fill")
                    } else {
                        offer
                        Button("Restore Purchases") { restore() }.disabled(working)
                    }
                } footer: {
                    if let message, !store.unlocked { Text(message) }
                }
            }
            .navigationTitle("Reversal Pro")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(store.unlocked ? "Done" : "Close") { dismiss() }
                }
            }
            .task { await store.loadOffer() }
        }
    }

    @ViewBuilder private var offer: some View {
        switch store.offer {
        case .loading:
            HStack(spacing: 8) {
                ProgressView()
                Text("Getting the price…").foregroundStyle(.secondary)
            }
        case .ready(let product):
            Button { buy(product) } label: {
                HStack {
                    Text("Buy for \(product.displayPrice)").fontWeight(.semibold)
                    if working {
                        Spacer()
                        ProgressView()
                    }
                }
            }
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
