import dev.frick.client.FrickClient

suspend fun login(client: FrickClient, identity: String, password: String) =
    client.login(identity = identity, password = password)
