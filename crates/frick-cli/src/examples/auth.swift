import FrickSwift

func login(client: FrickClient, identity: String, password: String) async throws -> FrickSession {
    try await client.login(identity: identity, password: password)
}
