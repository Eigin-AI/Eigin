import EiginSDK

/// Host implementations and matching facts supplied to SDK tool selection.
struct HostToolCatalog {
    let tools: [any Tool]
    let facts: EiginSDK.Experimental.Agent.ToolCatalog

    func bind(_ selected: [UInt64], small: Bool) -> ToolRegistry {
        ToolRegistry(tools: selected.map { tools[Int($0)] }, isSmallContext: small)
    }

    func registry(small: Bool) -> ToolRegistry {
        let selected = EiginSDK.Experimental.Agent.availableTools(small: small, catalog: facts)
        return ToolRegistry(tools: selected.map { tools[$0] }, isSmallContext: small)
    }
}
