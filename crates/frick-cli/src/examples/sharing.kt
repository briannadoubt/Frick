import dev.frick.client.FrickClient

suspend fun redeem(client: FrickClient, token: String) =
    client.acceptInvitation(token = token)
