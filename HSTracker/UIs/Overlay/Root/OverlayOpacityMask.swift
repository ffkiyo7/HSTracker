//
//  OverlayOpacityMask.swift
//  HSTracker
//
//  Created by Francisco Moraes on 9/11/26.
//  Copyright © 2026 Benjamin Michotte. All rights reserved.
//

import SwiftUI

// Port of HDT's Utility/Overlay/OverlayOpacityMask.cs, which OverlayWindow
// owns as its OpacityMaskOverlay and hands straight to its own
// UIElement.OpacityMask.
//
// The overlay covers the whole Hearthstone client, so anything the game draws
// on top of its own board - a hovered card blown up to full size, its tooltips
// and enchantment list, the discover choices, the friends list - comes out
// underneath it. This keeps a set of rectangles, keyed by what put them there,
// that are cut out of the overlay so the game shows through unobstructed.
//
// The rectangles are normalized to the canvas (0..1 on both axes, y down), the
// space RegionDrawer works in. WPF has DrawingBrush to turn them into a mask;
// SwiftUI does not, so what is published here is the rectangle list itself and
// RootOverlayOpacityMaskView builds the equivalent mask out of it.
//
// Everything here runs on the main thread, as HDT's does on the WPF dispatcher
// thread - callers coming off a watcher queue hop first.
class OverlayOpacityMask: ObservableObject {
    // The masked regions that will be rendered as transparent, grouped by origin key
    private var maskedRegions = [String: [CGRect]]()

    // HDT's Mask, the DrawingBrush OverlayWindow assigns to its OpacityMask.
    @Published private(set) var maskedRects = [CGRect]()

    // Debug affordance, off in every shipped build: flip this to true and
    // nothing is cut out of the overlay at all - the regions are outlined in
    // red and named instead (RootOverlayOpacityMaskDebugView), so a screenshot
    // says which region is sitting over whatever the overlay has lost. Read at
    // render time, so flipping it means a rebuild.
    static var debugShowRegions = false

    // The key each rect in maskedRects came from, in the same order, for the
    // labels the debug view draws. Only filled while debugShowRegions is on.
    @Published private(set) var maskedRectKeys = [String]()

    private var batchChanges = 0
    private var batchInProgress = false
    private var disabled = false

    /// Suppress mask updates and change events until `body` returns.
    ///
    /// HDT spells this `using var _ = StartBatchUpdate()`, deferring to the end
    /// of the calling method; a closure is the Swift equivalent, and an early
    /// `return` out of it commits the batch just as leaving the method does
    /// there.
    func batchUpdate(_ body: () -> Void) {
        batchInProgress = true
        body()
        batchInProgress = false
        if batchChanges > 0 {
            batchChanges = 0
            createOpacityMask()
        }
    }

    // Traces the mask's own traffic while debugShowRegions is on, so a region
    // that is never asked to go away can be told apart from one that is asked
    // and stays. Silent - and free - in a normal build.
    static func trace(_ message: @autoclosure () -> String) {
        guard debugShowRegions else { return }
        logger.debug("[opacity mask] \(message())")
    }

    func addMaskedRegion(_ key: String, _ region: CGRect) {
        // RegionDrawer normalizes by the Hearthstone window's size, which is
        // still zero until the window has been found - right after launching
        // into a running game - and makes every coordinate 0/0. The mask places
        // its cut-outs with .position(), and a NaN there trips an AppKit
        // assertion on macOS 12 (Sentry HSTRACKER-33C), so such a region is
        // dropped; the next update for the same key recomputes it.
        guard region.minX.isFinite && region.minY.isFinite
                && region.width.isFinite && region.height.isFinite else {
            OverlayOpacityMask.trace("add \(key) \(region) (not finite, dropped)")
            return
        }
        OverlayOpacityMask.trace("add \(key) \(region)")
        maskedRegions[key, default: [CGRect]()].append(region)

        if !batchInProgress {
            createOpacityMask()
        } else {
            batchChanges += 1
        }
    }

    func removeMaskedRegion(_ key: String) {
        OverlayOpacityMask.trace("remove \(key)"
                                 + (maskedRegions[key] == nil ? " (nothing to remove)" : ""))
        guard maskedRegions.removeValue(forKey: key) != nil else { return }

        if !batchInProgress {
            createOpacityMask()
        } else {
            batchChanges += 1
        }
    }

    // Drops the mask entirely while something the overlay draws itself has to
    // stay whole over the game - HDT disables it for the Inspiration panel,
    // which covers the middle of the screen and would otherwise be shot through
    // with whatever the cursor last hovered.
    func disable() {
        disabled = true
        if !maskedRects.isEmpty {
            maskedRects = [CGRect]()
        }
        createOpacityMask()
    }

    func enable() {
        disabled = false
        createOpacityMask()
    }

    private func createOpacityMask() {
        if disabled {
            return
        }
        // HDT excludes each region from a full-canvas RectangleGeometry in turn,
        // which is a true subtraction - overlapping regions stay excluded. The
        // rects go out as they are and RootOverlayOpacityMaskView punches them
        // out one by one with .destinationOut, which behaves the same way (an
        // even-odd fill would not: it would fill the overlaps back in, and card
        // regions routinely overlap their own tooltips).
        //
        // Ordered by key so the published list only changes when the regions
        // themselves do - a dictionary's own iteration order is not stable, and
        // HDT's Mask setter likewise only raises a change when the brush is a
        // different one.
        let keys = maskedRegions.keys.sorted()
        let rects = keys.flatMap { maskedRegions[$0] ?? [CGRect]() }
        if maskedRects != rects {
            maskedRects = rects
        }

        let names = OverlayOpacityMask.debugShowRegions
            ? keys.flatMap { key in (maskedRegions[key] ?? [CGRect]()).indices.map { "\(key) #\($0)" } }
            : [String]()
        if maskedRectKeys != names {
            maskedRectKeys = names
        }
    }

    /// True geometric subtraction of `cuts` from `canvas`, returning pairwise-disjoint
    /// kept rectangles. Overlapping cuts stay excluded (unlike even-odd fill) with zero
    /// bitmap allocation. Each cut is sanitized, clipped to `canvas`, and outward-aligned
    /// to device pixels (`floor` origin, `ceil` max edge) so game content is never drawn
    /// under half-covered overlay pixels. Returns `[]` when `canvas` is fully covered.
    static func subtractRects(canvas: CGRect,
                              cuts: [CGRect],
                              minStrip: CGFloat = 0.5,
                              scale: CGFloat = 1.0) -> [CGRect] {
        guard canvas.origin.x.isFinite, canvas.origin.y.isFinite,
              canvas.size.width.isFinite, canvas.size.height.isFinite,
              canvas.size.width > 0, canvas.size.height > 0 else {
            return []
        }

        let effectiveScale = (scale.isFinite && scale > 0) ? scale : 1.0
        let stripThreshold = (minStrip.isFinite && minStrip > 0) ? minStrip : 0
        var remaining = [canvas]

        for rawCut in cuts {
            guard !remaining.isEmpty else { break }
            guard rawCut.origin.x.isFinite, rawCut.origin.y.isFinite,
                  rawCut.size.width.isFinite, rawCut.size.height.isFinite else {
                continue
            }
            let normalized = CGRect(x: rawCut.origin.x,
                                    y: rawCut.origin.y,
                                    width: max(rawCut.size.width, 0),
                                    height: max(rawCut.size.height, 0))
            guard normalized.width > 0, normalized.height > 0 else { continue }

            let clipped = normalized.intersection(canvas)
            guard !clipped.isNull, !clipped.isEmpty, clipped.width > 0, clipped.height > 0 else {
                continue
            }

            let alignedMinX = floor(clipped.minX * effectiveScale) / effectiveScale
            let alignedMinY = floor(clipped.minY * effectiveScale) / effectiveScale
            let alignedMaxX = ceil(clipped.maxX * effectiveScale) / effectiveScale
            let alignedMaxY = ceil(clipped.maxY * effectiveScale) / effectiveScale
            let aligned = CGRect(x: alignedMinX,
                                 y: alignedMinY,
                                 width: alignedMaxX - alignedMinX,
                                 height: alignedMaxY - alignedMinY).intersection(canvas)
            guard !aligned.isNull, !aligned.isEmpty, aligned.width > 0, aligned.height > 0 else {
                continue
            }

            var nextRemaining = [CGRect]()
            nextRemaining.reserveCapacity(remaining.count + 3)

            for rect in remaining {
                let inter = rect.intersection(aligned)
                if inter.isNull || inter.width <= 0 || inter.height <= 0 {
                    nextRemaining.append(rect)
                    continue
                }

                // Split `rect \ inter` into up to 4 pairwise-disjoint sub-rectangles:
                // full-width top and bottom bands plus side strips clipped to `inter`'s y span.
                let candidates = [
                    CGRect(x: rect.minX, y: inter.maxY, width: rect.width, height: rect.maxY - inter.maxY),
                    CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: inter.minY - rect.minY),
                    CGRect(x: rect.minX, y: inter.minY, width: inter.minX - rect.minX, height: inter.height),
                    CGRect(x: inter.maxX, y: inter.minY, width: rect.maxX - inter.maxX, height: inter.height)
                ]
                for piece in candidates where piece.width > 0 && piece.height > 0
                    && piece.width >= stripThreshold && piece.height >= stripThreshold {
                    nextRemaining.append(piece)
                }
            }
            remaining = nextRemaining
        }

        return remaining
    }

    /// Converts normalized y-down cuts (`0...1`) into a single `CGPath` in non-flipped
    /// `maskedContainer` coordinates (y-up), containing only the kept (visible) areas.
    static func maskPath(normalizedCuts: [CGRect], bounds: CGRect, scale: CGFloat = 1.0) -> CGPath {
        let path = CGMutablePath()
        guard bounds.origin.x.isFinite, bounds.origin.y.isFinite,
              bounds.size.width.isFinite, bounds.size.height.isFinite,
              bounds.size.width > 0, bounds.size.height > 0 else {
            return path
        }

        let cuts: [CGRect] = normalizedCuts.compactMap { rect in
            guard rect.origin.x.isFinite, rect.origin.y.isFinite,
                  rect.size.width.isFinite, rect.size.height.isFinite else {
                return nil
            }
            let width = max(rect.size.width, 0)
            let height = max(rect.size.height, 0)
            guard width > 0, height > 0 else { return nil }
            let x = bounds.minX + rect.minX * bounds.width
            let y = bounds.minY + bounds.height - (rect.minY + height) * bounds.height
            return CGRect(x: x, y: y, width: width * bounds.width, height: height * bounds.height)
        }

        let kept = subtractRects(canvas: bounds, cuts: cuts, scale: scale)
        for rect in kept {
            path.addRect(rect)
        }
        return path
    }
}

// The mask itself: an opaque canvas with every masked region punched out of it.
//
// Lives in its own view, observing the mask directly, so a change to the
// regions redraws this and not the whole overlay tree it is applied to.
struct RootOverlayOpacityMaskView: View {
    @ObservedObject var mask: OverlayOpacityMask
    let size: CGSize

    var body: some View {
        ZStack {
            Rectangle()
                .fill(Color.black)
            ForEach(Array(debugRects.enumerated()), id: \.offset) { _, rect in
                Rectangle()
                    .fill(Color.black)
                    .frame(width: max(rect.width, 0) * size.width,
                           height: max(rect.height, 0) * size.height)
                    .position(x: rect.midX * size.width, y: rect.midY * size.height)
                    .blendMode(.destinationOut)
            }
        }
        .compositingGroup()
    }

    // Nothing is punched out while the regions are being debugged, so the
    // overlay stays whole and the outlines can be compared against what it
    // draws.
    private var debugRects: [CGRect] {
        OverlayOpacityMask.debugShowRegions ? [CGRect]() : mask.maskedRects
    }
}

// The debug counterpart to the mask: every masked region outlined in red and
// named by the key that put it there. Draws nothing at all unless
// OverlayOpacityMask.debugShowRegions is on, and takes no hit testing either
// way - it is applied over the masked overlay in RootOverlayView, so the
// outlines survive the very cut-outs they describe.
struct RootOverlayOpacityMaskDebugView: View {
    @ObservedObject var mask: OverlayOpacityMask
    let size: CGSize

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.clear
            if OverlayOpacityMask.debugShowRegions {
                ForEach(Array(mask.maskedRects.enumerated()), id: \.offset) { index, rect in
                    region(rect, index: index, name: index < mask.maskedRectKeys.count
                           ? mask.maskedRectKeys[index]
                           : "#\(index)")
                }
            }
        }
        .allowsHitTesting(false)
    }

    private func region(_ rect: CGRect, index: Int, name: String) -> some View {
        let width = max(rect.width, 0) * size.width
        let height = max(rect.height, 0) * size.height

        return ZStack(alignment: .topLeading) {
            Rectangle()
                .stroke(Color.red, lineWidth: 2)
                .frame(width: width, height: height)

            // The key, plus the normalized origin the region was computed at -
            // which is what RegionDrawer's own numbers can be matched against.
            //
            // Stepped down the rect by its index in the list: one key routinely
            // contributes several regions sharing a top edge (a BigCard's card,
            // tooltip and enchantment list all start at the same y), and
            // labels drawn at the same spot would hide each other.
            Text(verbatim: String(format: "%@  %.3f, %.3f", name, rect.origin.x, rect.origin.y))
                .font(.system(size: 11, weight: .bold))
                .foregroundColor(.white)
                .padding(.horizontal, 3)
                .background(Color.red)
                .fixedSize()
                .offset(x: 2, y: 2 + CGFloat(index % 4) * 15)
        }
        .frame(width: width, height: height, alignment: .topLeading)
        .offset(x: rect.origin.x * size.width, y: rect.origin.y * size.height)
    }
}
