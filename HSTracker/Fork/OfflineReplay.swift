//
//  OfflineReplay.swift
//  HSTracker
//
//  Fork only, Debug only: the switch the Golden Oracle exporter
//  (HSTrackerTests/GoldenOracleExportTests.swift) turns on while it replays
//  recorded logs through the live parsing pipeline of the test host. Every
//  branch on it is wrapped in `#if DEBUG`, so a Release build has neither the
//  symbol nor the behaviour (docs/tasks/stage1-golden-oracle/golden-oracle-exporter.md).
//

#if DEBUG
enum OfflineReplay {
    static var isActive = false
    /// 离线 Rewind 同步回调：接收 (playTime, rewindTime)，由导出器同步重放
    static var onRewind: ((LogDate, LogDate) -> Void)?
    /// SecretsManager 延迟检查队列（handleAvengeAsync / entityDamage）
    private static var deferredChecks: [() -> Void] = []
    /// Checks that found the game not ready yet (the turn queue before the
    /// mulligan is done, a hero before its player entity exists): they run
    /// again at the start of the next drain, the way the live code's polling
    /// loop would pick them up a moment later.
    private static var postponedChecks: [() -> Void] = []
    /// 诊断计数：验证 syncStats / Realm 持久化在离线模式下从未触发
    static var blockedSyncStatsCount = 0
    static var blockedRealmWriteCount = 0

    static func enqueueDeferredCheck(_ check: @escaping () -> Void) {
        deferredChecks.append(check)
    }

    /// Only from inside a check that is being drained: hands it to the next drain.
    static func postponeToNextDrain(_ check: @escaping () -> Void) {
        postponedChecks.append(check)
    }

    static func drainDeferredChecks() {
        if !postponedChecks.isEmpty {
            deferredChecks.insert(contentsOf: postponedChecks, at: 0)
            postponedChecks.removeAll(keepingCapacity: true)
        }
        while !deferredChecks.isEmpty {
            let batch = deferredChecks
            deferredChecks.removeAll(keepingCapacity: true)
            for check in batch { check() }
        }
    }

    static var pendingCheckCount: Int {
        return deferredChecks.count + postponedChecks.count
    }

    static func clearDeferredChecks() {
        deferredChecks.removeAll()
        postponedChecks.removeAll()
    }

    static func resetRuntime() {
        clearDeferredChecks()
        blockedSyncStatsCount = 0
        blockedRealmWriteCount = 0
    }
}
#endif
