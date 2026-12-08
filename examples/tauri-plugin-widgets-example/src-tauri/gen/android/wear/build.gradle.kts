// The Wear OS watch app of tauri-plugin-widgets (ADR 0014), written once by
// `tauri-widgets init-android --wear`; yours to edit. The tile, complication, watch app screen
// and the store mirror come from the plugin's `:tauri-widgets-wear` library.
//
// It shares the phone app's applicationId and must be signed with the same key: the Data Layer
// only connects apps with the same package name and signature. Release signing: copy the
// phone app's `signingConfigs` here.
import java.util.Properties

plugins {
    id("com.android.application")
}

// The phone app's versions (written by `tauri android build`).
val tauriProperties = Properties().apply {
    val propFile = file("../app/tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

android {
    namespace = "com.s00d.tauri_plugin_widgets_example.wear"
    compileSdk = 36
    defaultConfig {
        applicationId = "com.s00d.tauri_plugin_widgets_example"
        // Wear OS 4+.
        minSdk = 33
        targetSdk = 36
        // Above the phone's: one Play listing, distinct version codes.
        versionCode = 1000000000 + tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    buildTypes {
        getByName("release") {
            isMinifyEnabled = false
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
}

dependencies {
    implementation(project(":tauri-widgets-wear"))
}
