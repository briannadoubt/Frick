import SwiftUI
import FrickSwift

@main
struct SharedList: App {
    var body: some Scene { WindowGroup { ListScreen() } }
}

@MainActor
struct ListScreen: View {
    private static let client = FrickClient(
        baseURL: URL(string: "http://127.0.0.1:__PORT__")!,
        replicaId: UUID().uuidString,
        allowInsecureLocalTransport: true,
        schemaHash: FrickSchema.schemaHash,
        schemaId: FrickSchema.schemaId,
        schemaRevision: FrickSchema.schemaRevision,
        syncDescriptor: .init(
            objectNames: FrickSchemaDescriptor.objectNames,
            objectFields: FrickSchemaDescriptor.objectFields,
            streamNames: FrickSchemaDescriptor.streamNames,
            eventNames: FrickSchemaDescriptor.eventNames,
            eventFields: FrickSchemaDescriptor.eventFields
        )
    )
    @State private var signedIn = client.currentSession != nil
    @State private var handle = ""
    @State private var password = ""
    @State private var title = ""
    @State private var items: [ItemDTO] = []
    @State private var status = ""
    @State private var busy = false

    var body: some View {
        NavigationStack {
            List {
                if signedIn {
                    Section {
                        HStack {
                            TextField("New item", text: $title)
                            Button("Add") { Task { await add() } }
                                .disabled(busy || title.trimmingCharacters(in: .whitespaces).isEmpty)
                        }
                    }
                    ForEach(items) { item in
                        Label(item.title, systemImage: item.done ? "checkmark.circle.fill" : "circle")
                    }
                    Button("Sign out") {
                        Task {
                            await Self.client.logout()
                            items = []
                            status = ""
                            signedIn = false
                        }
                    }
                } else {
                    Section("Sign in") {
                        TextField("Handle", text: $handle)
                            .textInputAutocapitalization(.never).autocorrectionDisabled()
                        SecureField("Password", text: $password)
                        Button("Sign in") { Task { await login() } }
                            .disabled(busy || handle.isEmpty || password.isEmpty)
                    }
                }
                if !status.isEmpty { Text(status).foregroundStyle(.secondary) }
            }
            .navigationTitle("Shared list")
            .task(id: signedIn) {
                if signedIn { await observe() }
            }
        }
    }

    private func login() async {
        busy = true
        defer { busy = false; password = "" }
        do {
            _ = try await Self.client.login(identity: handle, password: password)
            signedIn = true
        } catch { status = "Check your account details and connection." }
    }

    private func add() async {
        busy = true
        defer { busy = false }
        let item = ItemDTO(id: UUID().uuidString, title: title, done: false)
        do {
            _ = try await Self.client.writeObject(type: ItemDTO.frickType, id: item.id, value: item)
            title = ""
        } catch { status = "Could not save the item." }
    }

    private func observe() async {
        do {
            let socket = try Self.client.connectSync()
            defer { Task { await socket.close() } }
            let events = await socket.events
            for try await event in events {
                try Task.checkCancellation()
                switch event {
                case .status(let state):
                    status = state.state == .connected ? "Connected" : "Connecting…"
                    if state.state == .connected {
                        try await socket.subscribeObject(type: ItemDTO.frickType)
                    }
                case .objectsSnapshot, .objectsDelta:
                    let latest: [ItemDTO] = try await Self.client.fetchObjects(type: ItemDTO.frickType)
                    try Task.checkCancellation()
                    items = latest
                default: break
                }
            }
        } catch {
            if !Task.isCancelled { status = "Sync unavailable. Check the server and sign in again." }
        }
    }
}
