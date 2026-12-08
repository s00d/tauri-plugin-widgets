// ADR 0014: the opt-in Wear OS phone module. The app adds it (`tauri-widgets init-android --wear`):
// it puts the store on the Data Layer for the watch app and applies the watch's taps.
plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

// The plugin is this folder's parent: `:` in this repo, `:tauri-plugin-widgets` in an app.
// compileOnly: the app already ships the plugin (and with it the core classes).
val widgetsPlugin = rootProject.allprojects.first { it.projectDir.canonicalFile == projectDir.parentFile.canonicalFile }

android {
    namespace = "git.s00d.widgets.wear.phone"
    compileSdk = 35
    defaultConfig {
        minSdk = 24
        consumerProguardFiles("consumer-rules.pro")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    kotlinOptions {
        jvmTarget = "1.8"
    }
    sourceSets {
        getByName("main").java.srcDir("../wear-gms/src/main/java")
        getByName("test").java.srcDir("../core/src/test/java")
    }
    lint {
        abortOnError = true
        checkDependencies = false
    }
    testOptions {
        unitTests.isIncludeAndroidResources = true
        unitTests.isReturnDefaultValues = true
    }
}

dependencies {
    compileOnly(project(widgetsPlugin.path))
    implementation("com.google.android.gms:play-services-wearable:20.0.1")
    implementation("androidx.startup:startup-runtime:1.1.1")
    testImplementation(project(widgetsPlugin.path))
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.15.1")
    testImplementation("androidx.test:core:1.5.0")
}
