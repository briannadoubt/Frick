package dev.frick.demo

import dev.frick.client.FrickClient
import dev.frick.client.FrickStorage
import dev.frick.client.FrickStreamEvent
import dev.frick.client.FrickTransport
import dev.frick.client.parseStreamEvents
import java.time.Instant
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

internal data class UserDto(val id: String, val displayName: String)
internal data class ConversationDto(val id: String, val kind: String, val title: String?)
internal data class RoomMemberDto(val id: String, val conversationId: String, val userId: String, val role: String)
internal data class CreatedConversation(val conversation: ConversationDto, val members: List<RoomMemberDto>)

internal fun FrickStreamEvent.isVisibleChatMessage(): Boolean =
    event == "MessageSent" && !payload["body"].isNullOrBlank()

// Chat records belong to the demo app, not the schema-independent SDK.
internal class DemoChatClient(
    private val sdk: FrickClient,
    private val transport: FrickTransport,
    private val storage: FrickStorage,
) {
    suspend fun fetchUsers(): List<UserDto> = objects("User").map {
        UserDto(it.string("id"), it.string("displayName"))
    }

    suspend fun fetchConversations(): List<ConversationDto> = objects("Conversation").map(::conversation)
    suspend fun fetchRoomMembers(): List<RoomMemberDto> = objects("RoomMember").map(::member)

    suspend fun createConversation(title: String?, kind: String, participantUserIds: List<String>): CreatedConversation {
        // Same app-owned route used by the web demo.
        val response = transport.post("/conversations", buildJsonObject {
            if (title != null) put("title", title)
            put("kind", kind)
            put("participantUserIds", JsonArray(participantUserIds.map(::JsonPrimitive)))
        }.toString()).objectBody()
        return CreatedConversation(
            conversation(response.getValue("conversation").jsonObject),
            response.getValue("members").jsonArray.map { member(it.jsonObject) },
        )
    }

    suspend fun sendMessage(conversationId: String, body: String) {
        val session = checkNotNull(storage.loadSession()) { "Sign in to send messages." }
        sdk.append("MessageStream", conversationId, "MessageSent", mapOf(
            "messageId" to "message-${UUID.randomUUID()}",
            "senderId" to session.userId,
            "body" to body,
            "createdAt" to Instant.now().toString(),
        ))
    }

    suspend fun fetchMessages(conversationId: String): List<FrickStreamEvent> = withContext(Dispatchers.IO) {
        sdk.verifyCacheCompatibility()
        try {
            sdk.flushPendingAppends()
            val cached = storage.loadStreamEvents("MessageStream", conversationId)
            val after = cached.maxOfOrNull { it.sequence } ?: 0
            val page = parseStreamEvents(transport.get("/streams/MessageStream/$conversationId?after=$after"))
            page.forEach(storage::saveStreamEvent)
            (cached + page).distinctBy { it.eventId }.sortedBy { it.sequence }
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            storage.loadStreamEvents("MessageStream", conversationId).ifEmpty { throw error }
        }
    }

    // The socket handles live events. Keep a snapshot refresh for HTTP-only servers.
    fun streamMessages(conversationId: String) = flow {
        while (true) {
            emit(fetchMessages(conversationId))
            delay(5_000)
        }
    }

    private suspend fun objects(type: String): List<JsonObject> =
        transport.get("/objects?type=$type").objectBody().getValue("data").jsonArray.map { it.jsonObject }

    private fun conversation(value: JsonObject) = ConversationDto(
        value.string("id"), value.string("kind"), value["title"]?.jsonPrimitive?.contentOrNull,
    )

    private fun member(value: JsonObject) = RoomMemberDto(
        value.string("id"), value.string("conversationId"), value.string("userId"), value.string("role"),
    )

    private fun String.objectBody() = Json.parseToJsonElement(this).jsonObject
    private fun JsonObject.string(key: String) = getValue(key).jsonPrimitive.content
}
