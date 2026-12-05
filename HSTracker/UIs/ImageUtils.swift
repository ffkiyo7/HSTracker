/*
 * This file is part of the HSTracker package.
 * (c) Benjamin Michotte <bmichotte@gmail.com>
 *
 * For the full copyright and license information, please view the LICENSE
 * file that was distributed with this source code.
 *
 * Created on 16/02/16.
 */

import AppKit
import Foundation
import HearthMirror

extension Settings {
    static let image_disk_cache_limit_mb = "image_disk_cache_limit_mb"

    @UserDefault(key: Settings.image_disk_cache_limit_mb, defaultValue: 100)
    static var imageDiskCacheLimitMB: Int

    static var effectiveImageDiskCacheLimitBytes: Int64 {
        Int64(max(10, imageDiskCacheLimitMB)) * 1024 * 1024
    }
}

enum ImageLoadPriority: Int {
    case bulk = 0
    case interactive = 1
}

final class ImageLoadToken: @unchecked Sendable {
    let id: UUID
    private let cancelAction: (UUID) -> Void
    private let lock = NSLock()
    private var isCancelled = false

    init(id: UUID = UUID(), cancelAction: @escaping (UUID) -> Void) {
        self.id = id
        self.cancelAction = cancelAction
    }

    func cancel() {
        lock.lock()
        if isCancelled {
            lock.unlock()
            return
        }
        isCancelled = true
        lock.unlock()
        cancelAction(id)
    }
}

struct ImageDownloadResult {
    let image: NSImage?
    let data: Data?
    let statusCode: Int?
    let error: Error?
}

final class DiskCacheTrimmer {
    struct TrimResult: Equatable {
        let scannedFiles: Int
        let deletedFiles: Int
        let bytesBefore: Int64
        let bytesAfter: Int64
    }

    // Only manage card-render/art/hero directories; Paths.tiles is deliberately excluded
    // because deck-tracker rows rely on small tile images and must not be evicted on startup.
    static let defaultManagedDirectories: [URL] = [
        Paths.cards,
        Paths.cardsBG,
        Paths.arts,
        Paths.heroes
    ]

    static let defaultWriteBytesThreshold: Int64 = 2 * 1024 * 1024
    static let defaultWriteCountThreshold: Int = 20
    static let defaultTouchStaleInterval: TimeInterval = 3600

    let managedDirectories: [URL]
    private let managedDirectoryPrefixes: [String]
    private let limitBytesProvider: () -> Int64
    private let writeBytesThreshold: Int64
    private let writeCountThreshold: Int
    private let touchStaleInterval: TimeInterval

    private let queue = DispatchQueue(label: "net.hearthsim.hstracker.image.diskcache", qos: .utility)
    private let stateLock = NSLock()
    private var pendingWriteBytes: Int64 = 0
    private var pendingWriteCount: Int = 0
    private var trimScheduled = false

    init(managedDirectories: [URL] = DiskCacheTrimmer.defaultManagedDirectories,
         limitBytesProvider: @escaping () -> Int64 = { Settings.effectiveImageDiskCacheLimitBytes },
         writeBytesThreshold: Int64 = DiskCacheTrimmer.defaultWriteBytesThreshold,
         writeCountThreshold: Int = DiskCacheTrimmer.defaultWriteCountThreshold,
         touchStaleInterval: TimeInterval = DiskCacheTrimmer.defaultTouchStaleInterval) {
        self.managedDirectories = managedDirectories
        self.managedDirectoryPrefixes = managedDirectories.map { Self.normalizedDirectoryPrefix($0) }
        self.limitBytesProvider = limitBytesProvider
        self.writeBytesThreshold = max(1, writeBytesThreshold)
        self.writeCountThreshold = max(1, writeCountThreshold)
        self.touchStaleInterval = touchStaleInterval
    }

    func isManaged(fileURL: URL) -> Bool {
        let normalizedPath = fileURL.resolvingSymlinksInPath().standardizedFileURL.path
        return managedDirectoryPrefixes.contains { normalizedPath.hasPrefix($0) }
    }

    func touchIfStale(fileURL: URL, now: Date = Date()) {
        guard isManaged(fileURL: fileURL) else { return }
        if let attrs = try? FileManager.default.attributesOfItem(atPath: fileURL.path),
           let modDate = attrs[.modificationDate] as? Date,
           now.timeIntervalSince(modDate) <= touchStaleInterval {
            return
        }
        queue.async { [fileURL, now, touchStaleInterval] in
            do {
                let attrs = try FileManager.default.attributesOfItem(atPath: fileURL.path)
                if let modDate = attrs[.modificationDate] as? Date,
                   now.timeIntervalSince(modDate) <= touchStaleInterval {
                    return
                }
                try FileManager.default.setAttributes([.modificationDate: now], ofItemAtPath: fileURL.path)
            } catch {
                logger.debug("Skipping mtime touch for \(fileURL.lastPathComponent): \(error)")
            }
        }
    }

    func recordWrite(fileURL: URL, byteCount: Int64) {
        guard isManaged(fileURL: fileURL) else { return }
        var shouldSchedule = false
        stateLock.lock()
        pendingWriteBytes += max(0, byteCount)
        pendingWriteCount += 1
        if pendingWriteBytes >= writeBytesThreshold || pendingWriteCount >= writeCountThreshold {
            pendingWriteBytes = 0
            pendingWriteCount = 0
            if !trimScheduled {
                trimScheduled = true
                shouldSchedule = true
            }
        }
        stateLock.unlock()

        if shouldSchedule {
            queue.async { [weak self] in
                self?.runScheduledTrim()
            }
        }
    }

    func scheduleTrim() {
        var shouldSchedule = false
        stateLock.lock()
        if !trimScheduled {
            trimScheduled = true
            shouldSchedule = true
        }
        stateLock.unlock()

        if shouldSchedule {
            queue.async { [weak self] in
                self?.runScheduledTrim()
            }
        }
    }

    func clearDirectories(_ directories: [URL], completion: (() -> Void)? = nil) {
        stateLock.lock()
        pendingWriteBytes = 0
        pendingWriteCount = 0
        stateLock.unlock()

        queue.async {
            for directory in directories {
                Self.removeDirectoryContents(at: directory)
            }
            completion?()
        }
    }

    @discardableResult
    func trimSync() -> TrimResult {
        queue.sync {
            performTrimOnQueue()
        }
    }

    func waitForPendingWork() {
        queue.sync {}
    }

    private func runScheduledTrim() {
        stateLock.lock()
        trimScheduled = false
        stateLock.unlock()
        _ = performTrimOnQueue()
    }

    private func performTrimOnQueue() -> TrimResult {
        let limitBytes = max(Int64(1), limitBytesProvider())
        let targetBytes = (limitBytes * 85) / 100
        let fileManager = FileManager.default
        let resourceKeys: Set<URLResourceKey> = [
            .isRegularFileKey,
            .isHiddenKey,
            .fileSizeKey,
            .contentModificationDateKey
        ]

        struct CachedFile {
            let url: URL
            let size: Int64
            let modificationDate: Date
        }

        var files: [CachedFile] = []
        var totalBytes: Int64 = 0

        for directory in managedDirectories {
            guard fileManager.fileExists(atPath: directory.path) else { continue }
            let urls: [URL]
            do {
                urls = try fileManager.contentsOfDirectory(at: directory,
                                                           includingPropertiesForKeys: Array(resourceKeys),
                                                           options: [.skipsHiddenFiles])
            } catch {
                logger.error("Failed to list image cache directory \(directory.path): \(error)")
                continue
            }

            for url in urls {
                let name = url.lastPathComponent
                if name.hasPrefix(".") { continue }
                let ext = url.pathExtension.lowercased()
                guard ext == "jpg" || ext == "png" else { continue }

                do {
                    let values = try url.resourceValues(forKeys: resourceKeys)
                    guard values.isRegularFile == true, values.isHidden != true else { continue }
                    let size = Int64(values.fileSize ?? 0)
                    let modDate = values.contentModificationDate ?? .distantPast
                    files.append(CachedFile(url: url, size: size, modificationDate: modDate))
                    totalBytes += size
                } catch {
                    logger.debug("Skipping unreadable cache entry \(url.lastPathComponent): \(error)")
                }
            }
        }

        guard totalBytes > limitBytes else {
            return TrimResult(scannedFiles: files.count,
                              deletedFiles: 0,
                              bytesBefore: totalBytes,
                              bytesAfter: totalBytes)
        }

        files.sort {
            if $0.modificationDate != $1.modificationDate {
                return $0.modificationDate < $1.modificationDate
            }
            return $0.url.path < $1.url.path
        }

        var remainingBytes = totalBytes
        var deletedFiles = 0
        for file in files {
            if remainingBytes <= targetBytes {
                break
            }
            do {
                try fileManager.removeItem(at: file.url)
                remainingBytes -= file.size
                deletedFiles += 1
            } catch {
                logger.error("Failed to trim cached image \(file.url.path): \(error)")
            }
        }

        logger.debug("Trimmed image disk cache: deleted=\(deletedFiles) bytesBefore=\(totalBytes) bytesAfter=\(remainingBytes) limit=\(limitBytes)")
        return TrimResult(scannedFiles: files.count,
                          deletedFiles: deletedFiles,
                          bytesBefore: totalBytes,
                          bytesAfter: remainingBytes)
    }

    static func removeDirectoryContents(at path: URL) {
        let fileManager = FileManager.default
        guard fileManager.fileExists(atPath: path.path) else { return }
        do {
            let fileURLs = try fileManager.contentsOfDirectory(at: path,
                                                               includingPropertiesForKeys: nil,
                                                               options: .skipsHiddenFiles)
            for fileURL in fileURLs {
                try fileManager.removeItem(at: fileURL)
            }
        } catch {
            logger.error(error)
        }
    }

    private static func normalizedDirectoryPrefix(_ url: URL) -> String {
        var path = url.resolvingSymlinksInPath().standardizedFileURL.path
        if !path.hasSuffix("/") {
            path += "/"
        }
        return path
    }
}

final class ImageLoadScheduler {
    struct Request {
        let key: String
        let type: ImageUtils.ImageType
        let cardId: String
        let lang: String
        let diskPath: URL
        let remoteURL: URL?
        let priority: ImageLoadPriority
    }

    typealias DiskReader = (_ request: Request) -> NSImage?
    typealias Downloader = (_ request: Request, _ completion: @escaping (ImageDownloadResult) -> Void) -> (() -> Void)?
    typealias OnDiskHit = (_ request: Request, _ image: NSImage) -> Void
    typealias OnDownloadSuccess = (_ request: Request, _ image: NSImage, _ data: Data?) -> Void
    typealias OnDownloadFailure = (_ request: Request, _ statusCode: Int?, _ error: Error?) -> Void
    typealias CompletionDelivery = (_ image: NSImage?, _ completion: @escaping (NSImage?) -> Void) -> Void

    static let defaultMaxConcurrentDiskReads = 6
    static let defaultMaxConcurrentDownloads = 4
    static let defaultMaxBulkQueueDepth = 256

    private enum Stage {
        case queuedDisk
        case runningDisk
        case queuedNetwork
        case runningNetwork
    }

    private struct Waiter {
        let tokenId: UUID
        let completion: (NSImage?) -> Void
    }

    private final class Entry {
        let request: Request
        var priority: ImageLoadPriority
        var stage: Stage
        var waiters: [Waiter]
        var activeDownloadAttemptId: UUID?
        var cancelDownload: (() -> Void)?

        init(request: Request, priority: ImageLoadPriority, stage: Stage, waiters: [Waiter]) {
            self.request = request
            self.priority = priority
            self.stage = stage
            self.waiters = waiters
        }
    }

    private struct DequeuedWork {
        var diskRequests: [Request] = []
        var networkRequests: [(request: Request, attemptId: UUID)] = []
    }

    private let maxConcurrentDiskReads: Int
    private let maxConcurrentDownloads: Int
    private let maxBulkQueueDepth: Int
    private let diskReader: DiskReader
    private let downloader: Downloader
    private let onDiskHit: OnDiskHit?
    private let onDownloadSuccess: OnDownloadSuccess?
    private let onDownloadFailure: OnDownloadFailure?
    private let completionDelivery: CompletionDelivery

    private let lock = NSLock()
    private let diskQueue = DispatchQueue(label: "net.hearthsim.hstracker.image.disk",
                                          qos: .userInitiated,
                                          attributes: .concurrent)

    private var entries: [String: Entry] = [:]
    private var interactiveDiskQueue: [String] = []
    private var bulkDiskQueue: [String] = []
    private var interactiveNetworkQueue: [String] = []
    private var bulkNetworkQueue: [String] = []
    private var inFlightDisk = 0
    private var inFlightNetwork = 0

    init(maxConcurrentDiskReads: Int = ImageLoadScheduler.defaultMaxConcurrentDiskReads,
         maxConcurrentDownloads: Int = ImageLoadScheduler.defaultMaxConcurrentDownloads,
         maxBulkQueueDepth: Int = ImageLoadScheduler.defaultMaxBulkQueueDepth,
         diskReader: @escaping DiskReader,
         downloader: @escaping Downloader,
         onDiskHit: OnDiskHit? = nil,
         onDownloadSuccess: OnDownloadSuccess? = nil,
         onDownloadFailure: OnDownloadFailure? = nil,
         completionDelivery: @escaping CompletionDelivery = ImageUtils.completeOnMain) {
        self.maxConcurrentDiskReads = max(1, maxConcurrentDiskReads)
        self.maxConcurrentDownloads = max(1, maxConcurrentDownloads)
        self.maxBulkQueueDepth = max(0, maxBulkQueueDepth)
        self.diskReader = diskReader
        self.downloader = downloader
        self.onDiskHit = onDiskHit
        self.onDownloadSuccess = onDownloadSuccess
        self.onDownloadFailure = onDownloadFailure
        self.completionDelivery = completionDelivery
    }

    @discardableResult
    func load(_ request: Request, completion: @escaping (NSImage?) -> Void) -> ImageLoadToken {
        let tokenId = UUID()
        let waiter = Waiter(tokenId: tokenId, completion: completion)
        var evictedWaiters: [Waiter] = []
        let work: DequeuedWork

        lock.lock()
        if let existing = entries[request.key] {
            existing.waiters.append(waiter)
            if request.priority == .interactive && existing.priority == .bulk {
                existing.priority = .interactive
                switch existing.stage {
                case .queuedDisk:
                    bulkDiskQueue.removeAll { $0 == request.key }
                    if !interactiveDiskQueue.contains(request.key) {
                        interactiveDiskQueue.append(request.key)
                    }
                case .queuedNetwork:
                    bulkNetworkQueue.removeAll { $0 == request.key }
                    if !interactiveNetworkQueue.contains(request.key) {
                        interactiveNetworkQueue.append(request.key)
                    }
                case .runningDisk, .runningNetwork:
                    break
                }
            }
            work = dequeueWorkLocked()
        } else {
            let entry = Entry(request: request,
                              priority: request.priority,
                              stage: .queuedDisk,
                              waiters: [waiter])
            entries[request.key] = entry
            if request.priority == .interactive {
                interactiveDiskQueue.append(request.key)
            } else {
                bulkDiskQueue.append(request.key)
                evictedWaiters.append(contentsOf: trimBulkQueueLocked(&bulkDiskQueue))
            }
            work = dequeueWorkLocked()
        }
        lock.unlock()

        deliver(nil, to: evictedWaiters)
        launch(work)

        return ImageLoadToken(id: tokenId) { [weak self] cancelledId in
            self?.cancel(key: request.key, tokenId: cancelledId)
        }
    }

    func cancel(key: String, tokenId: UUID) {
        var cancelDownloadHandle: (() -> Void)?
        var work = DequeuedWork()

        lock.lock()
        if let entry = entries[key] {
            entry.waiters.removeAll { $0.tokenId == tokenId }
            if entry.waiters.isEmpty {
                switch entry.stage {
                case .queuedDisk:
                    interactiveDiskQueue.removeAll { $0 == key }
                    bulkDiskQueue.removeAll { $0 == key }
                    entries.removeValue(forKey: key)
                case .runningDisk:
                    // Disk read finishes shortly and checks waiters.isEmpty before queueing network.
                    break
                case .queuedNetwork:
                    interactiveNetworkQueue.removeAll { $0 == key }
                    bulkNetworkQueue.removeAll { $0 == key }
                    entries.removeValue(forKey: key)
                case .runningNetwork:
                    cancelDownloadHandle = entry.cancelDownload
                    inFlightNetwork = max(0, inFlightNetwork - 1)
                    entries.removeValue(forKey: key)
                    work = dequeueWorkLocked()
                }
            }
        }
        lock.unlock()

        cancelDownloadHandle?()
        launch(work)
    }

    private func trimBulkQueueLocked(_ queue: inout [String]) -> [Waiter] {
        guard maxBulkQueueDepth > 0 else { return [] }
        var evicted: [Waiter] = []
        while queue.count > maxBulkQueueDepth {
            let oldestKey = queue.removeFirst()
            if let entry = entries.removeValue(forKey: oldestKey) {
                evicted.append(contentsOf: entry.waiters)
            }
        }
        return evicted
    }

    private func dequeueWorkLocked() -> DequeuedWork {
        var work = DequeuedWork()

        while inFlightDisk < maxConcurrentDiskReads {
            guard let key = popNextKeyLocked(interactive: &interactiveDiskQueue, bulk: &bulkDiskQueue) else {
                break
            }
            guard let entry = entries[key], entry.stage == .queuedDisk, !entry.waiters.isEmpty else {
                continue
            }
            entry.stage = .runningDisk
            inFlightDisk += 1
            work.diskRequests.append(entry.request)
        }

        while inFlightNetwork < maxConcurrentDownloads {
            guard let key = popNextKeyLocked(interactive: &interactiveNetworkQueue, bulk: &bulkNetworkQueue) else {
                break
            }
            guard let entry = entries[key], entry.stage == .queuedNetwork, !entry.waiters.isEmpty else {
                continue
            }
            let attemptId = UUID()
            entry.stage = .runningNetwork
            entry.activeDownloadAttemptId = attemptId
            inFlightNetwork += 1
            work.networkRequests.append((entry.request, attemptId))
        }

        return work
    }

    private func popNextKeyLocked(interactive: inout [String], bulk: inout [String]) -> String? {
        // Strict priority: interactive FIFO always beats bulk LIFO.
        if !interactive.isEmpty {
            return interactive.removeFirst()
        }
        if !bulk.isEmpty {
            return bulk.removeLast()
        }
        return nil
    }

    private func launch(_ work: DequeuedWork) {
        for request in work.diskRequests {
            diskQueue.async { [weak self] in
                self?.runDiskRead(request)
            }
        }
        for item in work.networkRequests {
            startDownload(request: item.request, attemptId: item.attemptId)
        }
    }

    private func runDiskRead(_ request: Request) {
        let image = diskReader(request)
        if let image {
            onDiskHit?(request, image)
            let waiters: [Waiter]
            let nextWork: DequeuedWork
            lock.lock()
            inFlightDisk = max(0, inFlightDisk - 1)
            waiters = entries.removeValue(forKey: request.key)?.waiters ?? []
            nextWork = dequeueWorkLocked()
            lock.unlock()

            launch(nextWork)
            deliver(image, to: waiters)
            return
        }

        var immediateNilWaiters: [Waiter] = []
        let nextWork: DequeuedWork

        lock.lock()
        inFlightDisk = max(0, inFlightDisk - 1)
        if let entry = entries[request.key] {
            if entry.waiters.isEmpty {
                entries.removeValue(forKey: request.key)
            } else if request.remoteURL == nil {
                entries.removeValue(forKey: request.key)
                immediateNilWaiters = entry.waiters
            } else {
                entry.stage = .queuedNetwork
                if entry.priority == .interactive {
                    interactiveNetworkQueue.append(request.key)
                } else {
                    bulkNetworkQueue.append(request.key)
                    immediateNilWaiters.append(contentsOf: trimBulkQueueLocked(&bulkNetworkQueue))
                }
            }
        }
        nextWork = dequeueWorkLocked()
        lock.unlock()

        deliver(nil, to: immediateNilWaiters)
        launch(nextWork)
    }

    private func startDownload(request: Request, attemptId: UUID) {
        let cancelHandle = downloader(request) { [weak self] result in
            self?.finishDownload(request: request, attemptId: attemptId, result: result)
        }

        var cancelImmediately = false
        lock.lock()
        if let entry = entries[request.key],
           entry.stage == .runningNetwork,
           entry.activeDownloadAttemptId == attemptId {
            entry.cancelDownload = cancelHandle
        } else {
            cancelImmediately = true
        }
        lock.unlock()

        if cancelImmediately {
            cancelHandle?()
        }
    }

    private func finishDownload(request: Request, attemptId: UUID, result: ImageDownloadResult) {
        lock.lock()
        let isStillActive = entries[request.key]?.activeDownloadAttemptId == attemptId
        lock.unlock()
        guard isStillActive else { return }

        if let image = result.image {
            onDownloadSuccess?(request, image, result.data)
        } else {
            onDownloadFailure?(request, result.statusCode, result.error)
        }

        let waiters: [Waiter]
        let nextWork: DequeuedWork
        lock.lock()
        guard let entry = entries[request.key], entry.activeDownloadAttemptId == attemptId else {
            lock.unlock()
            return
        }
        inFlightNetwork = max(0, inFlightNetwork - 1)
        entries.removeValue(forKey: request.key)
        waiters = entry.waiters
        nextWork = dequeueWorkLocked()
        lock.unlock()

        launch(nextWork)
        deliver(result.image, to: waiters)
    }

    private func deliver(_ image: NSImage?, to waiters: [Waiter]) {
        for waiter in waiters {
            completionDelivery(image, waiter.completion)
        }
    }
}

struct ImageUtils {
    enum ImageType: Int {
        case tile, art, cardArt, cardArtBG, hero
    }
    
    static func tileUrl(cardId: String) -> String {
        return "https://art.hearthstonejson.com/v1/tiles/\(cardId).png"
    }
    
    static func artUrl(cardId: String, lang: String) -> String {
        return "https://art.hearthstonejson.com/v1/render/latest/\(lang)/256x/\(cardId).png"
    }

    static func artUrlBG(cardId: String, lang: String) -> String {
        return "https://art.hearthstonejson.com/v1/bgs/latest/\(lang)/256x/\(cardId).png"
    }

    static func artUrl256(cardId: String) -> String {
        return "https://art.hearthstonejson.com/v1/256x/\(cardId).jpg"
    }

    // Full-body hero portrait, the URL HDT's heroImageDownloader uses.
    static func heroUrl(cardId: String) -> String {
        return "https://art.hearthstonejson.com/v1/heroes/latest/256x/\(cardId).png"
    }

    // Fork (dev f3d81021): bounded, and completions always land on main - see
    // completeOnMain.
    private static let cacheCapacity = 256
    private static var cache = SynchronizedLRUCache<String, NSImage>(capacity: cacheCapacity)
    private static var cacheArt = SynchronizedLRUCache<String, NSImage>(capacity: cacheCapacity)
    private static var cacheCardArt = SynchronizedLRUCache<String, NSImage>(capacity: cacheCapacity)
    private static var cacheCardArtBG = SynchronizedLRUCache<String, NSImage>(capacity: cacheCapacity)
    private static var cacheHero = SynchronizedLRUCache<String, NSImage>(capacity: cacheCapacity)
    // Art the server answered 404 for, e.g. the /bgs variant of a constructed
    // card, which the tooltip asks for before falling back on every hover.
    private static var missing = SynchronizedLRUCache<String, Bool>(capacity: cacheCapacity * 4)

    static let diskCacheTrimmer = DiskCacheTrimmer()

    static let scheduler: ImageLoadScheduler = ImageLoadScheduler(
        diskReader: { request in
            NSImage(contentsOf: request.diskPath)
        },
        downloader: { request, completion in
            guard let url = request.remoteURL else {
                completion(ImageDownloadResult(image: nil, data: nil, statusCode: nil, error: nil))
                return nil
            }
            logger.verbose("downloading \(request.type) \(url) to \(request.diskPath)")
            let task = URLSession.shared.dataTask(with: url) { data, response, error in
                let statusCode = (response as? HTTPURLResponse)?.statusCode
                if let error = error {
                    completion(ImageDownloadResult(image: nil, data: nil, statusCode: statusCode, error: error))
                } else if let data = data, let image = NSImage(data: data) {
                    completion(ImageDownloadResult(image: image, data: data, statusCode: statusCode, error: nil))
                } else {
                    completion(ImageDownloadResult(image: nil, data: nil, statusCode: statusCode, error: nil))
                }
            }
            task.resume()
            return { [weak task] in
                task?.cancel()
            }
        },
        onDiskHit: { request, image in
            storeInMemoryCache(type: request.type, cardId: request.cardId, image: image)
            diskCacheTrimmer.touchIfStale(fileURL: request.diskPath)
        },
        onDownloadSuccess: { request, image, data in
            if let data {
                do {
                    try data.write(to: request.diskPath, options: [.atomic])
                    // Same rule as the launch-time trim: tests never trim the real cache.
                    if !AppDelegate.isRunningTests {
                        diskCacheTrimmer.recordWrite(fileURL: request.diskPath, byteCount: Int64(data.count))
                    }
                } catch {
                    logger.error("Failed to write cached image \(request.diskPath.path): \(error)")
                }
            }
            storeInMemoryCache(type: request.type, cardId: request.cardId, image: image)
        },
        onDownloadFailure: { request, statusCode, error in
            if let error = error {
                let nsError = error as NSError
                if nsError.domain == NSURLErrorDomain && nsError.code == NSURLErrorCancelled {
                    return
                }
                logger.error("download error \(error)")
            } else {
                // A 404 from art.hearthstonejson.com arrives as an HTML body with no
                // URLSession error - which is what asking for art a card does not have looks
                // like, e.g. the /bgs variant of a constructed card. Without this branch the
                // completion is never called at all, silently stranding every caller that has
                // a fallback to run or a placeholder to show.
                if let url = request.remoteURL {
                    logger.verbose("no \(request.type) image at \(url)")
                }
                // Only a definite 404 is remembered; anything else may be transient.
                if statusCode == 404 {
                    missing[request.key] = true
                }
            }
        }
    )

    static func scheduleInitialDiskCacheTrim() {
        diskCacheTrimmer.scheduleTrim()
    }

    static func clearCache() {
        cache.removeAll()
        cacheArt.removeAll()
        cacheCardArt.removeAll()
        cacheCardArtBG.removeAll()
        cacheHero.removeAll()
        missing.removeAll()

        diskCacheTrimmer.clearDirectories([
            Paths.cards,
            Paths.cardsBG,
            Paths.arts,
            Paths.tiles,
            Paths.heroes
        ])
    }
    
    static func clearDirectory(path: URL) {
        DiskCacheTrimmer.removeDirectoryContents(at: path)
    }

    static func cachedTile(cardId: String) -> NSImage? {
        return cache[cardId]
    }
    
    static func tile(for cardId: String,
                     completion: @escaping ((NSImage?) -> Void)) {
        _ = tile(for: cardId, priority: .interactive, completion: completion)
    }

    @discardableResult
    static func tile(for cardId: String,
                     priority: ImageLoadPriority,
                     completion: @escaping ((NSImage?) -> Void)) -> ImageLoadToken? {
        if let image = cache[cardId] {
            completeOnMain(image, completion: completion)
            return nil
        }
        return loadImage(type: .tile, cardId: cardId, priority: priority, completion: completion)
    }
    
    static func art(for cardId: String, completion: @escaping ((NSImage?) -> Void)) {
        _ = art(for: cardId, priority: .interactive, completion: completion)
    }

    @discardableResult
    static func art(for cardId: String,
                    priority: ImageLoadPriority,
                    completion: @escaping ((NSImage?) -> Void)) -> ImageLoadToken? {
        if let image = cacheArt[cardId] {
            completeOnMain(image, completion: completion)
            return nil
        }
        return loadImage(type: .art, cardId: cardId, priority: priority, completion: completion)
    }
    
    static func cardArt(for cardId: String, completion: @escaping ((NSImage?) -> Void)) {
        _ = cardArt(for: cardId, priority: .interactive, completion: completion)
    }

    @discardableResult
    static func cardArt(for cardId: String,
                        priority: ImageLoadPriority,
                        completion: @escaping ((NSImage?) -> Void)) -> ImageLoadToken? {
        if let image = cacheCardArt[cardId] {
            completeOnMain(image, completion: completion)
            return nil
        }
        return loadImage(type: .cardArt, cardId: cardId, priority: priority, completion: completion)
    }
    
    static func cardArtBG(for cardId: String, baconTriple: Bool, completion: @escaping ((NSImage?) -> Void)) {
        _ = cardArtBG(for: cardId, baconTriple: baconTriple, priority: .interactive, completion: completion)
    }

    @discardableResult
    static func cardArtBG(for cardId: String,
                          baconTriple: Bool,
                          priority: ImageLoadPriority,
                          completion: @escaping ((NSImage?) -> Void)) -> ImageLoadToken? {
        let finalCardId = "\(cardId)\(baconTriple ? "_triple" : "")"
        if let image = cacheCardArtBG[finalCardId] {
            completeOnMain(image, completion: completion)
            return nil
        }
        return loadImage(type: .cardArtBG, cardId: finalCardId, priority: priority, completion: completion)
    }

    static func cachedHero(cardId: String) -> NSImage? {
        return cacheHero[cardId]
    }

    static func hero(for cardId: String, completion: @escaping ((NSImage?) -> Void)) {
        _ = hero(for: cardId, priority: .interactive, completion: completion)
    }

    @discardableResult
    static func hero(for cardId: String,
                     priority: ImageLoadPriority,
                     completion: @escaping ((NSImage?) -> Void)) -> ImageLoadToken? {
        if let image = cacheHero[cardId] {
            completeOnMain(image, completion: completion)
            return nil
        }
        return loadImage(type: .hero, cardId: cardId, priority: priority, completion: completion)
    }

    static func cachedCardArt(cardId: String) -> NSImage? {
        return cacheCardArt[cardId]
    }

    static func cachedCardArtBG(cardId: String, baconTriple: Bool = false) -> NSImage? {
        let finalCardId = "\(cardId)\(baconTriple ? "_triple" : "")"
        return cacheCardArtBG[finalCardId]
    }

    static func cachedArt(cardId: String) -> NSImage? {
        return cacheArt[cardId]
    }

    private static func storeInMemoryCache(type: ImageType, cardId: String, image: NSImage) {
        switch type {
        case .tile:
            cache[cardId] = image
        case .art:
            cacheArt[cardId] = image
        case .cardArt:
            cacheCardArt[cardId] = image
        case .cardArtBG:
            cacheCardArtBG[cardId] = image
        case .hero:
            cacheHero[cardId] = image
        }
    }
    
    private static func loadImage(type: ImageType,
                                  cardId: String,
                                  priority: ImageLoadPriority,
                                  completion: @escaping ((NSImage?) -> Void)) -> ImageLoadToken? {
        let path: URL
        switch type {
        case .tile:
            path = Paths.tiles.appendingPathComponent("\(cardId).jpg")
        case .art:
            path = Paths.arts.appendingPathComponent("\(cardId).jpg")
        case .cardArt:
            path = Paths.cards.appendingPathComponent("\(cardId).jpg")
        case .cardArtBG:
            path = Paths.cardsBG.appendingPathComponent("\(cardId).jpg")
        case .hero:
            path = Paths.heroes.appendingPathComponent("\(cardId).png")
        }
        // .cardArt / .cardArtBG are fetched in the client's language, so a 404
        // in one says nothing about another.
        let lang = Settings.hearthstoneLanguage?.rawValue ?? "enUS"
        let requestKey = "\(type.rawValue)/\(lang)/\(cardId)"
        if missing[requestKey] != nil {
            completeOnMain(nil, completion: completion)
            return nil
        }

        let urlString: String
        switch type {
        case .tile:
            urlString = tileUrl(cardId: cardId)
        case .art:
            urlString = artUrl256(cardId: cardId)
        case .cardArt:
            urlString = artUrl(cardId: cardId, lang: lang)
        case .cardArtBG:
            urlString = artUrlBG(cardId: cardId, lang: lang)
        case .hero:
            urlString = heroUrl(cardId: cardId)
        }

        let request = ImageLoadScheduler.Request(
            key: requestKey,
            type: type,
            cardId: cardId,
            lang: lang,
            diskPath: path,
            remoteURL: URL(string: urlString),
            priority: priority
        )
        return scheduler.load(request, completion: completion)
    }

    /// Cache hits asked for on main still complete synchronously, so a view that
    /// checks the cache first does not draw twice.
    static func completeOnMain(_ image: NSImage?, completion: @escaping ((NSImage?) -> Void)) {
        if Thread.isMainThread {
            completion(image)
        } else {
            DispatchQueue.main.async {
                completion(image)
            }
        }
    }
}
