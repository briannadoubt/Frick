pluginManagement {
    repositories { google(); mavenCentral(); gradlePluginPortal() }
}
dependencyResolutionManagement {
    repositories { google(); mavenCentral() }
}
rootProject.name = "SharedList"
include(":frick")
project(":frick").projectDir = file("../.frick/sdk/apps/android/frick")
