import java.util.Properties
import org.gradle.process.ExecOperations
import javax.inject.Inject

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
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        compose = true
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
// This task runs cargo run --bin uniffi-bindgen to generate Kotlin code
// from the compiled .so file. The generated code is placed in
// build/generated/uniffi-bindings/ and added to the source set.
abstract class GenerateUniFFIBindings : DefaultTask() {
    @get:Inject
    abstract val execOps: ExecOperations

    @TaskAction
    fun generate() {
        val outDir = layout.buildDirectory.dir("generated/uniffi-bindings")
        outDir.get().asFile.mkdirs()

        // Build the Rust library first to get the .so file.
        // The cargo plugin will have already built it by the time this task runs.
        val libPath = layout.buildDirectory
            .file("rustJniLibs/android/arm64-v8a/libroy_core.so")
            .get()
            .asFile

        if (!libPath.exists()) {
            throw GradleException("Rust library not found: ${libPath.absolutePath}. " +
                "Run cargoBuild first.")
        }

        // Generate bindings from the .so file.
        // uniffi-bindgen auto-detects library mode from the file extension.
        // workingDir must be the Rust crate root: projectDir is android/app,
        // so ../../core resolves to <repo>/core.
        execOps.exec {
            workingDir = projectDir.resolve("../../core")
            commandLine(
                "cargo", "run", "--bin", "uniffi-bindgen", "--",
                "generate",
                libPath.absolutePath,
                "--language", "kotlin",
                "--out-dir", outDir.get().asFile.absolutePath,
                "--no-format"
            )
        }
    }
}

val generateUniFFIBindings = tasks.register<GenerateUniFFIBindings>("generateUniFFIBindings") {
    // Depend on cargoBuild to ensure the .so file is compiled first.
    dependsOn("cargoBuild")
}

// Add generated bindings to the Kotlin source set.
android {
    sourceSets["main"].java.srcDir(layout.buildDirectory.dir("generated/uniffi-bindings"))
}

// Make Kotlin compilation depend on binding generation.
tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile>().configureEach {
    dependsOn(generateUniFFIBindings)
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.11.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.9.3")

    // JNA for uniffi Kotlin bindings (required ≥5.12.0, latest is 5.19.1).
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // Kotlinx coroutines for async support in uniffi bindings.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.6.4")

    debugImplementation("androidx.compose.ui:ui-tooling")
}
