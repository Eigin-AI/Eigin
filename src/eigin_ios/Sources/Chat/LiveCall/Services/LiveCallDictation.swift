/// Speech recognition controls used while the call owns the audio session.
protocol LiveCallDictation: AnyObject, DictationService {
    var keepSessionActive: Bool { get set }
    var isRecovering: Bool { get }
    func recover()
}

extension DefaultDictationService: LiveCallDictation {}
