// Wear OS e2e phone host (ADR 0014 §10.6): the plugin's core and the opt-in phone module
// without Tauri, plus `E2eWriter`, which writes the stores the way the plugin does. Built only
// by scripts/sh/wear-e2e.sh (`-PwearE2e`); same package and debug key as the watch host.
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "git.s00d.widgets.e2e"
    compileSdk = 35
    defaultConfig {
        applicationId = "git.s00d.widgets.e2e"
        minSdk = 30
        targetSdk = 35
        versionCode = 1
        versionName = "1"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    kotlinOptions {
        jvmTarget = "1.8"
    }
}

dependencies {
    implementation(project(":"))
    implementation(project(":wear-phone"))
}
