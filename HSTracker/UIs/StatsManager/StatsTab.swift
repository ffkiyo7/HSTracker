//
//  StatsTab.swift
//  HSTracker
//
//  Created by Matthew Welborn on 6/25/16.
//  Copyright © 2016 Benjamin Michotte. All rights reserved.
//

import Cocoa

class StatsTab: NSViewController {

    @IBOutlet var modePicker: NSPopUpButton!
    @IBOutlet var statsTable: NSTableView!
    @IBOutlet var seasonPicker: NSPopUpButton!
    
    var deck: Deck? 
    
    var statsTableItems = [StatsTableRow]()
    
    // Fork: ranked and casual are also offered per format, each right after
    // the mode's all-formats entry.
    let modePickerItems: [(mode: GameMode, format: Format?)] = {
        let formats: [Format] = [.standard, .wild, .classic, .twist]
        var items: [(mode: GameMode, format: Format?)] = [(.all, nil)]
        for mode in [GameMode.ranked, .casual] {
            items.append((mode: mode, format: nil))
            for format in formats {
                items.append((mode: mode, format: format))
            }
        }
        for mode in [GameMode.brawl, .arena, .friendly, .practice] {
            items.append((mode: mode, format: nil))
        }
        return items
    }()

    private var rankedItemIndex: Int {
        return modePickerItems.firstIndex { $0.mode == .ranked && $0.format == nil }!
    }

    private static func title(of item: (mode: GameMode, format: Format?)) -> String {
        guard let format = item.format else { return item.mode.userFacingName }
        return "\(item.mode.userFacingName) · \(String.localizedString("DeckType_\(format.rawValue)", comment: ""))"
    }
    var observer: NSObjectProtocol?
    
    override func viewDidLoad() {
        super.viewDidLoad()
    
        for item in modePickerItems {
            modePicker.addItem(withTitle: StatsTab.title(of: item))
        }
        modePicker.selectItem(at: rankedItemIndex)
        
        seasonPicker.addItem(withTitle: String.localizedString("all_seasons", comment: ""))
        if let deck = self.deck {
            let seasons = Array(deck.gameStats).compactMap({ $0.season })
                .sorted().reversed()
            for season in seasons {
                seasonPicker.addItem(
                    withTitle: String(format: String.localizedString("season", comment: ""),
                        NSNumber(value: season as Int)))
                seasonPicker.lastItem?.tag = season
            }
        }
        seasonPicker.selectItem(at: 0)
        
        update()
        
        statsTable.delegate = self
        statsTable.dataSource = self
        
        let descClass = NSSortDescriptor(key: "opponentClassName", ascending: true)
        let descRecord = NSSortDescriptor(key: "totalGames", ascending: false)
        let descWinrate = NSSortDescriptor(key: "winRateNumber", ascending: false)
        let descCI = NSSortDescriptor(key: "confidenceWindow", ascending: true)
        
        statsTable.tableColumns[0].sortDescriptorPrototype = descClass
        statsTable.tableColumns[1].sortDescriptorPrototype = descRecord
        statsTable.tableColumns[2].sortDescriptorPrototype = descWinrate
        statsTable.tableColumns[3].sortDescriptorPrototype = descCI
        
        // swiftlint:disable line_length
        statsTable.tableColumns[3].headerToolTip = String.localizedString("It is 90% certain that the true winrate falls between these values.", comment: "")
        // swiftlint:enable line_length
        
        // We need to update the display when the
        // stats change
        self.observer = NotificationCenter.default.addObserver(forName: NSNotification.Name(rawValue: Events.reload_decks), object: nil, queue: OperationQueue.main) { _ in
            self.update()
        }
    }
    
    deinit {
        if let observer = self.observer {
            NotificationCenter.default.removeObserver(observer)
        }
    }

    func sortStatsTable() {
        let sorted = (statsTableItems as NSArray)
            .sortedArray(using: statsTable.sortDescriptors)
        if let _statsTableItems = sorted as? [StatsTableRow] {
            statsTableItems = _statsTableItems
        }
    }
        
    func update() {
        if let deck = self.deck, !deck.isInvalidated {
            var index = modePicker.indexOfSelectedItem
            if index == -1 { // In case somehow nothing is selected
                modePicker.selectItem(at: rankedItemIndex)
                index = modePicker.indexOfSelectedItem
            }
            var season = seasonPicker.indexOfSelectedItem
            if season == -1 {
                season = 0
                seasonPicker.selectItem(at: 0)
            }
            if season > 0 {
                season = seasonPicker.selectedTag()
            }
            
            let item = modePickerItems[index]
            DispatchQueue.main.async {
                self.statsTableItems = StatsHelper.getStatsUITableData(deck: deck,
                                                        mode: item.mode,
                                                        format: item.format,
                                                        season: season)
                self.sortStatsTable()
                self.statsTable.reloadData()
            }
        } else {
            DispatchQueue.main.async {
                self.statsTableItems = []
                self.statsTable.reloadData()
            }
        }
    }
    
    @IBAction func modeSelected(_ sender: AnyObject) {
        update()
    }
    
    @IBAction func changeSeason(_ sender: AnyObject) {
        update()
    }
}

extension StatsTab: NSTableViewDataSource {
    func numberOfRows(in tableView: NSTableView) -> Int {
        if tableView == statsTable {
            return statsTableItems.count
        } else {
            return 0
        }
    }
}

extension StatsTab: NSTableViewDelegate {
    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?,
                   row: Int) -> NSView? {
        
        if tableView != statsTable {
            return nil
        }
        
        var image: NSImage?
        var text: String = ""
        var cellIdentifier: String = ""
        var alignment: NSTextAlignment = NSTextAlignment.left
        
        let item = statsTableItems[row]
        
        if tableColumn == tableView.tableColumns[0] {
            image = NSImage(named: item.classIcon)
            text  = item.opponentClassName
            alignment = NSTextAlignment.left
            cellIdentifier = "StatsClassCellID"
        } else if tableColumn == tableView.tableColumns[1] {
            text = item.record
            alignment = NSTextAlignment.right
            cellIdentifier = "StatsRecordCellID"
        } else if tableColumn == tableView.tableColumns[2] {
            text = item.winRate
            alignment = NSTextAlignment.right
            cellIdentifier = "StatsWinRateCellID"
        } else if tableColumn == tableView.tableColumns[3] {
            text = item.confidenceInterval
            alignment = NSTextAlignment.right
            cellIdentifier = "StatsCICellID"
        }
        
        if let cell = tableView.makeView(withIdentifier: NSUserInterfaceItemIdentifier(rawValue: cellIdentifier), owner: nil)
            as? NSTableCellView {
            cell.textField?.stringValue = text
            cell.imageView?.image = image ?? nil
            cell.textField?.alignment = alignment
            
            return cell
        }
        
        return nil
    }
    
    func tableView(_ tableView: NSTableView,
                   sortDescriptorsDidChange oldDescriptors: [NSSortDescriptor]) {
        if tableView == statsTable {
            DispatchQueue.main.async {
                self.sortStatsTable()
                self.statsTable.reloadData()
            }
        }
    }
    
}
