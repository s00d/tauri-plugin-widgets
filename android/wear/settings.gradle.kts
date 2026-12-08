// The watch library as its own build in this repo (`../gradlew -p wear`): Tiles 1.6 and
// ProtoLayout 1.4 are built with Kotlin 2.1 metadata, which Kotlin 1.9 (the plugin build's
// floor) cannot read. In an app this file is not used: the app's build includes `wear/` as
// `:tauri-widgets-wear` and supplies the plugin versions (Kotlin 2.1+ required with --wear).
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
    plugins {
        id("com.android.library") version "8.7.3"
        id("com.android.application") version "8.7.3"
        id("org.jetbrains.kotlin.android") version "2.1.20"
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "tauri-widgets-wear"

// The Wear OS e2e watch host (scripts/sh/wear-e2e.sh passes -PwearE2e); never in a normal build.
if (startParameter.projectProperties.containsKey("wearE2e")) {
    include(":e2e-watch")
    project(":e2e-watch").projectDir = file("../../tests/wear-e2e/watch")
    include(":e2e-face")
    project(":e2e-face").projectDir = file("../../tests/wear-e2e/face")
}
