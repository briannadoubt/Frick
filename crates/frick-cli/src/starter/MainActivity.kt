package dev.frick.starter

import android.app.Activity
import android.content.Context
import android.os.Bundle
import android.text.InputType
import android.widget.*
import dev.frick.client.FrickClient
import dev.frick.client.FrickInboundEvent
import dev.frick.client.FrickSchemaDescriptor
import dev.frick.client.FrickSyncSocket
import dev.frick.client.FrickSyncStatus
import dev.frick.client.SQLiteFrickStorage
import dev.frick.starter.generated.*
import java.util.UUID
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first

const val endpoint = "http://127.0.0.1:__PORT__"

class ListClient(context: Context, name: String = "app.sqlite") : AutoCloseable {
    private val storage = SQLiteFrickStorage(context, name)
    val client = FrickClient(
        baseUrl = endpoint, replicaId = UUID.randomUUID().toString(), storage = storage,
        descriptor = FrickSchemaDescriptor(
            schemaId = FRICK_SCHEMA_ID, schemaRevision = FRICK_SCHEMA_REVISION,
            schemaHash = FRICK_SCHEMA_HASH, objectNames = FRICK_OBJECT_NAMES,
            objectFields = FRICK_OBJECT_FIELDS, streamNames = FRICK_STREAM_NAMES,
            eventNames = FRICK_EVENT_NAMES, eventFields = FRICK_EVENT_FIELDS
        )
    )
    private var socket: FrickSyncSocket? = null
    suspend fun observe(onItems: (List<ItemDto>) -> Unit): Unit = coroutineScope {
        val sync = client.connectSync(endpoint)
        socket = sync
        val items = linkedMapOf<String, ItemDto>()
        launch(start = CoroutineStart.UNDISPATCHED) {
            sync.events.collect { event ->
                if (event is FrickInboundEvent.Delta) {
                    for (record in event.objects) {
                        if (record["type"] != "Item") continue
                        val data = record["value"] as? Map<*, *> ?: continue
                        val id = record["id"] as? String ?: continue
                        items[id] = ItemDto(id, data["title"] as? String ?: continue, data["done"] as? Boolean ?: continue)
                    }
                    for (removed in event.removed) if (removed.type == "Item") items.remove(removed.id)
                    onItems(items.values.toList())
                }
            }
        }
        sync.connect()
        withTimeout(15000) {
            sync.status.first { it is FrickSyncStatus.Ready }
            sync.subscribeObjectRegistered("Item")
        }
    }
    suspend fun add(item: ItemDto) {
        checkNotNull(socket).upsertObject("Item", item.id,
            mapOf("id" to item.id, "title" to item.title, "done" to item.done))
    }
    override fun close() { socket?.close(); storage.close() }
}

class MainActivity : Activity() {
    private val scope = MainScope()
    private lateinit var store: ListClient
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        store = ListClient(this)
        val form = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(56, 160, 56, 100)
        }
        setContentView(ScrollView(this).apply { addView(form) })
        fun label(value: String) = TextView(this).apply { text = value; textSize = 18f; form.addView(this) }
        fun input(value: String) = EditText(this).apply { hint = value; isSingleLine = true; form.addView(this) }
        fun button(value: String) = Button(this).apply { text = value; form.addView(this) }
        label("Shared list").textSize = 34f
        val message = label("")
        fun showList() {
            message.text = "Connecting…"
            val title = input("New item")
            val add = button("Add").apply { isEnabled = false }
            val rows = label("")
            button("Sign out").setOnClickListener { store.client.signOut(); recreate() }
            scope.launch {
                try {
                    store.observe { items ->
                        message.text = "Connected"
                        add.isEnabled = true
                        rows.text = items.joinToString("\n") { (if (it.done) "✓ " else "○ ") + it.title }
                    }
                } catch (e: Exception) { message.text = "Check the connection and reopen the app." }
            }
            add.setOnClickListener {
                val value = title.text.toString().trim()
                if (value.isNotEmpty()) scope.launch {
                    try {
                        store.add(ItemDto(UUID.randomUUID().toString(), value, false))
                        title.text.clear()
                    } catch (e: Exception) { message.text = "Could not save the item." }
                }
            }
        }
        if (store.client.currentSession != null) { showList(); return }
        val handle = input("Handle")
        val password = input("Password").apply {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        }
        val login = button("Sign in")
        login.setOnClickListener {
            login.isEnabled = false
            scope.launch {
                try {
                    store.client.login(handle.text.toString(), password.text.toString())
                    password.text.clear()
                    listOf(handle, password, login).forEach { form.removeView(it) }
                    showList()
                } catch (e: Exception) {
                    message.text = "Check the account and server."
                    login.isEnabled = true
                }
            }
        }
    }
    override fun onDestroy() {
        scope.cancel()
        store.close()
        super.onDestroy()
    }
}
