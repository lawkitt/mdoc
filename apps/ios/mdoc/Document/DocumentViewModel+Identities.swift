import Foundation
import MdocFFI

/// Identities as a drawer (2026-11-06 grill, round 2): the list's state
/// buttons, Replace N, Looks like, and Select's bulk Replace, Keep and Same
/// as. Every change goes through the same core calls as the review bar and
/// offers Undo in a toast.
extension DocumentViewModel {
    /// "15 names · 4 to review".
    var identityCounts: (total: Int, toReview: Int) {
        let identities = snapshot.identities
        return (identities.count, identities.filter { $0.state == .proposed }.count)
    }

    /// Merge hints whose two identities are both still there: the Looks
    /// like cards.
    var identityHints: [(hint: LinkHint, from: Identity, into: Identity)] {
        snapshot.mergeHints.compactMap { hint in
            guard let from = snapshot.identities.first(where: { $0.id == hint.fromID }),
                  let into = snapshot.identities.first(where: { $0.id == hint.intoID }) else { return nil }
            return (hint, from, into)
        }
    }

    /// The round state button: a proposed name is replaced; after that it
    /// switches between Replaced and Kept.
    func toggle(_ identity: Identity) {
        guard identity.state != .replaced || offersKeep else { return }
        let decision: Decision = identity.state == .replaced ? .keep : .replace
        decide(identities: [identity.id], decision)
    }

    /// Replace or Keep every mention of each identity, one undo step each;
    /// the toast's Undo takes them all back.
    func decide(identities ids: [IdentityID], _ decision: Decision, asked: Bool = false) {
        guard !reviewWaitsForJob(), !ids.isEmpty, decision != .keep || offersKeep else { return }
        if decision == .keep, !asked, asksAboutOthers(ids, notAName: false) { return }
        let names = ids.compactMap { id in
            decision == .keep ? shownMention(of: id)?.original
                : snapshot.identities.first { $0.id == id }?.primaryWording
        }
        var steps = 0
        for id in ids {
            let before = snapshot.undoStep?.id
            guard let first = shownMention(of: id) else { continue }
            guard decide(first.id, decision, scope: .all) else { break }
            if snapshot.undoStep?.id != before { steps += 1 }
        }
        guard steps > 0 else { return }
        Haptics.decision()
        let verb = decision == .replace ? String(localized: "Replaced") : String(localized: "Kept")
        let text = names.count == 1
            ? "\(verb) \(names[0])"
            : (decision == .replace ? String(localized: "\(steps) replaced") : String(localized: "\(steps) kept"))
        toast = undoToast(text + leftToReview(of: ids), steps: steps)
    }

    /// The mention by which a decision goes to all of a name. Keep and Not a
    /// name take only the same words: those that the name's row shows.
    /// Where no mention has those, the first one's: `asksAboutOthers`.
    private func shownMention(of id: IdentityID) -> Candidate? {
        let words = snapshot.identities.first { $0.id == id }?.primaryWording
        let mentions = snapshot.mentions(of: id)
        return mentions.first { $0.original == words } ?? mentions.first
    }

    /// Where only somebody else is left under a name, its row still shows the
    /// name: before Keep or Not a name shows the other's words to the AI, the
    /// list names them and asks. Whether it does.
    private func asksAboutOthers(_ ids: [IdentityID], notAName: Bool) -> Bool {
        let others = ids.compactMap { id -> String? in
            let shown = snapshot.identities.first { $0.id == id }?.primaryWording
            guard let words = shownMention(of: id)?.original, words != shown else { return nil }
            return "“\(words)”"
        }
        guard !others.isEmpty else { return false }
        showing = ShowsOthers(ids: ids, words: others.formatted(.list(type: .and)), notAName: notAName)
        return true
    }

    /// The user's yes to that question.
    func showOthers(_ asked: ShowsOthers) {
        showing = nil
        if asked.notAName {
            notAName(identities: asked.ids, asked: true)
        } else {
            decide(identities: asked.ids, .keep, asked: true)
        }
    }

    /// How many places Keep and Not a name change on all of the name of
    /// `candidate`, where those are fewer than it has: only the same words.
    func fewer(for candidate: Candidate) -> Int? {
        if let known = leaving[candidate.id] { return known }
        let all = snapshot.identities.first { $0.id == candidate.identityID }?.mentionCount ?? 1
        let places = all > 1 ? try? session.leaves(candidate.id, scope: .all) : nil
        let fewer = places.flatMap { $0 > 0 && $0 < all ? $0 : nil }
        leaving.updateValue(fewer, forKey: candidate.id)
        return fewer
    }

    /// The same from the name's row in the list.
    func fewer(ofName id: IdentityID) -> Int? {
        if let known = leaving[id] { return known }
        let fewer = shownMention(of: id).flatMap { self.fewer(for: $0) }
        leaving.updateValue(fewer, forKey: id)
        return fewer
    }

    /// Keep on all of a name, where it changes only `places` of them.
    static func keepText(_ places: Int) -> String {
        places == 1 ? String(localized: "Keep · 1 place") : String(localized: "Keep · \(places) places")
    }

    /// Not a name, with the places where those are fewer than chosen.
    static func notANameText(_ places: Int?) -> String {
        switch places {
        case nil: String(localized: "Not a name")
        case 1?: String(localized: "Not a name · 1 place")
        case let places?: String(localized: "Not a name · \(places) places")
        }
    }

    /// Not a name for every mention of each identity (ADR 0122), one undo
    /// step each; the toast's Undo takes them all back.
    func notAName(identities ids: [IdentityID], asked: Bool = false) {
        guard !reviewWaitsForJob(), !ids.isEmpty else { return }
        if !asked, asksAboutOthers(ids, notAName: true) { return }
        let names = ids.compactMap { shownMention(of: $0)?.original }
        var steps = 0
        for id in ids {
            guard let first = shownMention(of: id) else { continue }
            let before = snapshot.undoStep?.id
            guard perform({ try session.notAName(first.id, scope: .all) }) else { break }
            if snapshot.undoStep?.id != before { steps += 1 }
        }
        guard steps > 0 else { return }
        Haptics.decision()
        let text = names.count == 1
            ? String(localized: "Not a name: \(names[0])")
            : String(localized: "\(steps) marked Not a name")
        toast = undoToast(text, steps: steps)
    }

    /// Select › Same as: every selected identity joins the one mentioned
    /// most, which keeps its alias.
    func merge(_ ids: [IdentityID]) -> Bool {
        let identities = ids.compactMap { id in snapshot.identities.first { $0.id == id } }
        guard identities.count > 1, !reviewWaitsForJob(),
              let target = identities.filter({ $0.state != .kept }).max(by: { $0.mentionCount < $1.mentionCount }) else { return false }
        let others = identities.filter { $0.id != target.id }
        return link(others, into: target) { String(localized: "Same as \(target.primaryWording)") }
    }

    // MARK: Drag-to-merge

    /// Whether `dragged`, a row being dragged, may drop on `target`'s row:
    /// another name of this document (ADR 0106), of the same category. A row
    /// takes no drop of itself, nor anything that isn't one of the names; nor
    /// does a kept one, which is nobody's alias.
    func canMerge(_ dragged: IdentityID?, into target: IdentityID) -> Bool {
        guard let dragged, dragged != target else { return false }
        let names = snapshot.identities
        guard let from = names.first(where: { $0.id == dragged }) else { return false }
        return names.contains { $0.id == target && $0.state != .kept && $0.category == from.category }
    }

    /// A name dropped on another: it joins the target, which keeps its alias
    /// (the core's link, as desktop's drag, ADR 0025). No confirmation:
    /// "PERSON_3 is now PERSON_1", which Separate takes back.
    func dragMerge(_ dragged: IdentityID, into target: IdentityID) {
        guard canMerge(dragged, into: target) else { return }
        link(dragged, into: target) { from, into in String(localized: "\(from.alias) is now \(into.alias)") }
    }

    /// The Select demo (ADR 0114): the first time Select opens with two
    /// names or more, until the first drag-merge or Same as, or until it is
    /// dismissed.
    var offersSelectDemo: Bool {
        snapshot.identities.count >= 2 && ReviewHint.teachable.contains(.dragMerge)
    }

    /// A tap on a name in the list: the bar's full view on its first
    /// undecided mention, or its first.
    func openIdentity(_ id: IdentityID) {
        let mentions = sortedMentions(of: id)
        guard let first = mentions.first(where: { $0.state == .proposed }) ?? mentions.first else { return }
        open(first.id)
        updateReview {
            $0.setExpanded(true)
            $0.revealReviewed()
        }
    }

    /// " · 1 to review" after an action on all of some names, or of the
    /// document's: what it left to decide.
    func leftToReview(of ids: [IdentityID]? = nil) -> String {
        let left = snapshot.candidates.filter { $0.state == .proposed && ids?.contains($0.identityID) ?? true }.count
        return left == 0 ? "" : " · " + String(localized: "\(left) to review")
    }

    private func undoToast(_ text: String, steps: Int) -> ToastMessage {
        ToastMessage(text: text, actionTitle: String(localized: "Undo")) { [weak self] in
            for _ in 0..<steps { self?.undoTapped() }
        }
    }
}

/// Keep, or Not a name, on names of the list whose places have other words
/// than their rows show.
struct ShowsOthers {
    let ids: [IdentityID]
    /// What the AI will see: "“Bob Roe”".
    let words: String
    let notAName: Bool
}
