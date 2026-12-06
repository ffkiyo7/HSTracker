//
//  StatBar.swift
//  HSTracker
//
//  Created by Francisco Moraes on 8/26/26.
//  Copyright © 2026 Benjamin Michotte. All rights reserved.
//

import Foundation

struct StatBar {
    let label: String
    let barHeight: Double
    let isMedian: Bool
    /// The cards in this bucket and in the fullest one: `barHeight` is drawn
    /// from them, and the Golden Oracle records them instead of the float.
    let count: Int
    let maxCount: Int
}
