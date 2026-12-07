// Wear OS e2e watch host (ADR 0014 §10.6): the `init-android --wear` template's app over the
// plugin's watch library, plus `E2eHooks`. Built only by scripts/sh/wear-e2e.sh (`-PwearE2e`
// on the `android/wear` build); same package and debug key as the phone host.
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "git.s00d.widgets.e2e.watch"
    compileSdk = 35
    defaultConfig {
        applicationId = "git.s00d.widgets.e2e"
        minSdk = 33
        targetSdk = 35
        versionCode = 1_000_000_001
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
    implementation("com.google.android.gms:play-services-wearable:20.0.1")
}
