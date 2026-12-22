pluginManagement {
    repositories { google(); mavenCentral(); gradlePluginPortal() }
}
dependencyResolutionManagement {
    repositories {
        exclusiveContent {
            forRepository {
                maven {
                    metadataSources { gradleMetadata() }
                    val local = providers.gradleProperty("frickTestRepository").orNull
                    if (local != null) {
                        url = file(local).toURI()
                    } else {
                        url = uri("https://maven.pkg.github.com/briannadoubt/Frick")
                        credentials {
                            username = System.getenv("GITHUB_ACTOR")
                            password = System.getenv("GITHUB_TOKEN")
                        }
                    }
                }
            }
            filter { includeGroup("dev.frick") }
        }
        google()
        mavenCentral()
    }
}
rootProject.name = "SharedList"
