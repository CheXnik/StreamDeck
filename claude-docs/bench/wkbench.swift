// Стенд замеров окна StreamDeck в WKWebView (тот же движок, что у программы на Tauri). Как пользоваться - claude-docs/perf.md
// Запускать через `npm run bench` в app/ (scripts/bench.ts): он собирает демо-окно, скрипты замеров и сам стенд, потом
// зовёт wkbench <папка демо-сборки> <папка со скриптами perf-init.js и wk-driver.js> [ширина высота]
// Переменные: BENCH_COLD=1 - холодный кэш шейдеров (как после обновления), BENCH_MAXPX=6e6 - другой потолок пикселей,
// BENCH_REPLACE=файл.json - опыт: [[начало имени файла (deck3d, index), что заменить, на что], ...], BENCH_CONFIG - файл
// настроек (по умолчанию настоящий config.json программы)
import Cocoa
import WebKit

let args = CommandLine.arguments
let root = URL(fileURLWithPath: args[1])
let bench = URL(fileURLWithPath: args[2])
let W = args.count > 4 ? Double(args[3])! : 1280, H = args.count > 4 ? Double(args[4])! : 820

// 3D-вид (кусок сборки deck3d-*.js): крючки замеров в нём уже есть (bench.__onRenderer), здесь - только опыты
func hook(_ s: String) -> String {
  var s = s
  if ProcessInfo.processInfo.environment["BENCH_COLD"] != nil {   // холодный кэш шейдеров: как после обновления программы
    // комментарии ANGLE выбрасывает - меняем само число в шейдере (на глаз незаметно), иначе Metal берёт готовое из кэша
    let k = Int.random(in: 1...9999)
    s = s.replacingOccurrences(of: "q.yzx + 33.33)", with: "q.yzx + " + String(format: "%.6f", 33.33 + Double(k) * 0.00007) + ")")
    s = s.replacingOccurrences(of: "vec3 board = vec3(0.008, 0.075, 0.06);", with: "vec3 board = vec3(0.008, 0.075, " + String(format: "%.7f", 0.06 + Double(k) * 0.0000013) + ");")
  }
  if let px = ProcessInfo.processInfo.environment["BENCH_MAXPX"] {
    s = s.replacingOccurrences(of: "const MAX_PIXELS = 6e6;", with: "const MAX_PIXELS = " + px + ";")
  }
  return s
}
let types = ["html": "text/html", "js": "text/javascript", "css": "text/css", "glb": "model/gltf-binary", "jpg": "image/jpeg", "woff2": "font/woff2", "json": "application/json", "svg": "image/svg+xml", "map": "application/json"]

final class Handler: NSObject, WKURLSchemeHandler, WKScriptMessageHandler {
  func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
    let url = task.request.url!
    let file = root.appendingPathComponent(String(url.path.dropFirst()))
    guard var data = try? Data(contentsOf: file) else {
      task.didReceive(HTTPURLResponse(url: url, statusCode: 404, httpVersion: "HTTP/1.1", headerFields: [:])!)
      task.didFinish(); return
    }
    if file.lastPathComponent.hasPrefix("deck3d") && file.pathExtension == "js" { data = hook(String(data: data, encoding: .utf8)!).data(using: .utf8)! }
    // опыты: BENCH_REPLACE - файл JSON [[имя файла, что заменить, на что], ...]
    if ["js", "html"].contains(file.pathExtension), let rf = ProcessInfo.processInfo.environment["BENCH_REPLACE"], let j = try? Data(contentsOf: URL(fileURLWithPath: rf)),
       let list = try? JSONSerialization.jsonObject(with: j) as? [[String]] {
      var text = String(data: data, encoding: .utf8) ?? ""
      for r in list where file.lastPathComponent == r[0] || file.lastPathComponent.hasPrefix(r[0] + "-") {
        if !text.contains(r[1]) { print("{\"error\":\"замена не найдена: \(r[1].prefix(60))\"}") }
        text = text.replacingOccurrences(of: r[1], with: r[2])
      }
      data = text.data(using: .utf8)!
    }
    let mime = types[file.pathExtension] ?? "application/octet-stream"
    task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1",
      headerFields: ["Content-Type": mime, "Content-Length": String(data.count), "Access-Control-Allow-Origin": "*"])!)
    task.didReceive(data)
    task.didFinish()
  }
  func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {}
  func userContentController(_ c: WKUserContentController, didReceive m: WKScriptMessage) {
    guard let s = m.body as? String else { return }
    if s.contains("\"cmd\":\"hide\"") { win.orderOut(nil); return }   // как Tauri прячет окно в трей
    if s.contains("\"cmd\":\"show\"") { win.makeKeyAndOrderFront(nil); return }
    print(s); fflush(stdout)
    if s.contains("\"done\":true") { NSApp.terminate(nil) }
  }
}

let app = NSApplication.shared
app.setActivationPolicy(.regular)
let handler = Handler()
let cfg = WKWebViewConfiguration()
cfg.setURLSchemeHandler(handler, forURLScheme: "deck")
cfg.websiteDataStore = .nonPersistent()          // каждый раз как первый запуск: без снимка прошлого раза
let ucc = cfg.userContentController
ucc.add(handler, name: "bench")
func script(_ src: String, _ at: WKUserScriptInjectionTime) { ucc.addUserScript(WKUserScript(source: src, injectionTime: at, forMainFrameOnly: true)) }
let read = { (n: String) in try! String(contentsOf: bench.appendingPathComponent(n), encoding: .utf8) }
script("window.addEventListener('error', e => window.webkit.messageHandlers.bench.postMessage(JSON.stringify({ error: String(e.message) + ' ' + e.filename + ':' + e.lineno })));" +
  "window.addEventListener('unhandledrejection', e => window.webkit.messageHandlers.bench.postMessage(JSON.stringify({ error: 'rejection ' + String(e.reason && (e.reason.stack || e.reason)) })));", .atDocumentStart)
let cfgFile = ProcessInfo.processInfo.environment["BENCH_CONFIG"] ?? NSHomeDirectory() + "/Library/Application Support/local.streamdeck.host/config.json"
script("window.__CFG = " + (try! String(contentsOfFile: cfgFile, encoding: .utf8)) + ";", .atDocumentStart)
script("window.__DEMO_OPTS = { glass: '' };", .atDocumentStart)   // ненастоящая плата - в самой демо-сборке (src/demo), стекла нет
script(read("perf-init.js"), .atDocumentStart)
script(read("wk-driver.js"), .atDocumentEnd)

let win = NSWindow(contentRect: NSRect(x: 60, y: 60, width: W, height: H), styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false)
win.title = "StreamDeck — замеры (WKWebView)"
let wv = WKWebView(frame: NSRect(x: 0, y: 0, width: W, height: H), configuration: cfg)
wv.autoresizingMask = [.width, .height]
if #available(macOS 13.3, *) { wv.isInspectable = true }
win.contentView = wv
win.level = .floating
win.makeKeyAndOrderFront(nil)
win.orderFrontRegardless()
app.activate(ignoringOtherApps: true)
wv.load(URLRequest(url: URL(string: "deck://localhost/index.html")!))
DispatchQueue.main.asyncAfter(deadline: .now() + 240) { print("{\"timeout\":true}"); NSApp.terminate(nil) }
app.run()
