//
//  FormatType.swift
//  HSTracker
//
//  Created by Benjamin Michotte on 29/12/16.
//  Copyright © 2016 Benjamin Michotte. All rights reserved.
//

import Foundation

enum FormatType: Int, CaseIterable {
    case ft_unknown = 0,
    ft_wild = 1,
    ft_standard = 2,
    ft_classic = 3,
    ft_twist = 4
}

extension FormatType {
    /// Fork: the `FormatType=` value of Power.log's `GameState.DebugPrintGame()`, e.g. `FT_WILD`.
    init?(rawString: String) {
        let string = rawString.lowercased()
        guard let value = FormatType.allCases.first(where: { "\($0)" == string }) else { return nil }
        self = value
    }
}
