// 一次性生成排序基准（T2-02）：CardDefs.xml 全部 <Entity> 的 CARDNAME(185) zhCN 唯一值，
// 按 Swift `String <` 排序，每行一个，写到 zhcn_names_sorted_swift.txt。
// `hs-carddb` 的 tests/zhcn_sort.rs 断言 Rust `str::cmp` 排出的顺序与之逐条一致。
//
// 用法（仓库根目录）：
//   swift core/hs-carddb/tests/data/gen_zhcn_names_sorted.swift \
//     <CardDefs.xml> core/hs-carddb/tests/data/zhcn_names_sorted_swift.txt

import Foundation

final class Collector: NSObject, XMLParserDelegate {
    var names = Set<String>()
    private var inCardName = false
    private var inZh = false
    private var text = ""

    func parser(_ parser: XMLParser, didStartElement elementName: String, namespaceURI: String?,
                qualifiedName qName: String?, attributes attributeDict: [String: String] = [:]) {
        if elementName == "Tag" {
            inCardName = attributeDict["enumID"] == "185" && attributeDict["type"] == "LocString"
        } else if inCardName && elementName == "zhCN" {
            inZh = true
            text = ""
        }
    }

    func parser(_ parser: XMLParser, foundCharacters string: String) {
        if inZh {
            text += string
        }
    }

    func parser(_ parser: XMLParser, didEndElement elementName: String, namespaceURI: String?,
                qualifiedName qName: String?) {
        if elementName == "zhCN" && inZh {
            names.insert(text)
            inZh = false
        } else if elementName == "Tag" {
            inCardName = false
        }
    }
}

let args = CommandLine.arguments
guard args.count == 3, let parser = XMLParser(contentsOf: URL(fileURLWithPath: args[1])) else {
    FileHandle.standardError.write(Data("usage: gen_zhcn_names_sorted.swift <CardDefs.xml> <out.txt>\n".utf8))
    exit(2)
}
let collector = Collector()
parser.delegate = collector
guard parser.parse() else {
    FileHandle.standardError.write(Data("XML 解析失败\n".utf8))
    exit(1)
}
for name in collector.names where name.contains("\n") {
    FileHandle.standardError.write(Data("卡名含换行，无法按行存：\(name)\n".utf8))
    exit(1)
}
let sorted = collector.names.sorted(by: <)
try (sorted.joined(separator: "\n") + "\n").write(toFile: args[2], atomically: true, encoding: .utf8)
print("\(sorted.count) 个唯一 zhCN 卡名已按 Swift String < 排序写入 \(args[2])")
