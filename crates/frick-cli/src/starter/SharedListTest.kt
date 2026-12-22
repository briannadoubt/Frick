package dev.frick.starter

import androidx.test.platform.app.InstrumentationRegistry
import dev.frick.starter.generated.ItemDto
import java.util.UUID
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.Channel
import org.junit.Test

class SharedListTest {
    @Test fun loginAndTypedSync() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val handle = "test" + UUID.randomUUID().toString().take(8)
        val password = UUID.randomUUID().toString()
        ListClient(context, "$handle.sqlite").use { store ->
            store.client.signUp(handle, handle, password)
            store.client.signOut()
            store.client.login(handle, password)
            check(store.client.currentSession != null)
            val observed = Channel<List<ItemDto>>(Channel.UNLIMITED)
            val job = launch { store.observe { observed.trySend(it) } }
            try {
                withTimeout(30000) {
                    observed.receive()
                    val item = ItemDto(UUID.randomUUID().toString(), "From Android", false)
                    store.add(item)
                    while (item !in observed.receive()) { /* wait for our record */ }
                }
            } finally { job.cancelAndJoin() }
        }
    }
}
