import FrickSwift

func resumeAppends(client: FrickClient) async throws {
    try await client.flushPendingAppends()
}
