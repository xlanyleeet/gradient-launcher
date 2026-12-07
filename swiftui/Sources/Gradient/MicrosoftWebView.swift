import SwiftUI
import WebKit

struct MicrosoftWebView: NSViewRepresentable {
    let url: URL
    let complete: (String?, String?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(complete: complete) }

    func makeNSView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let web = WKWebView(frame: .zero, configuration: configuration)
        web.navigationDelegate = context.coordinator
        web.load(URLRequest(url: url))
        return web
    }

    func updateNSView(_ web: WKWebView, context: Context) {}

    final class Coordinator: NSObject, WKNavigationDelegate {
        let complete: (String?, String?) -> Void

        init(complete: @escaping (String?, String?) -> Void) { self.complete = complete }

        private static func isAllowedOAuthURL(_ url: URL) -> Bool {
            guard url.scheme == "https", let host = url.host?.lowercased() else { return false }
            let allowed = [
                "login.live.com", "login.microsoftonline.com", "account.live.com",
                "account.microsoft.com", "sisu.xboxlive.com", "login.microsoft.com",
                "msftauth.net", "msauth.net", "aadcdn.msftauth.net", "aadcdn.msauth.net",
                "logincdn.msauth.net", "logincdn.msftauth.net"
            ]
            return allowed.contains { host == $0 || host.hasSuffix("." + $0) }
        }

        func webView(
            _ webView: WKWebView,
            decidePolicyFor navigationAction: WKNavigationAction,
            decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
        ) {
            guard let url = navigationAction.request.url, Self.isAllowedOAuthURL(url) else {
                decisionHandler(.cancel)
                return
            }
            guard url.host?.lowercased() == "login.live.com",
                  url.path == "/oauth20_desktop.srf" else {
                decisionHandler(.allow)
                return
            }
            let queryItems = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems
            let code = queryItems?.first { $0.name == "code" }?.value
            let oauthError = code == nil
                ? (queryItems?.first { $0.name == "error_description" }?.value
                    ?? queryItems?.first { $0.name == "error" }?.value)
                : nil
            decisionHandler(.cancel)
            complete(code, oauthError)
        }
    }
}
