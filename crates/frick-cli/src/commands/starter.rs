//! Validate selections before writing any files.
use crate::{argv::ParsedArgs, errors::CliError};
use serde_json::{Value, json};

pub(super) fn settings(
    args: &ParsedArgs,
    name: &str,
    port: u32,
    typescript: bool,
) -> Result<Value, CliError> {
    let storage = args.flag_str("storage").unwrap_or("sqlite");
    if !matches!(storage, "sqlite" | "postgres") {
        return Err(CliError::usage("Expected --storage sqlite or postgres"));
    }
    let auth = args.flag_str("auth").unwrap_or("password");
    if !matches!(auth, "demo" | "password") {
        return Err(CliError::usage("Expected --auth password or demo"));
    }
    let raw = args
        .flag_str("clients")
        .unwrap_or(if typescript { "typescript" } else { "none" });
    let mut clients = Vec::new();
    if raw != "none" {
        for client in raw.split(',') {
            if !matches!(client, "typescript" | "react" | "swiftui" | "android")
                || clients.contains(&client)
            {
                return Err(CliError::usage(
                    "Choose distinct clients from typescript, react, swiftui, android or use none alone",
                ));
            }
            clients.push(client);
        }
    }
    if (!typescript && (clients.contains(&"react") || clients.contains(&"typescript")))
        || (clients.contains(&"react") && clients.contains(&"typescript"))
    {
        return Err(CliError::usage(
            "React includes TypeScript. Choose one web client and omit --no-typescript.",
        ));
    }
    let features: Vec<_> = args
        .flag_str("features")
        .unwrap_or("items")
        .split(',')
        .collect();
    if !matches!(
        features.as_slice(),
        ["items"] | ["items", "mcp"] | ["mcp", "items"]
    ) {
        return Err(CliError::usage("Expected --features items or items,mcp"));
    }
    let mcp = features.contains(&"mcp") || args.flag_present("mcp");
    if (mcp || clients.contains(&"swiftui") || clients.contains(&"android")) && port == 0 {
        return Err(CliError::usage(
            "MCP and native clients require a fixed port",
        ));
    }
    let mut selected = vec!["items"];
    if mcp {
        selected.push("mcp");
    }
    Ok(
        json!({"formatVersion":1,"schemaId":name,"storage":storage,"auth":auth,"features":selected,"port":port,
        "clients":clients,"frameworkVersion":env!("CARGO_PKG_VERSION")}),
    )
}

pub(super) fn selected(settings: &Value, name: &str) -> bool {
    settings["clients"]
        .as_array()
        .is_some_and(|list| list.iter().any(|v| v == name))
}

pub(super) fn files(settings: &Value) -> Vec<(&'static str, String)> {
    let mut required = vec!["FRICK_ALLOWED_ORIGINS", "FRICK_ADMIN_TOKEN"];
    if settings["storage"] == "postgres" {
        required.push("FRICK_DATABASE_URL");
    }
    let deployment = json!({"formatVersion":1,"schema":"schema.json","readiness":"/ready",
        "environment":{"FRICK_ENV":"production","FRICK_DB_DRIVER":settings["storage"],"FRICK_DEMO_AUTH_ENABLED":"false"},
        "requiredInputs":required,"frameworkVersion":env!("CARGO_PKG_VERSION")});
    let mut files = vec![
        (".frick/starter.json", format!("{settings}\n")),
        (".frick/deploy.json", format!("{deployment}\n")),
        (
            ".frick/local.py",
            include_str!("../starter/local.py").into(),
        ),
    ];
    if selected(settings, "react") {
        files.extend([
            (
                "web/index.html",
                include_str!("../starter/index.html").into(),
            ),
            (
                "web/shared.tsx",
                include_str!("../starter/shared.tsx").into(),
            ),
            ("web/main.tsx", include_str!("../starter/main.tsx").into()),
            ("web/style.css", include_str!("../starter/style.css").into()),
            (
                "vite.config.mjs",
                include_str!("../starter/vite.config.mjs").into(),
            ),
            (
                "tests/browser.mjs",
                include_str!("../starter/browser.mjs").into(),
            ),
        ]);
    }
    if selected(settings, "swiftui") {
        let name = crate::init_templates::crate_name_from(
            settings["schemaId"].as_str().unwrap_or_default(),
        );
        files.extend([
            ("ios/project.yml",include_str!("../starter/ios.yml").replace("__APP__",&name)),
            ("ios/Sources/SharedList.swift",include_str!("../starter/SharedList.swift").replace("__PORT__",&settings["port"].to_string())),
            ("ios/UITests/SharedListTests.swift",include_str!("../starter/SharedListTests.swift").replace("__PORT__",&settings["port"].to_string())),
            ("ios/README.md",format!("Run these commands at the app root for a simulator build.\n\n```sh\ncargo run\ngit clone --depth 1 --branch {} https://github.com/briannadoubt/Frick.git .frick/sdk\nxcodegen generate --spec ios/project.yml\nopen ios/SharedList.xcodeproj\n```\n\nRun `python3 .frick/local.py` and use one of the local accounts. The simulator uses the configured loopback port. Use an authenticated HTTPS endpoint for device builds.\n",env!("CARGO_PKG_VERSION"))),
        ]);
    }
    if selected(settings, "android") {
        files.extend(android_files(settings));
    }
    files
}

fn android_files(settings: &Value) -> Vec<(&'static str, String)> {
    let port = &settings["port"];
    let name =
        crate::init_templates::crate_name_from(settings["schemaId"].as_str().unwrap_or_default())
            .replace('-', "_");
    vec![
        (
            "android/settings.gradle.kts",
            include_str!("../starter/settings.gradle.kts").into(),
        ),
        (
            "android/gradle.properties",
            "android.useAndroidX=true\norg.gradle.jvmargs=-Xmx2048m\n".into(),
        ),
        (
            "android/build.gradle.kts",
            include_str!("../starter/build.gradle.kts").replace("__APP__", &format!("app_{name}")),
        ),
        (
            "android/src/main/AndroidManifest.xml",
            include_str!("../starter/AndroidManifest.xml").into(),
        ),
        (
            "android/src/main/res/xml/network_security_config.xml",
            include_str!("../starter/network_security_config.xml").into(),
        ),
        (
            "android/src/main/kotlin/MainActivity.kt",
            include_str!("../starter/MainActivity.kt")
                .replace("__PORT__", &settings["port"].to_string()),
        ),
        (
            "android/src/androidTest/kotlin/SharedListTest.kt",
            include_str!("../starter/SharedListTest.kt").into(),
        ),
        (
            "android/README.md",
            format!(
                "Run at the app root with JDK 17, Android SDK 37 and an emulator. Skip the clone if the matching SDK is already present.\n\n```sh\ncargo run\ngit clone --depth 1 --branch {} https://github.com/briannadoubt/Frick.git .frick/sdk\n.frick/sdk/apps/android/gradlew -p android assembleDebug\n```\n\nStart `python3 .frick/local.py`, then use `adb reverse tcp:{port} tcp:{port}` on the test emulator before running `.frick/sdk/apps/android/gradlew -p android :connectedDebugAndroidTest`. Only loopback allows cleartext development traffic.\n",
                env!("CARGO_PKG_VERSION")
            ),
        ),
    ]
}
