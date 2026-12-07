// The app that includes this plugin decides the Kotlin version: Tauri 2 projects made
// before 2026 use Kotlin 1.9, new ones Kotlin 2.x. Kotlin 2 needs the Compose Compiler
// Gradle plugin (same version as Kotlin); Kotlin 1.9 needs the old compiler artifact.
buildscript {
    // Tauri puts the Kotlin Gradle plugin on the root buildscript classpath. This block's own
    // class loader does not see it (Class.forName here found nothing and always assumed 1.9,
    // so Kotlin 2 apps failed on the 1.9 Compose compiler): ask the root script's loader. When
    // the plugin is only in pluginManagement (this repo) neither sees it: assume 1.9.
    val wrapper = "org.jetbrains.kotlin.gradle.plugin.KotlinPluginWrapper"
    val kotlinVersion = listOf(
        // Not our own script's loader (this repo): its classpath is still being declared.
        { rootProject.takeIf { it != project }!!.buildscript.classLoader.loadClass(wrapper) },
        { Class.forName(wrapper) },
    ).firstNotNullOfOrNull { load ->
        runCatching { load().`package`?.implementationVersion?.substringBefore("-release") }.getOrNull()
    } ?: "1.9.25"
    extra["kotlinVersion"] = kotlinVersion
    repositories {
        google()
        mavenCentral()
    }
    if (!kotlinVersion.startsWith("1.")) {
        dependencies { classpath("org.jetbrains.kotlin:compose-compiler-gradle-plugin:$kotlinVersion") }
    }
    // Mutation testing (maintainers): only with `-Ppitest=true`, so apps that include this
    // module never resolve the plugin.
    if (project.findProperty("pitest")?.toString() == "true") {
        repositories { gradlePluginPortal() }
        dependencies { classpath("pl.droidsonroids.pitest:pl.droidsonroids.pitest.gradle.plugin:0.2.25") }
    }
}

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

val kotlin2 = !(extra["kotlinVersion"] as String).startsWith("1.")
if (kotlin2) apply(plugin = "org.jetbrains.kotlin.plugin.compose")

// PIT: `./gradlew pitestDebug -Ppitest=true` (pnpm mutants:kotlin); config in pitest.gradle.
if (project.findProperty("pitest")?.toString() == "true") {
    apply(plugin = "pl.droidsonroids.pitest")
    apply(from = "pitest.gradle")
}

// A plain path: AGP 9 rejects Providers in the source-set API.
val visualAssetsDir = layout.buildDirectory.dir("generated/visualAssets").get().asFile

android {
    namespace = "git.s00d.widgets"
    // 35: Glance 1.2 (generated picker previews) requires it; the app must compile with 35+ too.
    compileSdk = 35

    defaultConfig {
        // 24: what Tauri apps start at.
        minSdk = 24

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        consumerProguardFiles("consumer-rules.pro")

        val record =
            (project.findProperty("golden.record")?.toString())
                ?: System.getenv("GOLDEN_RECORD")
                ?: "false"
        testInstrumentationRunnerArguments["golden.record"] = record
        val caseFilter =
            (project.findProperty("case")?.toString())
                ?: System.getenv("CASE")
                ?: ""
        if (caseFilter.isNotBlank()) {
            testInstrumentationRunnerArguments["case"] = caseFilter
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    kotlinOptions {
        jvmTarget = "1.8"
    }
    buildFeatures {
        compose = true
    }
    if (!kotlin2) {
        composeOptions {
            kotlinCompilerExtensionVersion = "1.5.15"
        }
    }
    // CI gate (`:lintDebug`): any error (NewApi below minSdk, RestrictedApi, MissingPermission)
    // fails the build. Not :tauri-android — that is Tauri's code, copied into .tauri/.
    lint {
        abortOnError = true
        checkDependencies = false
    }
    sourceSets {
        // ADR 0014: the Glance-free core, compiled here and by the Wear OS watch module.
        getByName("main").java.srcDir("core/src/main/java")
        getByName("main").assets.srcDir("core/assets")
        // The Wear OS fakes, shared with the opt-in modules' tests.
        getByName("test").java.srcDir("core/src/test/java")
        getByName("androidTest").assets.srcDir(visualAssetsDir)
    }
    testOptions {
        // Only the androidTest APK uses it: API 34+ images reject install when targetSdk < 23.
        // (defaultConfig.targetSdk no longer exists for libraries in AGP 9.)
        targetSdk = 34
        unitTests.isIncludeAndroidResources = true
        unitTests.isReturnDefaultValues = true
    }
}

// Maintainer visual tests: cases / goldens from this repo (paths relative to the plugin,
// not to the app that includes it).
val syncVisualTestAssets = tasks.register<Sync>("syncVisualTestAssets") {
    from("${projectDir}/../tests/cases") { into("cases") }
    from("${projectDir}/../tests/fixtures") { into("fixtures") }
    from("${projectDir}/../tests/golden/android") { into("golden") }
    into(visualAssetsDir)
}

tasks.matching { it.name.contains("AndroidTest", ignoreCase = true) }.configureEach {
    dependsOn(syncVisualTestAssets)
}

dependencies {
    implementation("androidx.core:core-ktx:1.9.0")
    implementation("androidx.appcompat:appcompat:1.6.0")
    implementation("com.google.android.material:material:1.7.0")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.15.1")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.7.3")
    testImplementation("androidx.test:core:1.5.0")
    // Tauri's `Invoke` takes its mapper (StoryBridgeCommands); same version as :tauri-android.
    testImplementation("com.fasterxml.jackson.core:jackson-databind:2.15.3")
    // Property / model-based chains (`checkAll` + `Arb` from plain JUnit4/Robolectric tests).
    testImplementation("io.kotest:kotest-property:5.9.1")
    androidTestImplementation("androidx.test.ext:junit:1.1.5")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.1")
    androidTestImplementation("androidx.test:runner:1.5.2")
    androidTestImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.7.3")
    implementation(project(":tauri-android"))
    implementation("androidx.glance:glance-appwidget:1.2.0")
    implementation("androidx.glance:glance-material3:1.2.0")
    implementation("androidx.datastore:datastore-preferences:1.1.1")
    // `source` fetch off the render path (network constraint, backoff); Glance already uses it.
    implementation("androidx.work:work-runtime-ktx:2.9.1")
    testImplementation("androidx.work:work-testing:2.9.1")
    testImplementation("androidx.glance:glance-appwidget-testing:1.2.0")
    androidTestImplementation("androidx.work:work-testing:2.9.1")
    if (!kotlin2) add("kotlinCompilerPluginClasspath", "androidx.compose.compiler:compiler:1.5.15")
}

tasks.withType<Test>().configureEach {
    val fixtures = file("${rootProject.projectDir}/../tests/fixtures").absolutePath
    val expected = file("${rootProject.projectDir}/../tests/expected/geometry").absolutePath
    val update =
        (project.findProperty("updateSnapshots")?.toString())
            ?: System.getProperty("update.snapshots")
            ?: System.getenv("UPDATE_SNAPSHOTS")
            ?: "false"
    systemProperty("fixtures.root", fixtures)
    systemProperty("expected.geometry", expected)
    systemProperty(
        "expected.pixels",
        file("${rootProject.projectDir}/../out/android-robolectric").absolutePath,
    )
    systemProperty("update.snapshots", update)
    environment("UPDATE_SNAPSHOTS", if (update == "true" || update == "1") "1" else "0")
}
