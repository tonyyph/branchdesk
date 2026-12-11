// Prints the accessibility tree of one app's first window, one element per
// line: role <TAB> name <TAB> description <TAB> subrole. Used by
// scripts/native-smoke.mjs for the VoiceOver check: walking the tree through
// System Events costs three Apple events per element (over a minute for
// Compare), this reads it in one pass. Read only: it never performs an
// action or sets a value.
//
// usage: ax-tree <pid>     exit 2: this process is not trusted for
//                          Accessibility (the runner then falls back to
//                          System Events); exit 3: no window.
import ApplicationServices
import Foundation

func attr(_ el: AXUIElement, _ name: String) -> AnyObject? {
  var v: AnyObject?
  return AXUIElementCopyAttributeValue(el, name as CFString, &v) == .success ? v : nil
}

func text(_ v: AnyObject?) -> String {
  guard let s = v as? String else { return "" }
  // one line, bounded: names are labels, not content
  let flat = s.replacingOccurrences(of: "\t", with: " ").replacingOccurrences(of: "\n", with: " ")
  return String(flat.prefix(200))
}

guard CommandLine.arguments.count == 2, let pid = pid_t(CommandLine.arguments[1]) else {
  FileHandle.standardError.write("usage: ax-tree <pid>\n".data(using: .utf8)!)
  exit(64)
}
guard AXIsProcessTrusted() else { exit(2) }

let app = AXUIElementCreateApplication(pid)
AXUIElementSetMessagingTimeout(app, 2)
guard let windows = attr(app, kAXWindowsAttribute) as? [AXUIElement], let window = windows.first else { exit(3) }

// the window's own buttons carry no description; macOS speaks their role
// description ("close button"), as System Events reports it
let windowButtons: Set<String> = ["AXCloseButton", "AXMinimizeButton", "AXZoomButton", "AXFullScreenButton"]

var out = ""
var count = 0
var webElements = 0
func walk(_ el: AXUIElement, _ depth: Int, _ inWeb: Bool) {
  if count >= 5000 || depth > 60 { return }
  count += 1
  let role = text(attr(el, kAXRoleAttribute))
  var name = text(attr(el, kAXTitleAttribute))
  if name.isEmpty && role == "AXStaticText" { name = text(attr(el, kAXValueAttribute)) }
  let subrole = text(attr(el, kAXSubroleAttribute))
  var desc = text(attr(el, kAXDescriptionAttribute))
  if desc.isEmpty && name.isEmpty && windowButtons.contains(subrole) {
    desc = text(attr(el, kAXRoleDescriptionAttribute))
  }
  out += "\(role)\t\(name)\t\(desc)\t\(subrole)\n"
  if inWeb { webElements += 1 }
  let childrenInWeb = inWeb || role == "AXWebArea"
  for child in (attr(el, kAXChildrenAttribute) as? [AXUIElement]) ?? [] { walk(child, depth + 1, childrenInWeb) }
}

// WebKit builds the web area's tree only after a first query: ask again
// (up to ~3 s) until the page's own elements are there. The window itself
// is not part of "entire contents"; start at its children.
for attempt in 0..<8 {
  out = ""
  count = 0
  webElements = 0
  for child in (attr(window, kAXChildrenAttribute) as? [AXUIElement]) ?? [] { walk(child, 0, false) }
  if webElements > 0 { break }
  if attempt < 7 { usleep(400_000) }
}
FileHandle.standardOutput.write(out.data(using: .utf8)!)
