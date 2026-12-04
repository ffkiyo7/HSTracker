//
//  DeckRecordLabelCache.swift
//  HSTracker
//
//  Fork only (Perf P1, dev 143db6f3): the player tracker's win / loss label
//  used to cost a Realm fetch plus a walk over the deck's statistics on every
//  refresh, and refreshes now come up to once a frame.
//

import Foundation

/// Which of a deck's games the tracker's win / loss figures count (fork): the
/// mode of the game being played, split by format for ranked and casual. In the
/// menu, or before the game's mode is known, it is the mode and format of the
/// deck's last saved game, and every game when the deck has none.
struct StatsBucket: Equatable {
    let mode: GameMode
    let format: Format?

    static let all = StatsBucket(mode: .all, format: nil)

    init(mode: GameMode, format: Format?) {
        switch mode {
        case .ranked, .casual:
            self.mode = mode
            self.format = format == .unknown || format == .all ? nil : format
        case .none, .all, .spectator, .battlegrounds, .mercenaries:
            self.mode = .all
            self.format = nil
        default:
            self.mode = mode
            self.format = nil
        }
    }

    /// The game being played, nil in the menu or while its mode is unknown.
    /// Reads only cached values (no HearthMirror call), since this runs on
    /// every tracker refresh.
    static func live(game: Game) -> StatsBucket? {
        guard !game.isInMenu else { return nil }
        let bucket = StatsBucket(mode: GameMode(gameType: game.currentGameType), format: game.currentFormat)
        return bucket == .all ? nil : bucket
    }

    /// `live` when there is one, else the deck's last saved game's. Games are
    /// appended as they end, so the list's last one is the latest.
    static func resolve(live: StatsBucket?, deck: Deck) -> StatsBucket {
        if let live {
            return live
        }
        if let last = deck.gameStats.last {
            return StatsBucket(mode: last.gameMode, format: last.format)
        }
        return .all
    }

    func record(of deck: Deck, against opponentClass: CardClass = .neutral) -> StatsDeckRecord {
        return StatsHelper.getDeckRecord(deck: deck, againstClass: opponentClass, mode: mode, format: format)
    }
}

/// Main thread only, like the refresh that reads it. The label only moves when
/// a game is saved or the decks are reloaded, so it is cached per deck id and
/// dropped on `reload_decks`, whenever `gameEnded` flips, and on
/// `statisticsChanged()`. The zone header's records (`TrackerHeaderStats`) key
/// their own cache on `generation(gameEnded:)`, so both drop at the same moments.
final class DeckRecordLabelCache {
    static let shared = DeckRecordLabelCache()

    private var cached: (deckId: String, live: StatsBucket?, label: String)?
    private var gameEnded = false
    private var generation = 0
    private var observer: NSObjectProtocol?

    init() {
        observer = NotificationCenter.default.addObserver(
            forName: NSNotification.Name(rawValue: Events.reload_decks),
            object: nil, queue: OperationQueue.main) { [weak self] _ in
                self?.invalidate()
        }
    }

    deinit {
        if let observer {
            NotificationCenter.default.removeObserver(observer)
        }
    }

    func invalidate() {
        cached = nil
        generation &+= 1
    }

    /// A deck's statistics were written or deleted. Neither posts
    /// `reload_decks`, and nothing else is sure to refresh the trackers after
    /// either, so this asks for one.
    func statisticsChanged() {
        invalidate()
        AppDelegate.instance().coreManager.game.updateTrackers()
    }

    /// Bumped on every invalidation, a `gameEnded` flip included.
    func generation(gameEnded: Bool) -> Int {
        if self.gameEnded != gameEnded {
            self.gameEnded = gameEnded
            invalidate()
        }
        return generation
    }

    func label(for deckId: String, gameEnded: Bool, live: StatsBucket?) -> String? {
        _ = generation(gameEnded: gameEnded)
        if let cached, cached.deckId == deckId, cached.live == live {
            return cached.label
        }
        guard let deck = RealmHelper.getDeck(with: deckId) else { return nil }
        let record = StatsBucket.resolve(live: live, deck: deck).record(of: deck)
        let label = StatsHelper.getDeckManagerRecordLabel(record: record)
        cached = (deckId, live, label)
        return label
    }
}
