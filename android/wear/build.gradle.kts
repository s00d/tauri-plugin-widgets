// ADR 0014: the Wear OS watch library (tile, complication, watch app, mirror). The app's
// `wear/` application module (written by `tauri-widgets init-android --wear`) depends on it.
// It compiles the plugin's Glance-free core itself: the watch app has no phone plugin.
plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "git.s00d.widgets.wear.watch"
    compileSdk = 35
    defaultConfig {
        // Wear OS 4+.
        minSdk = 33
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
        getByName("main").java.srcDir("../core/src/main/java")
        getByName("main").java.srcDir("../wear-gms/src/main/java")
        getByName("main").assets.srcDir("../core/assets")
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

tasks.withType<Test>().configureEach {
    val repo = file("${projectDir}/../..").canonicalPath
    systemProperty("repo.root", repo)
    // Times are drawn in the device zone: pin it, or the dumps / tiles follow the host clock.
    systemProperty("user.timezone", "UTC")
    val update = (project.findProperty("updateSnapshots")?.toString()) ?: System.getenv("UPDATE_SNAPSHOTS") ?: "false"
    systemProperty("update.snapshots", if (update == "1") "true" else update)
}

dependencies {
    implementation("androidx.core:core-ktx:1.9.0")
    // core `Draw` parses SVG paths with Compose's PathParser.
    implementation("androidx.compose.ui:ui-graphics:1.7.4")
    implementation("androidx.work:work-runtime-ktx:2.9.1")
    implementation("com.google.android.gms:play-services-wearable:20.0.1")
    implementation("androidx.wear.protolayout:protolayout:1.4.2")
    implementation("androidx.wear.protolayout:protolayout-expression:1.4.2")
    implementation("androidx.wear.tiles:tiles:1.6.2")
    implementation("androidx.concurrent:concurrent-futures:1.2.0")
    implementation("androidx.wear.watchface:watchface-complications-data-source:1.3.0")
    // The watch app: tile layouts as Views, links on the phone, live activities, bridging.
    implementation("androidx.wear.tiles:tiles-renderer:1.6.2")
    implementation("androidx.wear:wear-remote-interactions:1.2.0")
    implementation("androidx.wear:wear-ongoing:1.1.1")
    implementation("androidx.wear:wear-phone-interactions:1.1.1")
    // The layout dumps (CorpusProtoLayout) print the proto; StoryTile builds requests from it.
    testImplementation("androidx.wear.protolayout:protolayout-proto:1.4.2")
    testImplementation("androidx.wear.tiles:tiles-proto:1.6.2")
    testImplementation("androidx.wear.tiles:tiles-testing:1.6.2")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.15.1")
    testImplementation("androidx.test:core:1.5.0")
    testImplementation("androidx.work:work-testing:2.9.1")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.7.3")
}
