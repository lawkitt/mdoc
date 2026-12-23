import Foundation
import Observation
import UIKit

/// What the Restore with mdoc sheet shows.
enum RestoreSheet {
    case ready(RestoreViewModel)
    /// Nothing was shared as text.
    case noText
    /// mdoc's Vault or its key could not be opened: the error's own words.
    case failed(String)

    @MainActor
    static func make(
        text: String?, store: () throws -> any ReplyStore
    ) -> RestoreSheet {
        guard let text else { return .noText }
        do {
            return .ready(RestoreViewModel(store: try store(), reply: text))
        } catch {
            return .failed(error.localizedDescription)
        }
    }
}

/// Restores a shared AI reply in place for the Restore with mdoc extension,
/// and saves it in the Vault for the app to list. It uses one place at a
/// time, a Project or an Unfiled document, so aliases from different
/// places never mix (ADR 0084's rule). The one place whose copies for AI
/// carried the reply's aliases is only a guess, which a delete or a role
/// word can make wrong: it is shown, and nothing restores until the user
/// confirms it or picks another (#1781, #2032). It needs no model.
@MainActor
@Observable
final class RestoreViewModel {
    let reply: String
    private let store: any ReplyStore
    private(set) var places: RestorePlaces
    /// Where the reply seems to come from, until the user confirms it or
    /// picks a place.
    private(set) var suggested: RestorePlace?
    /// The place the user confirmed or picked: nothing restores, copies or
    /// saves without one.
    private(set) var selected: RestorePlace?
    private(set) var result: RestoreResult?
    private(set) var errorMessage: String?
    /// The reply as saved with the selected place.
    private(set) var saved: SavedReply?
    /// The restored text shown was copied.
    private(set) var copied = false

    init(store: any ReplyStore, reply: String) {
        self.store = store
        self.reply = reply
        let places = store.places()
        self.places = places
        // Suggested only when one place sent its aliases: with none or
        // several, or where they went could not be read, the user picks.
        let sent = try? store.sentFrom(reply)
        unread = sent == nil
        suggested = sent.flatMap(places.only)
        restore()
    }

    /// Where the reply's aliases went could not be read.
    private let unread: Bool

    var selectedName: String? {
        selected.flatMap(places.name(of:))
    }

    /// The one tap: restores with the place shown, by its id, however the
    /// Vault changed since, or says why not. It never guesses again.
    func confirm() {
        guard let suggested else { return }
        select(suggested)
    }

    /// Restores with `place`; the one selected already only when it has not
    /// restored, to try again.
    func select(_ place: RestorePlace) {
        guard place != selected || result == nil else { return }
        suggested = nil
        selected = place
        saved = nil
        copied = false
        restore()
    }

    private func restore() {
        guard let selected else {
            result = nil
            errorMessage =
                if suggested != nil {
                    nil
                } else if places.isEmpty {
                    CoreError.noProject.errorDescription
                } else if unread {
                    String(localized: "mdoc could not read where this text was copied from. Choose the Project or document it came from.")
                } else {
                    String(localized: "Choose the Project or document this text came from.")
                }
            return
        }
        do {
            result = try store.restore(reply, with: selected)
            errorMessage = nil
        } catch {
            result = nil
            refused(error)
        }
    }

    /// Says why, and lists the places there are now. A place that is gone,
    /// or a document filed since, is not offered again, and what it restored
    /// goes with it: the user picks another.
    private func refused(_ error: any Error) {
        errorMessage = error.localizedDescription
        places = store.places()
        guard let selected, !places.contains(selected) else { return }
        self.selected = nil
        result = nil
        copied = false
    }

    /// Saves the reply, as received, with the selected place: the app lists
    /// it there and shows it restored. Once per place.
    func save() {
        guard let selected, saved == nil else { return }
        do {
            let title = String(localized: "Reply to \(selectedName ?? "")")
            saved = try store.save(reply, with: selected, title: title)
            errorMessage = nil
        } catch {
            refused(error)
        }
    }

    func copy(to pasteboard: UIPasteboard = .general) {
        guard let result else { return }
        RestoredPasteboard.copy(result.text, to: pasteboard)
        copied = true
    }
}
