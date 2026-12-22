import dev.frick.client.FrickClient

suspend fun resumeAppends(client: FrickClient) {
    client.flushPendingAppends()
}
