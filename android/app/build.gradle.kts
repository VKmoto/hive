import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.mozilla.rust-android-gradle.rust-android")
}

// Подпись release-сборки стабильным ключом из CI-секретов (keystore из
// .signing/roy-release.p12, кладётся в GitHub Secrets как KEYSTORE_BASE64).
// Debug-сборка использует стандартный debug-ключ Android SDK.
val keystoreProperties = Properties().apply {
    val file = rootProject.file("keystore.properties")
    if (file.exists()) {
        file.inputStream().use { load(it) }
    }
}

android {
    namespace = "com.hive.messenger"
    compileSdk = 35
    // NDK версия должна совпадать с устанавливаемой в CI (sdkmanager --install).
    ndkVersion = "27.0.12077973"

    defaultConfig {
        applicationId = "com.hive.messenger"
        minSdk = 26 // спецификация v2.1, раздел 10
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
    }

    signingConfigs {
        create("release") {
            val storeFilePath = keystoreProperties.getProperty("storeFile")
            if (storeFilePath != null) {
                storeFile = file(storeFilePath)
                storePassword = keystoreProperties.getProperty("storePassword")
                keyAlias = keystoreProperties.getProperty("keyAlias")
                keyPassword = keystoreProperties.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        debug {
            // Стандартный debug-ключ Android SDK.
        }
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
        // java.time.* (used by generated uniffi bindings: Duration, Instant)
        // requires core library desugaring on Android below API 26.
        isCoreLibraryDesugaringEnabled = true
    }

    kotlinOptions {
        jvmTarget = "17"
    }

buildFeatures {
    compose = true
    aidl = true
}
}

// Rust core cross-compilation via rust-android-gradle (spec §2.2).
// The plugin creates cargoBuild tasks that compile the Rust crate and copy
// .so files into build/rustJniLibs/android/{abi}/, which AGP automatically
// packages into the APK.
cargo {
    module = "../../core"
    libname = "roy_core"
    targets = listOf("arm64", "arm", "x86", "x86_64")
    apiLevel = 26
    profile = "release"
}

// Generate Kotlin bindings from the compiled Rust library.
// Uses the built-in Exec task type (a custom task class declared in a build
// script compiles as a non-static inner class and cannot be instantiated by
// Gradle). The task runs `cargo run --bin uniffi-bindgen -- generate <lib.so>`
// and writes the Kotlin bindings into build/generated/uniffi-bindings/, which
// is added to the main source set below.
val rustCoreDir = projectDir.resolve("../../core")
val generatedBindingsDir = layout.buildDirectory.dir("generated/uniffi-bindings")

val generateUniFFIBindings =
    tasks.register<Exec>("generateUniFFIBindings") {
        // Depend on cargoBuild so the .so file exists before generation.
        dependsOn("cargoBuild")

        // uniffi-bindgen auto-detects library mode from the .so file extension.
        // workingDir is the Rust crate root: projectDir is android/app, so
        // ../../core resolves to <repo>/core.
        workingDir = rustCoreDir
        inputs.file(rustCoreDir.resolve("uniffi.toml"))
        inputs.file(rustCoreDir.resolve("Cargo.toml"))
        outputs.dir(generatedBindingsDir)

        doFirst {
            generatedBindingsDir.get().asFile.mkdirs()
            val libPath = layout.buildDirectory
                .file("rustJniLibs/android/arm64-v8a/libroy_core.so")
                .get()
                .asFile
            if (!libPath.exists()) {
                throw GradleException(
                    "Rust library not found: ${libPath.absolutePath}. Run cargoBuild first."
                )
            }
        }

        commandLine(
            "cargo", "run", "--bin", "uniffi-bindgen", "--",
            "generate",
            layout.buildDirectory
                .file("rustJniLibs/android/arm64-v8a/libroy_core.so")
                .get()
                .asFile.absolutePath,
            "--language", "kotlin",
            "--out-dir", generatedBindingsDir.get().asFile.absolutePath,
            "--no-format",
        )
    }

// Add generated bindings to the Kotlin source set.
android {
    sourceSets["main"].java.srcDir(generatedBindingsDir)
}

// Make Kotlin compilation depend on binding generation.
tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile>().configureEach {
    dependsOn(generateUniFFIBindings)
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.11.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.core:core-ktx:1.13.1")

    // Камера (QR-сканер входа в группу, spec §3): CameraX + ZXing-декодер.
    implementation("androidx.camera:camera-camera2:1.4.1")
    implementation("androidx.camera:camera-lifecycle:1.4.1")
    implementation("androidx.camera:camera-view:1.4.1")
    // Видео (spec §4.3): CameraX VideoCapture.
    implementation("androidx.camera:camera-video:1.4.1")
    implementation("com.google.zxing:core:3.5.3")

    // JNA for uniffi Kotlin bindings (required ≥5.12.0, latest is 5.19.1).
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // Kotlinx coroutines for async support in uniffi bindings.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.6.4")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")

    // Core library desugaring: java.time.* used by generated uniffi bindings
    // (Duration, Instant) is not available on Android below API 26 without it.
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.3")

    debugImplementation("androidx.compose.ui:ui-tooling")
    testImplementation("junit:junit:4.13.2")
}
