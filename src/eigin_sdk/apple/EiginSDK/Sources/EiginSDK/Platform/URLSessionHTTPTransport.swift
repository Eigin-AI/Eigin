import EiginSDKBindings
import Foundation

/// Uses the supplied session’s timeout, trust and proxy settings with same-origin redirects.
final class URLSessionHTTPTransport: HttpTransport, @unchecked Sendable {
    private static let uncachedSession: URLSession = {
        let configuration = URLSessionConfiguration.default
        configuration.urlCache = nil
        return URLSession(configuration: configuration)
    }()

    private let session: URLSession
    private let lock = NSLock()
    private var exchanges: [UInt64: URLSessionExchange] = [:]

    private let timeout: TimeInterval?

    init(session: URLSession, timeout: TimeInterval? = nil) {
        self.timeout = timeout
        self.session = session === URLSession.shared ? Self.uncachedSession : session
    }

    func startRequest(id: UInt64, request: HttpRequest, completion: HttpResponseHeadCallback) {
        startRequest(id: id, request: request, completion: completion, pinned: false, additionalHeaders: nil)
    }

    typealias AdditionalHeaders = @Sendable () async throws(HttpTransportError) -> [String: String]

    func startRequest(id: UInt64, request: HttpRequest, completion: HttpResponseHeadCallback,
                      pinned: Bool, additionalHeaders: AdditionalHeaders?)
    {
        guard let url = URL(string: request.url) else {
            completion.fail(reason: "Invalid HTTP URL")
            return
        }
        var native = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
        if let timeout { native.timeoutInterval = timeout }
        native.httpMethod = request.method
        native.httpBody = request.body.isEmpty ? nil : request.body
        for (key, value) in request.headers {
            native.setValue(value, forHTTPHeaderField: key)
        }
        // Injected sessions can persist streaming responses despite the task delegate's cache veto.
        native.setValue("no-store", forHTTPHeaderField: "Cache-Control")
        let exchange = URLSessionExchange(session: session, request: native, head: completion, pinned: pinned)
        lock.withLock { exchanges[id] = exchange }
        exchange.start(additionalHeaders: additionalHeaders)
    }

    func read(id: UInt64, completion: HttpBodyChunkCallback) {
        guard let exchange = lock.withLock({ exchanges[id] }) else {
            completion.fail(reason: "HTTP response closed")
            return
        }
        exchange.read(completion)
    }

    func close(id: UInt64) {
        let exchange = lock.withLock { exchanges.removeValue(forKey: id) }
        exchange?.close()
    }
}

/// One bounded response buffer; task delegates preserve injected session configuration.
private final class URLSessionExchange: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    private let session: URLSession
    private let request: URLRequest
    private let head: HttpResponseHeadCallback
    private let lock = NSLock()
    private let pinned: Bool
    private var preparation: Task<Void, Never>?
    private var task: URLSessionDataTask?
    private var pending: HttpBodyChunkCallback?
    private var buffer = Data()
    private var finished = false
    private var closed = false
    private var suspended = false
    private var failure: String?
    private var networkError: NSError?

    init(session: URLSession, request: URLRequest, head: HttpResponseHeadCallback, pinned: Bool) {
        self.pinned = pinned
        self.session = session
        self.request = request
        self.head = head
    }

    func start(additionalHeaders: URLSessionHTTPTransport.AdditionalHeaders?) {
        guard let additionalHeaders else { send(request); return }
        lock.withLock {
            guard !closed else { return }
            preparation = Task { [weak self] in
                do throws(HttpTransportError) {
                    let headers = try await additionalHeaders()
                    guard let self, !Task.isCancelled else { return }
                    var prepared = request
                    for (key, value) in headers {
                        prepared.setValue(value, forHTTPHeaderField: key)
                    }
                    send(prepared)
                } catch {
                    guard !Task.isCancelled else { return }
                    self?.head.failWithError(error: error)
                }
            }
        }
    }

    private func send(_ request: URLRequest) {
        lock.withLock {
            guard !closed else { return }
            let task = session.dataTask(with: request)
            task.delegate = self
            self.task = task
            task.resume()
        }
    }

    func read(_ completion: HttpBodyChunkCallback) {
        var bytes: Data?
        var error: String?
        var nativeError: NSError?
        var eof = false
        lock.withLock {
            if closed { error = "HTTP response closed"; return }
            if pending != nil { error = "HTTP read already pending"; return }
            if !buffer.isEmpty {
                let count = min(buffer.count, 64 * 1024)
                bytes = Data(buffer.prefix(count))
                buffer.removeFirst(count)
                if suspended, buffer.count < 64 * 1024 { suspended = false; task?.resume() }
            } else if let failure { error = failure; nativeError = networkError }
            else if finished { eof = true }
            else { pending = completion }
        }
        if let nativeError { completion.failWithCode(reason: nativeError.localizedDescription, domain: nativeError.domain, code: Int64(nativeError.code)) }
        else if let error { completion.fail(reason: error) }
        else if let bytes { completion.succeed(bytes: bytes) }
        else if eof { completion.succeed(bytes: nil) }
    }

    func close() {
        let resources = lock.withLock { () -> (URLSessionDataTask?, HttpBodyChunkCallback?) in
            guard !closed else { return (nil, nil) }
            closed = true
            let result = (task, pending)
            task = nil
            pending = nil
            buffer = Data()
            return result
        }
        let pendingPreparation = lock.withLock { preparation }
        pendingPreparation?.cancel()
        resources.0?.cancel()
        resources.1?.fail(reason: "HTTP response closed")
        head.fail(reason: "HTTP response closed")
    }

    func urlSession(
        _: URLSession, dataTask _: URLSessionDataTask, didReceive response: URLResponse,
        completionHandler: @escaping @Sendable (URLSession.ResponseDisposition) -> Void
    ) {
        guard let http = response as? HTTPURLResponse else {
            head.fail(reason: "Non-HTTP response")
            completionHandler(.cancel)
            return
        }
        if lock.withLock({ closed }) { completionHandler(.cancel); return }
        var headers: [String: String] = [:]
        for (key, value) in http.allHeaderFields {
            headers[String(describing: key).lowercased()] = String(describing: value)
        }
        head.succeed(head: HttpResponseHead(status: UInt16(http.statusCode), headers: headers))
        completionHandler(.allow)
    }

    func urlSession(
        _: URLSession, task _: URLSessionTask, willPerformHTTPRedirection _: HTTPURLResponse,
        newRequest: URLRequest, completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        guard !pinned, let original = request.url, let redirected = newRequest.url else { completionHandler(nil); return }
        func origin(_ url: URL) -> String {
            "\(url.scheme?.lowercased() ?? "")://\(url.host?.lowercased() ?? ""):\(url.port ?? (url.scheme?.lowercased() == "https" ? 443 : 80))"
        }
        guard origin(original) == origin(redirected) else { completionHandler(nil); return }
        var redirect = newRequest
        redirect.cachePolicy = request.cachePolicy
        redirect.setValue("no-store", forHTTPHeaderField: "Cache-Control")
        completionHandler(redirect)
    }

    /// Injected sessions can have a disk cache. Reloading alone only bypasses reads.
    func urlSession(
        _: URLSession, dataTask _: URLSessionDataTask, willCacheResponse _: CachedURLResponse,
        completionHandler: @escaping @Sendable (CachedURLResponse?) -> Void
    ) {
        completionHandler(nil)
    }

    func urlSession(_: URLSession, dataTask _: URLSessionDataTask, didReceive data: Data) {
        var delivery: (HttpBodyChunkCallback, Data)?
        var abort: URLSessionDataTask?
        lock.withLock {
            guard !closed else { return }
            if buffer.count + data.count > 1024 * 1024 {
                failure = "HTTP buffer exceeds 1 MiB"
                abort = task
                return
            }
            buffer.append(data)
            if let pending {
                let count = min(buffer.count, 64 * 1024)
                delivery = (pending, Data(buffer.prefix(count)))
                buffer.removeFirst(count)
                self.pending = nil
            }
            if buffer.count >= 64 * 1024, !suspended { suspended = true; task?.suspend() }
        }
        abort?.cancel()
        if let (completion, bytes) = delivery { completion.succeed(bytes: bytes) }
    }

    func urlSession(_: URLSession, task _: URLSessionTask, didCompleteWithError error: (any Error)?) {
        let result = lock.withLock { () -> (HttpBodyChunkCallback?, String?, NSError?) in
            guard !closed else { return (nil, nil, nil) }
            finished = true
            if failure == nil, let error { failure = error.localizedDescription; networkError = error as NSError }
            let result = (pending, failure, networkError)
            pending = nil
            return result
        }
        if let error = result.2 {
            head.failWithCode(reason: error.localizedDescription, domain: error.domain, code: Int64(error.code))
            result.0?.failWithCode(reason: error.localizedDescription, domain: error.domain, code: Int64(error.code))
        } else if let failure = result.1 { head.fail(reason: failure); result.0?.fail(reason: failure) }
        else { result.0?.succeed(bytes: nil) }
    }
}
