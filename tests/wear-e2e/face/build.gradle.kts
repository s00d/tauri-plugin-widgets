// Wear OS e2e test face (ADR 0014 §10.6): Watch Face Format, resources only. Built only by
// scripts/sh/wear-e2e.sh (`-PwearE2e` on the `android/wear` build).
plugins {
    id("com.android.application")
}

android {
    namespace = "git.s00d.widgets.e2e.face"
    compileSdk = 35
    defaultConfig {
        applicationId = "git.s00d.widgets.e2e.face"
        minSdk = 34
        targetSdk = 35
        versionCode = 1
        versionName = "1"
    }
    sourceSets["main"].apply {
        manifest.srcFile("AndroidManifest.xml")
        res.srcDir("res")
    }
}
