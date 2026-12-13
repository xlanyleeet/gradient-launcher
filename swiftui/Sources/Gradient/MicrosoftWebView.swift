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

    static func dismantleNSView(_ web: WKWebView, coordinator: Coordinator) {
        web.stopLoading()
        web.navigationDelegate = nil
        web.configuration.websiteDataStore.removeData(
            ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(),
            modifiedSince: .distantPast
        ) {}
    }

    final class Coordinator: NSObject, WKNavigationDelegate {
        let complete: (String?, String?) -> Void
        private var didComplete = false

        init(complete: @escaping (String?, String?) -> Void) { self.complete = complete }

        private func finish(_ code: String?, _ oauthError: String?) {
            guard !didComplete else { return }
            didComplete = true
            complete(code, oauthError)
        }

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
            guard navigationAction.targetFrame?.isMainFrame == true,
                  let url = navigationAction.request.url,
                  Self.isAllowedOAuthURL(url) else {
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
            finish(code, oauthError)
        }

        func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
            guard (error as NSError).code != NSURLErrorCancelled else { return }
            finish(nil, error.localizedDescription)
        }

        func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
            guard (error as NSError).code != NSURLErrorCancelled else { return }
            finish(nil, error.localizedDescription)
        }

        func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
            finish(nil, tr("Процес вебперегляду завершився. Спробуйте увійти ще раз."))
        }
    }
}
