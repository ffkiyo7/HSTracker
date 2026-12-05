//
//  CardTooltipTests.swift
//  HSTrackerTests
//
//  Created by Francisco Moraes on 9/16/26.
//  Copyright © 2026 Benjamin Michotte. All rights reserved.
//

import SwiftUI
import XCTest
@testable import HSTracker

// Mirrors HDT's CardTooltipViewModelTests: which card the hover tooltip puts in
// its primary slot, and which - if any - it puts in the golden slot beside it.
class CardTooltipTests: HSTrackerTests {

    static var database: Database!

    override class func setUp() {
        super.setUp()
        database = Database()
        database.loadDatabase(splashscreen: nil, withLanguages: [.enUS])
    }

    // The hovered element asks for the triple whenever the card is a
    // Battlegrounds one, which is what CardTooltipRequest.showTriple defaults to.
    private func tooltipCards(_ cardId: String) -> (primary: String, golden: String?) {
        CardTooltipPanel.tooltipCards(for: cardId, showTriple: true)
    }

    func testBattlegroundsMinionShowsNormalCardWithTripleAlongside() {
        let cards = tooltipCards("BG19_010")
        XCTAssertEqual(cards.primary, "BG19_010")
        XCTAssertEqual(cards.golden, "BG19_010_G")
    }

    func testOnlyGoldInGuideMinionShowsGoldenCardAndNothingElse() {
        let cards = tooltipCards("BG32_236")
        XCTAssertEqual(cards.primary, "BG32_236_G")
        XCTAssertNil(cards.golden)
    }

    func testConstructedCardHasNoTriple() {
        let cards = tooltipCards("LOE_077")
        XCTAssertEqual(cards.primary, "LOE_077")
        XCTAssertNil(cards.golden)
    }

    // showTriple is what the hovered element declares; a Battlegrounds minion
    // hovered from somewhere that asks for no triple still shows its own card.
    func testShowTripleFalseKeepsTheHoveredCard() {
        let cards = CardTooltipPanel.tooltipCards(for: "BG19_010", showTriple: false)
        XCTAssertEqual(cards.primary, "BG19_010")
        XCTAssertNil(cards.golden)
    }

    // MARK: - Placement

    // A 1920x1080 overlay window, and a deck-tracker row against each of its
    // vertical edges - which is where both trackers actually sit.
    private let overlay = NSRect(x: 0, y: 0, width: 1920, height: 1080)
    private func row(atX x: CGFloat) -> NSRect {
        NSRect(x: x, y: 500, width: 200, height: 34)
    }

    private func placement(of row: NSRect) -> CardTooltipPlacement {
        CardTooltipPanel.placedFrame(panelWidth: 220, preferred: .right,
                                     anchor: row, bounds: overlay,
                                     horizontalOffset: 0, verticalOffset: 0).placement
    }

    // CardTile.xaml asks for Placement="Right" and SetTooltip keeps it while the
    // right side has room, which is the opponent tracker's case.
    func testRowOnTheLeftEdgeKeepsTheRenderOnItsRight() {
        XCTAssertEqual(placement(of: row(atX: 0)), .right)
    }

    // "Correct placement if tooltip would go outside of window, and it fit on the
    // other side" - the player tracker, hard against the right edge.
    func testRowOnTheRightEdgeFlipsTheRenderToItsLeft() {
        XCTAssertEqual(placement(of: row(atX: 1720)), .left)
    }

    // The render is centred on the row, not hung off its top edge, and is clamped
    // inside the overlay window rather than the screen.
    func testRenderIsCentredOnTheRowAndClampedToTheOverlay() {
        let anchor = row(atX: 0)
        let frame = CardTooltipPanel.placedFrame(panelWidth: 220, preferred: .right,
                                                 anchor: anchor, bounds: overlay,
                                                 horizontalOffset: 0, verticalOffset: 0).frame
        XCTAssertEqual(frame.minX, anchor.maxX)
        XCTAssertEqual(frame.midY, anchor.midY, accuracy: 0.001)

        let high = CardTooltipPanel.placedFrame(panelWidth: 220, preferred: .right,
                                                anchor: row(atX: 0).offsetBy(dx: 0, dy: 520),
                                                bounds: overlay,
                                                horizontalOffset: 0, verticalOffset: 0).frame
        XCTAssertEqual(high.maxY, overlay.maxY)
    }

    // The related-cards grid is butted against the render, so the deck lists have
    // to know how wide it ended up: a Battlegrounds minion's golden companion
    // doubles it, and the grid would otherwise land on top of the golden card.
    func testProjectedFrameReservesTheGoldenCompanionsWidth() {
        let anchor = row(atX: 0)
        let constructed = CardTooltipPanel.projectedFrame(
            for: CardTooltipRequest(cardId: "LOE_077", showTriple: false),
            anchor: anchor, bounds: overlay)
        let battlegrounds = CardTooltipPanel.projectedFrame(
            for: CardTooltipRequest(cardId: "BG19_010", showTriple: true),
            anchor: anchor, bounds: overlay)
        XCTAssertEqual(battlegrounds.width, constructed.width * 2)
        XCTAssertEqual(constructed.minX, anchor.maxX)
        XCTAssertEqual(battlegrounds.minX, anchor.maxX)
    }

    // MARK: - Which hover owns the panel

    // The panel is a singleton every hovered element shares, and a show waits out a delay the
    // cursor routinely beats, so these cover which hover it belongs to while one card is still
    // rendered and another has already been asked for.
    //
    // Driven the way the overlay's own elements drive it - a registered CardHoverNSView and the
    // `.registry` source - rather than through `.trackingArea`: the app hosting these tests keeps
    // running its own window bookkeeping, and WindowManager.hideGameTrackers takes every
    // `.trackingArea` tooltip down with it whenever it happens to fire mid-test.

    // Held for the length of a test: the registry keeps weak references, and the show delay's
    // liveness guard reads the view back out of it.
    private var hoverViews: [CardHoverNSView] = []
    private var hoverWindow: NSWindow?

    private func hover(_ cardId: String) {
        let window = hoverWindow ?? NSWindow(contentRect: NSRect(x: 0, y: 0, width: 100, height: 100),
                                             styleMask: [.borderless], backing: .buffered, defer: true)
        hoverWindow = window
        let request = CardTooltipRequest(cardId: cardId, showTriple: false)
        let view = CardHoverNSView(frame: NSRect(x: 0, y: 0, width: 50, height: 20))
        window.contentView?.addSubview(view)
        view.update(tooltip: .card(request))
        hoverViews.append(view)
        CardTooltipPanel.shared.show(request, anchor: row(atX: 0), bounds: overlay)
    }

    private func settle(_ seconds: TimeInterval) {
        let waited = expectation(description: "settled")
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { waited.fulfill() }
        wait(for: [waited], timeout: seconds + 2)
    }

    // The panel is a singleton, so each of these starts and ends by putting it back to nothing
    // hovered - otherwise one test's leftover pending show or hide decides the next one.
    override func setUp() {
        super.setUp()
        CardTooltipPanel.shared.hide()
    }

    override func tearDown() {
        CardTooltipPanel.shared.hide()
        hoverViews.forEach { $0.removeFromSuperview() }
        hoverViews = []
        hoverWindow = nil
        super.tearDown()
    }

    // The cursor crossing a second row on its way off the list: the second row's hover ends while
    // its own show is still pending, so the first card is what is still on screen - and it is the
    // second row's hover, the one that owns the panel, that has to take it down. Nothing asks
    // again afterwards, so a tooltip left up here stays up for the rest of the game.
    func testLeavingARowDismissesTheCardStillShownForThePreviousOne() {
        hover("LOE_077")
        settle(0.4)
        XCTAssertEqual(CardTooltipPanel.shared.currentCardId, "LOE_077")

        hover("BG19_010")
        CardTooltipPanel.shared.hide(ifShowing: "BG19_010")
        settle(0.5)

        XCTAssertNil(CardTooltipPanel.shared.currentCardId)
        XCTAssertFalse(CardTooltipPanel.shared.isVisible)
    }

    // The other order: an element the cursor has already left reports so after a newer hover has
    // claimed the panel. That hide belongs to nobody, and has to leave the newer hover's pending
    // show alone - the cursor sweeps that drive these only act on changes, so a show cancelled
    // here is never asked for again.
    func testAStaleHideLeavesTheNewerHoversTooltipAlone() {
        hover("LOE_077")
        settle(0.4)

        hover("BG19_010")
        CardTooltipPanel.shared.hide(ifShowing: "LOE_077")
        settle(0.5)

        XCTAssertEqual(CardTooltipPanel.shared.currentCardId, "BG19_010")
    }

    // MARK: - DiskCacheTrimmer (P0 Pkg 2)

    func testDiskCacheTrimmerDefaultDirectoriesExcludeTiles() {
        let managed = DiskCacheTrimmer.defaultManagedDirectories.map {
            $0.resolvingSymlinksInPath().standardizedFileURL
        }
        let expected = [Paths.cards, Paths.cardsBG, Paths.arts, Paths.heroes].map {
            $0.resolvingSymlinksInPath().standardizedFileURL
        }
        let tiles = Paths.tiles.resolvingSymlinksInPath().standardizedFileURL

        XCTAssertEqual(Set(managed), Set(expected))
        XCTAssertFalse(managed.contains(tiles), "Paths.tiles must not be managed by DiskCacheTrimmer")
    }

    func testDiskCacheTrimmerEvictsOldestToLowWatermarkAndSkipsHiddenOrTempFiles() throws {
        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("HSTrackerDiskCacheTrimmerTests-\(UUID().uuidString)", isDirectory: true)
        let cardsDir = tempRoot.appendingPathComponent("cards", isDirectory: true)
        let artsDir = tempRoot.appendingPathComponent("arts", isDirectory: true)
        let tilesDir = tempRoot.appendingPathComponent("tiles", isDirectory: true)
        try FileManager.default.createDirectory(at: cardsDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: artsDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: tilesDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let baseDate = Date(timeIntervalSince1970: 1_700_000_000)
        let payload = Data(repeating: 0xAB, count: 1_000)

        // Write 15 image files across cards/ (.jpg) and arts/ (.png) = 15,000 bytes (> 10,000 limit).
        var imageURLs: [URL] = []
        for idx in 0..<15 {
            let dir = idx % 2 == 0 ? cardsDir : artsDir
            let ext = idx % 2 == 0 ? "jpg" : "png"
            let url = dir.appendingPathComponent(String(format: "card_%02d.%@", idx, ext))
            try payload.write(to: url)
            try FileManager.default.setAttributes([.modificationDate: baseDate.addingTimeInterval(TimeInterval(idx * 60))],
                                                  ofItemAtPath: url.path)
            imageURLs.append(url)
        }

        // Hidden file and non-image temp file inside managed dirs must be skipped.
        let hiddenFile = cardsDir.appendingPathComponent(".DS_Store.jpg")
        let tempAtomicFile = cardsDir.appendingPathComponent("card_tmp.jpg.atomic")
        let unmanagedTile = tilesDir.appendingPathComponent("tile_00.jpg")
        try Data(repeating: 0xCD, count: 5_000).write(to: hiddenFile)
        try Data(repeating: 0xEF, count: 5_000).write(to: tempAtomicFile)
        try Data(repeating: 0x11, count: 5_000).write(to: unmanagedTile)
        try FileManager.default.setAttributes([.modificationDate: baseDate.addingTimeInterval(-3600)],
                                              ofItemAtPath: hiddenFile.path)
        try FileManager.default.setAttributes([.modificationDate: baseDate.addingTimeInterval(-3600)],
                                              ofItemAtPath: tempAtomicFile.path)
        try FileManager.default.setAttributes([.modificationDate: baseDate.addingTimeInterval(-3600)],
                                              ofItemAtPath: unmanagedTile.path)

        let trimmer = DiskCacheTrimmer(managedDirectories: [cardsDir, artsDir],
                                       limitBytesProvider: { 10_000 })
        let result = trimmer.trimSync()

        XCTAssertEqual(result.scannedFiles, 15)
        XCTAssertEqual(result.bytesBefore, 15_000)
        XCTAssertLessThanOrEqual(result.bytesAfter, 8_500, "Must trim down to <= 85% low watermark")
        XCTAssertEqual(result.bytesAfter, 8_000)
        XCTAssertEqual(result.deletedFiles, 7)

        // Oldest 7 files removed, newest 8 files kept.
        for idx in 0..<7 {
            XCTAssertFalse(FileManager.default.fileExists(atPath: imageURLs[idx].path),
                           "Expected oldest file \(idx) to be evicted")
        }
        for idx in 7..<15 {
            XCTAssertTrue(FileManager.default.fileExists(atPath: imageURLs[idx].path),
                          "Expected newer file \(idx) to be preserved")
        }

        // Hidden, temp, and unmanaged tiles files remain untouched.
        XCTAssertTrue(FileManager.default.fileExists(atPath: hiddenFile.path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: tempAtomicFile.path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: unmanagedTile.path))

        // Running again while under limit performs zero deletions.
        let secondResult = trimmer.trimSync()
        XCTAssertEqual(secondResult.deletedFiles, 0)
        XCTAssertEqual(secondResult.bytesAfter, 8_000)
    }

    func testDiskCacheTrimmerTouchIfStaleAndWriteThresholdAndLimitClamp() throws {
        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("HSTrackerDiskCacheTrimmerTouchTests-\(UUID().uuidString)", isDirectory: true)
        let cardsDir = tempRoot.appendingPathComponent("cards", isDirectory: true)
        try FileManager.default.createDirectory(at: cardsDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let now = Date()
        let staleDate = now.addingTimeInterval(-7200)
        let freshDate = now.addingTimeInterval(-600)

        let staleURL = cardsDir.appendingPathComponent("stale.jpg")
        let freshURL = cardsDir.appendingPathComponent("fresh.jpg")
        try Data(repeating: 1, count: 600).write(to: staleURL)
        try Data(repeating: 2, count: 600).write(to: freshURL)
        try FileManager.default.setAttributes([.modificationDate: staleDate], ofItemAtPath: staleURL.path)
        try FileManager.default.setAttributes([.modificationDate: freshDate], ofItemAtPath: freshURL.path)

        let trimmer = DiskCacheTrimmer(managedDirectories: [cardsDir],
                                       limitBytesProvider: { 1_000 },
                                       writeBytesThreshold: 1_000,
                                       writeCountThreshold: 20,
                                       touchStaleInterval: 3600)

        trimmer.touchIfStale(fileURL: staleURL, now: now)
        trimmer.touchIfStale(fileURL: freshURL, now: now)
        trimmer.waitForPendingWork()

        let updatedStaleDate = try FileManager.default.attributesOfItem(atPath: staleURL.path)[.modificationDate] as? Date
        let updatedFreshDate = try FileManager.default.attributesOfItem(atPath: freshURL.path)[.modificationDate] as? Date
        XCTAssertNotNil(updatedStaleDate)
        XCTAssertNotNil(updatedFreshDate)
        XCTAssertLessThan(abs(updatedStaleDate!.timeIntervalSince(now)), 5.0)
        XCTAssertLessThan(abs(updatedFreshDate!.timeIntervalSince(freshDate)), 5.0)

        // Trigger async trim via byte threshold (600 + 600 >= 1,000), evicting the now-older freshURL.
        trimmer.recordWrite(fileURL: staleURL, byteCount: 600)
        trimmer.recordWrite(fileURL: freshURL, byteCount: 600)
        trimmer.waitForPendingWork()
        XCTAssertTrue(FileManager.default.fileExists(atPath: staleURL.path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: freshURL.path))

        // Settings minimum clamp (max(10, ...)).
        let previousValue = UserDefaults.standard.object(forKey: Settings.image_disk_cache_limit_mb)
        defer {
            if let previousValue {
                UserDefaults.standard.set(previousValue, forKey: Settings.image_disk_cache_limit_mb)
            } else {
                UserDefaults.standard.removeObject(forKey: Settings.image_disk_cache_limit_mb)
            }
        }
        UserDefaults.standard.set(1, forKey: Settings.image_disk_cache_limit_mb)
        XCTAssertEqual(Settings.effectiveImageDiskCacheLimitBytes, 10 * 1024 * 1024)
    }

    // MARK: - ImageLoadScheduler (P0 Pkg 2)

    private func makeDummyImage() -> NSImage {
        NSImage(size: NSSize(width: 2, height: 2))
    }

    private func makeSchedulerRequest(key: String, priority: ImageLoadPriority) -> ImageLoadScheduler.Request {
        ImageLoadScheduler.Request(
            key: key,
            type: .cardArt,
            cardId: key,
            lang: "enUS",
            diskPath: URL(fileURLWithPath: "/tmp/\(key).jpg"),
            remoteURL: URL(string: "https://example.invalid/\(key).png"),
            priority: priority
        )
    }

    func testImageLoadSchedulerBoundsConcurrencyAndCoalescesSameKey() {
        let metricsLock = NSLock()
        var currentDisk = 0
        var peakDisk = 0
        var currentNetwork = 0
        var peakNetwork = 0
        var diskReadCounts: [String: Int] = [:]
        var downloadCounts: [String: Int] = [:]

        let networkQueue = DispatchQueue(label: "test.scheduler.network", attributes: .concurrent)
        let dummyImage = makeDummyImage()

        // Disk reads are held until every request has been submitted, so the 10
        // same-key requests always find the first one's entry still in flight
        // (otherwise a late submitter could arrive after it completed).
        let submitGate = NSCondition()
        var allSubmitted = false

        let scheduler = ImageLoadScheduler(
            maxConcurrentDiskReads: 6,
            maxConcurrentDownloads: 4,
            diskReader: { request in
                submitGate.lock()
                while !allSubmitted {
                    submitGate.wait()
                }
                submitGate.unlock()

                metricsLock.lock()
                currentDisk += 1
                peakDisk = max(peakDisk, currentDisk)
                diskReadCounts[request.key, default: 0] += 1
                metricsLock.unlock()

                Thread.sleep(forTimeInterval: 0.015)

                metricsLock.lock()
                currentDisk -= 1
                metricsLock.unlock()
                return nil
            },
            downloader: { request, completion in
                metricsLock.lock()
                currentNetwork += 1
                peakNetwork = max(peakNetwork, currentNetwork)
                downloadCounts[request.key, default: 0] += 1
                metricsLock.unlock()

                networkQueue.asyncAfter(deadline: .now() + 0.02) {
                    metricsLock.lock()
                    currentNetwork -= 1
                    metricsLock.unlock()
                    completion(ImageDownloadResult(image: dummyImage, data: nil, statusCode: 200, error: nil))
                }
                return nil
            },
            completionDelivery: { image, completion in
                completion(image)
            }
        )

        let totalRequests = 60
        let allDone = expectation(description: "all 60 requests complete")
        allDone.expectedFulfillmentCount = totalRequests

        var coalescedImagesReceived = 0
        var distinctImagesReceived = 0

        let submitGroup = DispatchGroup()
        let submitQueue = DispatchQueue(label: "test.scheduler.submit", attributes: .concurrent)

        // 10 identical-key requests + 50 distinct-key requests submitted concurrently.
        for i in 0..<10 {
            submitGroup.enter()
            submitQueue.async {
                let request = self.makeSchedulerRequest(key: "COALESCED_KEY", priority: i == 9 ? .interactive : .bulk)
                scheduler.load(request) { image in
                    if image != nil {
                        metricsLock.lock()
                        coalescedImagesReceived += 1
                        metricsLock.unlock()
                    }
                    allDone.fulfill()
                }
                submitGroup.leave()
            }
        }

        for i in 0..<50 {
            submitGroup.enter()
            submitQueue.async {
                let request = self.makeSchedulerRequest(key: "DISTINCT_\(i)", priority: .bulk)
                scheduler.load(request) { image in
                    if image != nil {
                        metricsLock.lock()
                        distinctImagesReceived += 1
                        metricsLock.unlock()
                    }
                    allDone.fulfill()
                }
                submitGroup.leave()
            }
        }

        XCTAssertEqual(submitGroup.wait(timeout: .now() + 5), .success)
        submitGate.lock()
        allSubmitted = true
        submitGate.broadcast()
        submitGate.unlock()

        wait(for: [allDone], timeout: 15.0)

        XCTAssertLessThanOrEqual(peakDisk, 6, "In-flight disk reads must stay <= 6")
        XCTAssertGreaterThan(peakDisk, 1)
        XCTAssertLessThanOrEqual(peakNetwork, 4, "In-flight network downloads must stay <= 4")
        XCTAssertGreaterThan(peakNetwork, 1)
        XCTAssertEqual(diskReadCounts["COALESCED_KEY"], 1, "Same key must only trigger 1 disk read")
        XCTAssertEqual(downloadCounts["COALESCED_KEY"], 1, "Same key must only trigger 1 download")
        XCTAssertEqual(coalescedImagesReceived, 10, "All 10 coalesced waiters must receive the image")
        XCTAssertEqual(distinctImagesReceived, 50)
    }

    func testImageLoadSchedulerInteractivePreemptsBulkWithoutHeadOfLineBlocking() {
        let stateLock = NSLock()
        var completedBulkCount = 0
        var bulkCompletedWhenInteractiveFinished = -1
        let networkQueue = DispatchQueue(label: "test.scheduler.priority.network", attributes: .concurrent)
        let dummyImage = makeDummyImage()

        let scheduler = ImageLoadScheduler(
            maxConcurrentDiskReads: 6,
            maxConcurrentDownloads: 4,
            diskReader: { request in
                if request.key.hasPrefix("BULK_") {
                    Thread.sleep(forTimeInterval: 0.04)
                } else {
                    Thread.sleep(forTimeInterval: 0.005)
                }
                return nil
            },
            downloader: { request, completion in
                let delay: TimeInterval = request.key.hasPrefix("BULK_") ? 0.06 : 0.005
                networkQueue.asyncAfter(deadline: .now() + delay) {
                    completion(ImageDownloadResult(image: dummyImage, data: nil, statusCode: 200, error: nil))
                }
                return nil
            },
            completionDelivery: { image, completion in
                completion(image)
            }
        )

        let interactiveDone = expectation(description: "interactive finishes early")
        let allBulkDone = expectation(description: "all 30 bulk finish")
        allBulkDone.expectedFulfillmentCount = 30

        for i in 0..<30 {
            scheduler.load(makeSchedulerRequest(key: "BULK_\(i)", priority: .bulk)) { _ in
                stateLock.lock()
                completedBulkCount += 1
                stateLock.unlock()
                allBulkDone.fulfill()
            }
        }

        scheduler.load(makeSchedulerRequest(key: "INTERACTIVE_HOVER", priority: .interactive)) { image in
            XCTAssertNotNil(image)
            stateLock.lock()
            bulkCompletedWhenInteractiveFinished = completedBulkCount
            stateLock.unlock()
            interactiveDone.fulfill()
        }

        wait(for: [interactiveDone, allBulkDone], timeout: 15.0)
        XCTAssertGreaterThanOrEqual(bulkCompletedWhenInteractiveFinished, 0)
        XCTAssertLessThan(bulkCompletedWhenInteractiveFinished, 15,
                          "Interactive request must jump ahead of queued bulk tasks (bulkCompleted=\(bulkCompletedWhenInteractiveFinished))")
    }

    func testImageLoadSchedulerPromotesQueuedBulkKeyOnInteractiveRequest() {
        let gateCondition = NSCondition()
        var gateOpen = false
        let orderLock = NSLock()
        var diskOrder: [String] = []
        var completionOrder: [String] = []
        var downloadCount = 0
        let dummyImage = makeDummyImage()

        let blockerStarted = expectation(description: "the single disk slot is occupied")

        // One disk slot, held by BLOCK, so everything after it stays queued.
        let scheduler = ImageLoadScheduler(
            maxConcurrentDiskReads: 1,
            maxConcurrentDownloads: 1,
            diskReader: { request in
                if request.key == "BLOCK" {
                    blockerStarted.fulfill()
                    gateCondition.lock()
                    while !gateOpen {
                        gateCondition.wait()
                    }
                    gateCondition.unlock()
                }
                orderLock.lock()
                diskOrder.append(request.key)
                orderLock.unlock()
                return dummyImage
            },
            downloader: { _, completion in
                orderLock.lock()
                downloadCount += 1
                orderLock.unlock()
                completion(ImageDownloadResult(image: dummyImage, data: nil, statusCode: 200, error: nil))
                return nil
            },
            completionDelivery: { image, completion in
                completion(image)
            }
        )

        let allDone = expectation(description: "every waiter completes")
        allDone.expectedFulfillmentCount = 1 + 1 + 10 + 1

        func record(_ name: String) -> (NSImage?) -> Void {
            return { image in
                XCTAssertNotNil(image, "\(name) must receive the image")
                orderLock.lock()
                completionOrder.append(name)
                orderLock.unlock()
                allDone.fulfill()
            }
        }

        scheduler.load(makeSchedulerRequest(key: "BLOCK", priority: .bulk), completion: record("BLOCK"))
        wait(for: [blockerStarted], timeout: 5.0)

        // TARGET is the oldest queued bulk key, so bulk LIFO alone would run it last.
        scheduler.load(makeSchedulerRequest(key: "TARGET", priority: .bulk), completion: record("TARGET-bulk"))
        for i in 0..<10 {
            scheduler.load(makeSchedulerRequest(key: "BULK_\(i)", priority: .bulk), completion: record("BULK_\(i)"))
        }
        // A hover asks for the same key interactively: the queued entry is promoted
        // and the new waiter joins it instead of starting a second read.
        scheduler.load(makeSchedulerRequest(key: "TARGET", priority: .interactive),
                       completion: record("TARGET-interactive"))

        gateCondition.lock()
        gateOpen = true
        gateCondition.broadcast()
        gateCondition.unlock()

        wait(for: [allDone], timeout: 10.0)

        orderLock.lock()
        let disk = diskOrder
        let completed = completionOrder
        let downloads = downloadCount
        orderLock.unlock()

        XCTAssertEqual(disk.first, "BLOCK")
        XCTAssertEqual(disk.dropFirst().first, "TARGET",
                       "The promoted key must be read right after the slot frees, ahead of every queued bulk key: \(disk)")
        XCTAssertEqual(disk.filter { $0 == "TARGET" }.count, 1, "Promotion must not add a second read")
        XCTAssertEqual(disk.count, 12)
        XCTAssertEqual(downloads, 0)
        // Both waiters of the coalesced key are served by that single read. Completion
        // order is not asserted: the scheduler launches the next queued read before it
        // delivers, so one bulk completion may legitimately interleave with them.
        XCTAssertTrue(completed.contains("TARGET-bulk"))
        XCTAssertTrue(completed.contains("TARGET-interactive"))
    }

    func testImageLoadSchedulerCancelPreventsQueuedBulkExecution() {
        let gateCondition = NSCondition()
        var gateOpen = false
        let startedLock = NSLock()
        var startedDiskKeys: [String] = []
        var startedNetworkKeys: [String] = []
        var cancelledCallbackInvoked = false
        let dummyImage = makeDummyImage()

        let sixInFlight = expectation(description: "6 blocking disk reads started")
        sixInFlight.expectedFulfillmentCount = 6

        let scheduler = ImageLoadScheduler(
            maxConcurrentDiskReads: 6,
            maxConcurrentDownloads: 4,
            diskReader: { request in
                startedLock.lock()
                startedDiskKeys.append(request.key)
                startedLock.unlock()

                if request.key.hasPrefix("BLOCK_") {
                    sixInFlight.fulfill()
                    gateCondition.lock()
                    while !gateOpen {
                        gateCondition.wait()
                    }
                    gateCondition.unlock()
                    return dummyImage
                }
                return nil
            },
            downloader: { request, completion in
                startedLock.lock()
                startedNetworkKeys.append(request.key)
                startedLock.unlock()
                completion(ImageDownloadResult(image: dummyImage, data: nil, statusCode: 200, error: nil))
                return nil
            },
            completionDelivery: { image, completion in
                completion(image)
            }
        )

        let blockersDone = expectation(description: "6 blockers finish")
        blockersDone.expectedFulfillmentCount = 6

        for i in 0..<6 {
            scheduler.load(makeSchedulerRequest(key: "BLOCK_\(i)", priority: .bulk)) { _ in
                blockersDone.fulfill()
            }
        }

        // Wait until all 6 disk slots are occupied so subsequent bulk items stay queued.
        wait(for: [sixInFlight], timeout: 5.0)

        var tokens: [ImageLoadToken] = []
        for i in 0..<10 {
            let token = scheduler.load(makeSchedulerRequest(key: "CANCELLED_\(i)", priority: .bulk)) { _ in
                startedLock.lock()
                cancelledCallbackInvoked = true
                startedLock.unlock()
            }
            tokens.append(token)
        }

        for token in tokens {
            token.cancel()
        }

        gateCondition.lock()
        gateOpen = true
        gateCondition.broadcast()
        gateCondition.unlock()

        wait(for: [blockersDone], timeout: 5.0)
        settle(0.1)

        startedLock.lock()
        let diskKeys = startedDiskKeys
        let netKeys = startedNetworkKeys
        let callbackFired = cancelledCallbackInvoked
        startedLock.unlock()

        XCTAssertFalse(callbackFired, "Cancelled callbacks must not fire")
        XCTAssertTrue(diskKeys.allSatisfy { !$0.hasPrefix("CANCELLED_") },
                      "Cancelled queued bulk tasks must not trigger disk reads: \(diskKeys)")
        XCTAssertTrue(netKeys.isEmpty, "Cancelled queued bulk tasks must not trigger downloads: \(netKeys)")
    }

    // MARK: - RelatedCardsBrowserPanel Lazy Loading (P0 Pkg 2)

    func testRelatedCardsBrowserLargePoolLazyLoadsOnlyVisibleCards() {
        var cards: [Card] = []
        cards.reserveCapacity(3_500)
        for i in 0..<3_500 {
            let card = Card()
            card.id = "LAZY_POOL_CARD_\(i)"
            card.name = "Pool Card \(i)"
            card.cost = i % 11
            card.type = .minion
            cards.append(card)
        }

        let viewModel = RelatedCardsBrowserViewModel()
        viewModel.reset(cardName: "Huge Pool", cards: cards)
        viewModel.useCardTiles = false

        let countLock = NSLock()
        var loadCallCount = 0
        let dummyImage = makeDummyImage()

        let countingLoader = RelatedCardsBrowserImageLoader(
            cachedImage: { _ in nil },
            loadImage: { _, completion in
                countLock.lock()
                loadCallCount += 1
                countLock.unlock()
                DispatchQueue.main.async {
                    completion(dummyImage)
                }
                return ImageLoadToken { _ in }
            }
        )

        let contentView = RelatedCardsBrowserContentView(viewModel: viewModel, imageLoader: countingLoader)
        let hostingView = NSHostingView(rootView: contentView)
        hostingView.frame = NSRect(x: 0, y: 0, width: 350, height: 480)

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 350, height: 480),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.alphaValue = 0
        window.contentView = hostingView
        window.orderFront(nil)
        defer { window.orderOut(nil) }

        window.layoutIfNeeded()
        hostingView.layoutSubtreeIfNeeded()

        let deadline = Date().addingTimeInterval(0.6)
        while Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
        }

        countLock.lock()
        let finalLoads = loadCallCount
        countLock.unlock()

        XCTAssertGreaterThan(finalLoads, 0, "Visible viewport cells should trigger lazy image loads")
        XCTAssertLessThan(finalLoads, 50,
                          "LazyVGrid with 3,500 cards in a 350x480 window must load < 50 cards (loaded \(finalLoads))")
    }
}
