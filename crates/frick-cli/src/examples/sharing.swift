import FrickSwift

func redeem(client: FrickClient, token: String) async throws -> FrickGrant {
    try await client.acceptInvitation(token: token)
}
