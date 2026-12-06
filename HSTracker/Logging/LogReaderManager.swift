/*
* This file is part of the HSTracker package.
* (c) Benjamin Michotte <bmichotte@gmail.com>
*
* For the full copyright and license information, please view the LICENSE
* file that was distributed with this source code.
*
* Created on 13/02/16.
*/

import Foundation

final class LogReaderManager {
	
    // lower update times result in faster operation but higher CPU usage
	static let updateDelay: TimeInterval = 0.05

    // how long stop() waits for the reader thread to leave its loop
    static let stopTimeout: TimeInterval = 5.0
	
    let powerGameStateParser: PowerGameStateParser
    let rachelleHandler = RachelleHandler()
	let arenaHandler: LogEventParser
	let loadingScreenHandler: LogEventParser
    let choicesHandler: ChoicesHandler
    let gameInfoHandler: GameInfoHandler

    private let powerLog: LogReader
    private let rachelle: LogReader
    private let arena: LogReader
    private let loadingScreen: LogReader

    private var readers: [LogReader] {
        return [powerLog, rachelle, arena, loadingScreen]
    }
    
    public static let dateStringFormatter: LogDateFormatter = {
        let formatter = LogDateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "HH:mm:ss"
        return formatter
    }()
    
    public static let iso8601StringFormatter: LogDateFormatter = {
        let formatter = LogDateFormatter()
        formatter.dateFormat = "yyyy-MM-dd'T'HH:mm:ssZZZZZ"
        return formatter
    }()
    
    public static let fullDateStringFormatter: LogDateFormatter = {
        let formatter = LogDateFormatter()
        formatter.dateFormat = "yyyy-MM-dd HH:mm:ssZZZZZ"
        return formatter
    }()
	
    public static let timeZone = TimeZone.current
    public static let calendar = Calendar.current

    /// The stretches of the current game a Semi-Stable Portal's Rewind took
    /// back. Their lines never happened as far as the game is concerned, so
    /// they are skipped when the log is read again after the rewind.
    var ignoredTimeRanges: [ClosedRange<LogDate>] = []

    let logPath: String

    private let rewoundEntityCreations = RewoundEntityCreationFilter()
    private var enteredRewoundPlays = Set<LogDate>()

    /// Fork: a rewound stretch starts at the rewound PLAY block, not at the first line sharing its
    /// timestamp. PowerTaskList lines logged before that BLOCK_START at the same time (the previous
    /// block's BLOCK_END, its last tag changes) did happen; skipping them left the parser inside a
    /// block that never ended (10-05 log, the second Rewind of game 7).
    static func isRewound(_ line: LogLine, ranges: [ClosedRange<LogDate>], entered: inout Set<LogDate>) -> Bool {
        guard let range = ranges.first(where: { $0.contains(line.time) }) else { return false }
        guard line.time == range.lowerBound, !entered.contains(range.lowerBound),
              line.content.hasPrefix("PowerTaskList.") else { return true }
        guard line.content.contains("BLOCK_START BlockType=PLAY") else { return false }
        entered.insert(range.lowerBound)
        return true
    }

    private(set) var running = false
    private var stopped = false
    private var queue: DispatchQueue?
    /// Signalled by the worker once `startLogReaders()` has returned, so
    /// `stop()` can wait for it instead of leaving a second reader racing the
    /// first one.
    private let finished = DispatchSemaphore(value: 0)
    private let coreManager: CoreManager
    
	init(logPath: String, coreManager: CoreManager) {
        self.coreManager = coreManager
        self.logPath = logPath
		loadingScreenHandler = LoadingScreenHandler(with: coreManager)
		powerGameStateParser = PowerGameStateParser(with: coreManager.game)
		arenaHandler = ArenaHandler(with: coreManager)
        choicesHandler = ChoicesHandler(with: coreManager.game)
		
        let plReader = LogReaderInfo(name: .power,
                                     startsWithFilters: ["PowerTaskList.DebugPrintPower", "GameState.", "PowerProcessor.EndCurrentTaskList"],
                                     containsFilters: ["Begin Spectating", "Start Spectator",
                                                       "End Spectator"])
        powerLog = LogReader(info: plReader, logPath: logPath, removeLogfile: !Settings.keepPowerLog)

        rachelle = LogReader(info: LogReaderInfo(name: .rachelle), logPath: logPath)
        arena = LogReader(info: LogReaderInfo(name: .arena), logPath: logPath)
        loadingScreen = LogReader(info: LogReaderInfo(name: .loadingScreen,
                                                      startsWithFilters: ["LoadingScreen.OnSceneLoaded", "Gameplay", "LoadingScreen.OnScenePreUnload", "MulliganManager.HandleGameStart"]),
                                  logPath: logPath)
        gameInfoHandler = GameInfoHandler(with: coreManager.game)
    }

    func start() {
        guard !running else {
            logger.error("LogReaderManager is already running")
            return
        }
        logger.info("LogReaderManager is starting")
        
        queue = DispatchQueue(label: "net.hearthsim.hstracker.logReaderManager", attributes: [])
        
        guard let queue = queue else {
            logger.error("LogReaderManager can not create queue")
            return
        }
        self.stopped = false
        self.running = true
        queue.async {
            self.startLogReaders()
            self.finished.signal()
        }
    }
    
    private func startLogReaders() {
        enteredRewoundPlays.removeAll()
        // Do not clear `stopped` here: a stop() that arrives before this block
        // starts running has to take effect, otherwise the loop would outlive
        // its manager and keep driving the watchers alongside a newer reader.
        let entryPoint = self.entryPoint()
        for reader in readers {
            reader.start(manager: self, entryPoint: entryPoint)
        }
        
        while !stopped {
            autoreleasepool {
                var processMap = [LogDate: [LogLine]]()

                for reader in readers {
                    if stopped {
                        break
                    }
                    let loglines = reader.collect()
                    for line in loglines {
                        if stopped {
                            break
                        }
                        var lineList = processMap[line.time] ?? [LogLine]()
                        lineList.append(line)
                        processMap[line.time] = lineList
                    }
                    
                }
                
                let keys = processMap.keys.sorted()
                for time in keys {
                    if let lineList = processMap[time] {
                        if stopped {
                            break
                        }
                        for line in lineList {
                            if stopped {
                                break
                            }
                            processLine(line: line)
                        }
                    }
                }
                processMap.removeAll()
                // Fork: mods read the game here - between batches nothing else writes entities
                ModManager.shared.parserBatchDidEnd(coreManager.game, linesProcessed: !keys.isEmpty,
                                                    idle: powerGameStateParser.currentBlock == nil)
            }
            Thread.sleep(forTimeInterval: LogReaderManager.updateDelay)
        }
    }

    /// Makes the worker drop the rest of the lines it has collected, without
    /// waiting for it. Safe to call from the worker itself, unlike stop().
    func requestStop() {
        stopped = true
    }

	func stop(eraseLogFile: Bool) {
        guard running else {
            return
        }
        logger.info("Stopping all trackers")
        stopped = true
        for reader in readers {
			reader.stop(eraseLogFile: eraseLogFile && !(reader === powerLog && Settings.keepPowerLog))
        }
        // Wait for the worker to actually leave its loop. Returning early would
        // let a freshly started manager process the same log lines in parallel
        // with this one, which races every watcher they share.
        if finished.wait(timeout: .now() + LogReaderManager.stopTimeout) == .timedOut {
            logger.error("LogReaderManager did not stop within \(LogReaderManager.stopTimeout)s")
        }
        running = false
    }

	func restart(eraseLogFile: Bool = false) {
        logger.info("LogReaderManager is restarting")
		stop(eraseLogFile: eraseLogFile)
        start()
    }

    private func entryPoint() -> LogDate {
        let powerEntry = powerLog.findEntryPoint(choices:
            ["tag=STATE value=COMPLETE", "End Spectator"])
        let loadingScreenEntry = loadingScreen.findEntryPoint(choice: "Gameplay.Start")

        let pe = LogReaderManager.iso8601StringFormatter.string(from: powerEntry)
        let lse = LogReaderManager.iso8601StringFormatter.string(from: loadingScreenEntry)
        logger.verbose("powerEntry : \(pe) / loadingScreenEntry : \(lse)")
        
        return powerEntry > loadingScreenEntry ? powerEntry : loadingScreenEntry
	}
	
    /// Creation-tag actions the power parser is still holding back.
    var powerParserQueuedActionCount: Int {
        return powerGameStateParser.queuedActionCount
    }

	func processLine(line: LogLine) {
        // skip rewound lines, but keep the entities they created in the uploaded log:
        // a rewind does not un-create them and later lines still reference them.
        if LogReaderManager.isRewound(line, ranges: ignoredTimeRanges, entered: &enteredRewoundPlays) {
            if rewoundEntityCreations.keepInPowerLog(line) {
                coreManager.game.add(powerLog: line)
            }
            return
        }

        rewoundEntityCreations.reset()
        coreManager.game.gameTime = line.time

        // Fork: after the rewind skip - a skipped line is no latency.
        LatencyProbe.shared.logLineStarted(time: line.time)
        switch line.namespace {
        case .power:
            if line.content.hasPrefix("GameState.") {
                coreManager.game.add(powerLog: line)
                if line.content.hasPrefix("GameState.DebugPrintEntityChoices") ||
                    line.content.hasPrefix("GameState.DebugPrintEntitiesChosen") {
                    self.choicesHandler.handle(logLine: line)
                } else {
                    self.choicesHandler.flush()
                }
                if line.content.hasPrefix("GameState.DebugPrintGame")
                    || line.content.hasPrefix(GameInfoHandler.createGamePrefix) {
                    gameInfoHandler.handle(logLine: line)
                }
            } else if line.content.hasPrefix("PowerProcessor.EndCurrentTaskList") {
                choicesHandler.handle(logLine: line)
            } else {
                let inBlock = powerGameStateParser.currentBlock != nil
                self.powerGameStateParser.handle(logLine: line)
                choicesHandler.flush()
                // Fork: the outermost block just closed - a consistent point even when the next
                // block opens later in this same batch (cards played back to back).
                if inBlock && powerGameStateParser.currentBlock == nil {
                    ModManager.shared.parserTopBlockDidClose(coreManager.game)
                }
            }
        case .rachelle: self.rachelleHandler.handle(logLine: line)
        case .arena: self.arenaHandler.handle(logLine: line)
        case .loadingScreen: self.loadingScreenHandler.handle(logLine: line)
        default: break
        }
	}
}
