import AppKit
import ApplicationServices
import CoreGraphics
import Foundation
import Vision

let action = CommandLine.arguments[2]
let label = CommandLine.arguments.count > 3 ? CommandLine.arguments[3] : ""
if action == "button" {
    func attribute(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
        var result: CFTypeRef?
        return AXUIElementCopyAttributeValue(element, key as CFString, &result) == .success ? result : nil
    }
    func descendants(_ element: AXUIElement, depth: Int) -> [AXUIElement] {
        guard depth > 0, let role = attribute(element, "AXRole") as? String else { return [] }
        if role == "AXButton" { return [element] }
        if ["AXBrowser", "AXScrollArea", "AXTable", "AXOutline", "AXWebArea"].contains(role) { return [] }
        let children = attribute(element, "AXChildren") as? [AXUIElement] ?? []
        return children.prefix(12).flatMap { descendants($0, depth: depth - 1) }
    }
    guard let editor = NSRunningApplication.runningApplications(withBundleIdentifier: "com.microsoft.VSCode").only,
          editor.isActive, AXIsProcessTrusted() else {
        fatalError("Expected one active, accessible VS Code process.")
    }
    let application = AXUIElementCreateApplication(editor.processIdentifier)
    AXUIElementSetMessagingTimeout(application, 1)
    let windows = attribute(application, "AXWindows") as? [AXUIElement] ?? []
    let panels = windows.flatMap { window -> [AXUIElement] in
        let sheets = attribute(window, "AXSheets") as? [AXUIElement] ?? []
        if !sheets.isEmpty { return sheets }
        return attribute(window, "AXSubrole") as? String == "AXDialog" ? [window] : []
    }
    let buttons = panels.flatMap { descendants($0, depth: 6) }
    let names = buttons.compactMap { attribute($0, "AXTitle") as? String }
    let matches = buttons.filter { attribute($0, "AXTitle") as? String == label }
    guard let button = matches.only else {
        fatalError("Expected one native button named \(label). Observed: \(names).")
    }
    let pressed = AXUIElementPerformAction(button, kAXPressAction as CFString)
    guard pressed == .success else { fatalError("Native action failed: \(pressed.rawValue).") }
    print("pressed native \(label)")
    exit(0)
}

let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
let screenshot = URL(fileURLWithPath: CommandLine.arguments[1])
try VNImageRequestHandler(url: screenshot).perform([request])
let observations = (request.results ?? []).compactMap { $0.topCandidates(1).first }
let text = observations.map(\.string).joined(separator: " ").lowercased()
let prompt = text.contains("hosted-compute") && text.contains("find devices on local networks")
guard action == "decline", prompt else {
    print("no-runner-network-prompt")
    exit(0)
}
let buttons = observations.compactMap { observation -> CGRect? in
    guard let range = observation.string.range(of: "Don[’']t Allow", options: [.regularExpression, .caseInsensitive]),
          let rectangle = try? observation.boundingBox(for: range) else { return nil }
    return rectangle.boundingBox
}
guard buttons.count == 1, let button = buttons.first, CGPreflightPostEventAccess() else {
    fatalError("Could not uniquely recognize the requested macOS button: \(action) \(label).")
}
let display = CGDisplayBounds(CGMainDisplayID())
let click = CGPoint(x: display.minX + button.midX * display.width,
                    y: display.minY + (1 - button.midY) * display.height)
CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: click, mouseButton: .left)?.post(tap: .cghidEventTap)
CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: click, mouseButton: .left)?.post(tap: .cghidEventTap)
print("declined-runner-network-prompt")

extension Array {
    var only: Element? { count == 1 ? first : nil }
}
