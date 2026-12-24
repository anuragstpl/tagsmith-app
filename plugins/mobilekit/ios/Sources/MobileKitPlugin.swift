import CoreNFC
import StoreKit
import SwiftRs
import Tauri
import UIKit
import WebKit

class BannerArgs: Decodable {
  let adUnitId: String
  let background: String?
}

class BarsArgs: Decodable {
  let dark: Bool
}

class AwakeArgs: Decodable {
  let on: Bool
}

class ShareArgs: Decodable {
  let paths: [String]
  let uris: [String]?
  let mime: String?
  let title: String?
}

class NfcModeArgs: Decodable {
  let mode: String
  let data: String?
  let lock: Bool?
  let many: Bool?
}

class UriArgs: Decodable {
  let uri: String
}

class TextArgs: Decodable {
  let text: String
}

class FileArgs: Decodable {
  let path: String
  let mime: String?
}

struct NfcState: Encodable {
  let supported: Bool
  let enabled: Bool
}

struct TagEvent: Encodable {
  let uid: String
  let tagType: String
  let tech: String
  let capacity: Int
  let writable: Bool
  let formatted: Bool
  let raw: String?
  let ok: Bool?
  let error: String?
}

struct DeviceInfo: Encodable {
  let sdk: Int
  let model: String
}

struct Layout: Encodable {
  let top: Double
  let bottom: Double
  let banner: Double
}

/// Native helpers for the app's web screens: AdMob bottom banner, safe-area layout,
/// keep-awake, the rating prompt and the share sheet.
///
/// Google's ads SDK ships as a binary xcframework, which only the app target can
/// link, so the banner itself lives in the app (`src-tauri/ios-native`, class
/// `AppBannerProvider`) and this plugin calls it through the Objective-C runtime.
class MobileKitPlugin: Plugin {
  weak var webView: WKWebView?
  var bannerHeight: Double = 0
  var bannerShown = false

  @objc public override func load(webview: WKWebView) {
    self.webView = webview
  }

  func layout() -> Layout {
    let insets = webView?.window?.safeAreaInsets ?? .zero
    return Layout(
      top: Double(insets.top),
      bottom: Double(insets.bottom),
      banner: bannerShown ? bannerHeight : 0)
  }

  func sendLayout() {
    try? trigger("layout", data: layout())
  }

  private func bannerProvider() -> AnyObject? {
    return NSClassFromString("AppBannerProvider")
  }

  @objc public func getLayout(_ invoke: Invoke) {
    DispatchQueue.main.async { invoke.resolve(self.layout()) }
  }

  @objc public func showBanner(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(BannerArgs.self)
    DispatchQueue.main.async {
      guard let webView = self.webView, let host = webView.superview else {
        invoke.reject("The app view is not ready yet")
        return
      }
      guard let provider = self.bannerProvider() else {
        invoke.reject("Ads are not set up in this build (run scripts/ios-add-admob.rb)")
        return
      }
      let options = NSMutableDictionary()
      options["adUnitId"] = args.adUnitId
      options["host"] = host
      if let vc = self.manager.viewController { options["root"] = vc }
      if let hex = args.background, let color = UIColor(hex: hex) { options["background"] = color }
      let result = provider.perform(NSSelectorFromString("show:"), with: options)
      let height = (result?.takeUnretainedValue() as? NSNumber)?.doubleValue ?? 0
      self.bannerHeight = height
      self.bannerShown = height > 0
      self.sendLayout()
      invoke.resolve(self.layout())
    }
  }

  @objc public func hideBanner(_ invoke: Invoke) {
    DispatchQueue.main.async {
      _ = self.bannerProvider()?.perform(NSSelectorFromString("hide"))
      self.bannerShown = false
      self.sendLayout()
      invoke.resolve(self.layout())
    }
  }

  /// Status bar text colour follows the view controller; dark screens want light text.
  @objc public func setSystemBars(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(BarsArgs.self)
    DispatchQueue.main.async {
      self.manager.viewController?.overrideUserInterfaceStyle = args.dark ? .dark : .light
      self.manager.viewController?.setNeedsStatusBarAppearanceUpdate()
      invoke.resolve()
    }
  }

  /// The App Store's rating prompt. Apple decides whether it appears (at most three
  /// times a year per person), so this always resolves, shown or not.
  @objc public func requestReview(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      if let scene = UIApplication.shared.connectedScenes
        .first(where: { $0.activationState == .foregroundActive }) as? UIWindowScene
      {
        if #available(iOS 16.0, *) {
          AppStore.requestReview(in: scene)
        } else {
          SKStoreReviewController.requestReview(in: scene)
        }
      }
      invoke.resolve()
    }
  }

  @objc public func keepAwake(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(AwakeArgs.self)
    DispatchQueue.main.async {
      UIApplication.shared.isIdleTimerDisabled = args.on
      invoke.resolve()
    }
  }

  @objc public func deviceInfo(_ invoke: Invoke) {
    invoke.resolve(DeviceInfo(sdk: 0, model: UIDevice.current.model))
  }

  @objc public func shareFiles(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(ShareArgs.self)
    DispatchQueue.main.async {
      let items: [Any] = args.paths.map { URL(fileURLWithPath: $0) }
      guard !items.isEmpty, let vc = self.manager.viewController else {
        invoke.reject("Nothing to share")
        return
      }
      let sheet = UIActivityViewController(activityItems: items, applicationActivities: nil)
      sheet.popoverPresentationController?.sourceView = vc.view
      sheet.popoverPresentationController?.sourceRect = CGRect(x: vc.view.bounds.midX, y: vc.view.bounds.maxY - 80, width: 1, height: 1)
      vc.present(sheet, animated: true)
      invoke.resolve()
    }
  }

  // MARK: NFC
  //
  // iPhone reads and writes NFC tags only inside a system scanning sheet, so a scan or a
  // write starts one session; the screens get the same `tag` / `written` events as on
  // Android.

  var session: NFCNDEFReaderSession?
  var nfcMode = "read"
  var writeData: Data?
  var writeLock = false

  @objc public func nfcState(_ invoke: Invoke) {
    let ok = NFCNDEFReaderSession.readingAvailable
    invoke.resolve(NfcState(supported: ok, enabled: ok))
  }

  @objc public func nfcMode(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(NfcModeArgs.self)
    nfcMode = args.mode
    writeData = args.data.flatMap { Data(base64Encoded: $0) }
    writeLock = args.lock ?? false
    invoke.resolve()
    guard NFCNDEFReaderSession.readingAvailable, args.mode != "idle", args.data != nil || args.mode == "erase" || args.mode == "scan" else { return }
    DispatchQueue.main.async {
      self.session?.invalidate()
      let s = NFCNDEFReaderSession(delegate: self, queue: nil, invalidateAfterFirstRead: false)
      s.alertMessage = self.nfcMode == "scan" ? "Hold your iPhone near the tag." : "Hold your iPhone near the tag to write it."
      self.session = s
      s.begin()
    }
  }

  @objc public func openNfcSettings(_ invoke: Invoke) {
    invoke.resolve()
  }

  @objc public func openUri(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(UriArgs.self)
    DispatchQueue.main.async {
      guard let url = URL(string: args.uri) else {
        invoke.reject("That link is not valid")
        return
      }
      UIApplication.shared.open(url) { ok in ok ? invoke.resolve() : invoke.reject("No app on this iPhone can open that") }
    }
  }

  @objc public func joinWifi(_ invoke: Invoke) {
    invoke.reject("Join from Settings › Wi-Fi on iPhone")
  }

  @objc public func copyText(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(TextArgs.self)
    DispatchQueue.main.async {
      UIPasteboard.general.string = args.text
      invoke.resolve()
    }
  }

  @objc public func openFile(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(FileArgs.self)
    try shareFilesAt([args.path], invoke)
  }

  func shareFilesAt(_ paths: [String], _ invoke: Invoke) throws {
    DispatchQueue.main.async {
      guard let vc = self.manager.viewController else {
        invoke.reject("The app view is not ready yet")
        return
      }
      let sheet = UIActivityViewController(activityItems: paths.map { URL(fileURLWithPath: $0) }, applicationActivities: nil)
      sheet.popoverPresentationController?.sourceView = vc.view
      vc.present(sheet, animated: true)
      invoke.resolve()
    }
  }

  /// NDEF message bytes, built from the records iOS hands over.
  static func bytes(_ m: NFCNDEFMessage) -> Data {
    var out = Data()
    let n = m.records.count
    for (i, r) in m.records.enumerated() {
      let short = r.payload.count < 256
      var h = UInt8(r.typeNameFormat.rawValue & 0x07)
      if i == 0 { h |= 0x80 }
      if i == n - 1 { h |= 0x40 }
      if short { h |= 0x10 }
      if !r.identifier.isEmpty { h |= 0x08 }
      out.append(h)
      out.append(UInt8(r.type.count))
      if short {
        out.append(UInt8(r.payload.count))
      } else {
        var len = UInt32(r.payload.count).bigEndian
        out.append(Data(bytes: &len, count: 4))
      }
      if !r.identifier.isEmpty { out.append(UInt8(r.identifier.count)) }
      out.append(r.type)
      out.append(r.identifier)
      out.append(r.payload)
    }
    return out
  }

  @objc public func openSettings(_ invoke: Invoke) {
    DispatchQueue.main.async {
      if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
      invoke.resolve()
    }
  }
}

extension MobileKitPlugin: NFCNDEFReaderSessionDelegate {
  func readerSession(_ session: NFCNDEFReaderSession, didInvalidateWithError error: Error) {
    self.session = nil
  }

  func readerSession(_ session: NFCNDEFReaderSession, didDetectNDEFs messages: [NFCNDEFMessage]) {}

  func readerSession(_ session: NFCNDEFReaderSession, didDetect tags: [NFCNDEFTag]) {
    guard let tag = tags.first else { return }
    session.connect(to: tag) { error in
      if error != nil {
        session.restartPolling()
        return
      }
      tag.queryNDEFStatus { status, capacity, _ in
        let writable = status == .readWrite
        if self.nfcMode == "write" || self.nfcMode == "erase" {
          let data = self.nfcMode == "erase" ? Data([0xD0, 0, 0]) : (self.writeData ?? Data())
          guard let msg = NFCNDEFMessage(data: data) else {
            session.invalidate(errorMessage: "Nothing to write")
            return
          }
          if status != .readWrite {
            let ev = TagEvent(uid: "", tagType: "NFC tag", tech: "", capacity: capacity, writable: false, formatted: status != .notSupported, raw: nil, ok: false, error: "This tag is locked (read-only)")
            try? self.trigger("written", data: ev)
            session.invalidate(errorMessage: "This tag is locked.")
            return
          }
          tag.writeNDEF(msg) { err in
            if err == nil && self.writeLock {
              tag.writeLock { _ in }
            }
            let ev = TagEvent(uid: "", tagType: "NFC tag", tech: "", capacity: capacity, writable: true, formatted: true, raw: nil, ok: err == nil, error: err?.localizedDescription)
            try? self.trigger("written", data: ev)
            self.nfcMode = "read"
            if err == nil { session.alertMessage = "Written." }
            session.invalidate()
          }
          return
        }
        tag.readNDEF { msg, _ in
          let raw = msg.map { MobileKitPlugin.bytes($0).base64EncodedString() } ?? ""
          let ev = TagEvent(uid: "", tagType: "NFC tag", tech: "NDEF", capacity: capacity, writable: writable, formatted: status != .notSupported, raw: raw, ok: nil, error: nil)
          try? self.trigger("tag", data: ev)
          session.alertMessage = "Tag read."
          session.invalidate()
        }
      }
    }
  }
}

extension UIColor {
  convenience init?(hex: String) {
    var s = hex.trimmingCharacters(in: .whitespaces)
    if s.hasPrefix("#") { s.removeFirst() }
    guard s.count == 6, let v = UInt32(s, radix: 16) else { return nil }
    self.init(
      red: CGFloat((v >> 16) & 0xFF) / 255,
      green: CGFloat((v >> 8) & 0xFF) / 255,
      blue: CGFloat(v & 0xFF) / 255,
      alpha: 1)
  }
}

@_cdecl("init_plugin_mobilekit")
func initPlugin() -> Plugin {
  return MobileKitPlugin()
}
